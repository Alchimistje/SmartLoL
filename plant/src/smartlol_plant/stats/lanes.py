"""Lane-phase statistics from timeline frames, and win rate by game length.

* ``champ_econ``: how a champion-role does when its lane goes badly or well. At minute 12 a player is
  *behind* when their gold is ``LEAD_GOLD`` or more under their lane opponent's, *ahead* when over.
  ``econ_pp`` = (win rate when behind − own win rate) − (the same gap for the average champion in the
  role), in win-probability points: positive = holds up better than usual after a lost lane.
  ``snowball_pp`` is the same for leads: positive = converts a won lane better than usual.
  Both are shrunk towards 0 with ``ECON_K`` pseudo-games.
* ``lane_champ``: average gold/XP/CS difference to the lane opponent at 10 and 15 minutes, and the
  share of games ahead in gold at 15 (vs anyone).
* ``lane_matchup``: the same for one specific opponent (≥ ``MIN_MATCHUP_GAMES``). The client shrinks it
  towards ``lane_champ(me) − lane_champ(enemy)``, the additive prior.
* ``lane_curve``: average gold difference to the lane opponent every ``CURVE_STEP`` minutes up to
  ``CURVE_END``, per matchup (≥ ``MIN_MATCHUP_GAMES``) and vs anyone (``enemy_id`` 0).
* ``lane_fight``: lane-phase kills between the two laners (before ``LANE_END_MIN``): who gets the
  first kill between them, solo kills/deaths per game, and first blood of the game; per matchup and
  vs anyone (``enemy_id`` 0). The client shrinks matchups towards the vs-anyone rows.
* ``lane_phase``: kills between the two laners per game in each part of the lane (``PHASES``), assisted
  ones included, per matchup and vs anyone (``enemy_id`` 0). Which part a champion wins is stable: on
  124k games the kill balance per phase correlated 0.9+ between two halves of the games for most lanes.
* ``champ_curve``: win rate per game-length bucket (all games, not only timelines), shrunk towards 50%,
  as log-odds deviation. A team's curve is the sum over its champions.

Descriptive statistics, unweighted: they are shown as context and used as small draft terms.
"""

from __future__ import annotations

import math

import duckdb

LEAD_GOLD = 800
ECON_K = 80.0
MIN_MATCHUP_GAMES = 5
CURVE_BUCKETS = [(0, 25), (25, 30), (30, 35), (35, 999)]  # minutes, [lo, hi)
CURVE_K = 100.0
GOLD_MINUTES = tuple(range(2, 21, 2))  # lane_curve minutes
LANE_END_MIN = 14
PHASES = ((0, 4), (4, 8), (8, LANE_END_MIN))  # minutes, [lo, hi): levels 1-3, up to 6, end of lane
# Per-match joins run over this many slices of matches: joining all games at once outgrew DuckDB's
# memory limit when a patch passed ~900k games (aggregate states and join tables can't all spill).
MATCH_SLICES = 16


def match_slice(i: int, col: str = "match_id", slices: int = MATCH_SLICES) -> str:
    """SQL condition selecting slice ``i`` of ``slices`` (whole matches)."""
    return f"hash({col}) % {slices} = {i}"


def build_lane_diffs(con: duckdb.DuckDBPyConnection, frames_src: str) -> int:
    """Temp table ``ld``(match_id, role, champion_id, enemy_id, y, gd10, gd12, gd15, xpd15, csd15)."""
    con.execute(f"""
        CREATE OR REPLACE TABLE lf AS
        SELECT p.match_id, p.team, p.role, p.champion_id, p.y, f.minute,
               f.total_gold AS gold, f.xp, coalesce(f.cs, 0) + coalesce(f.jungle_cs, 0) AS cs
        FROM {frames_src} f
        JOIN parts p ON p.match_id = f.match_id AND p.participant_id = f.participant_id
        WHERE f.minute IN ({",".join(str(m) for m in sorted({10, 12, 15, *GOLD_MINUTES}))})
    """)
    # One row per laner first (minutes 10/12/15 side by side), then join each to their lane
    # opponent. Joining the per-minute rows and grouping afterwards held the whole joined set in
    # memory and ran out of the 3 GB budget at ~300k games.
    con.execute("""
        CREATE OR REPLACE TABLE ld AS
        WITH w AS (
            SELECT match_id, team, role, champion_id, any_value(y) AS y,
                   max(gold) FILTER (WHERE minute = 10) AS g10,
                   max(gold) FILTER (WHERE minute = 12) AS g12,
                   max(gold) FILTER (WHERE minute = 15) AS g15,
                   max(xp) FILTER (WHERE minute = 15) AS x15,
                   max(cs) FILTER (WHERE minute = 15) AS c15
            FROM lf
            GROUP BY match_id, team, role, champion_id
        )
        SELECT a.match_id, a.role, a.champion_id, b.champion_id AS enemy_id, a.y,
               a.g10 - b.g10 AS gd10, a.g12 - b.g12 AS gd12, a.g15 - b.g15 AS gd15,
               a.x15 - b.x15 AS xpd15, a.c15 - b.c15 AS csd15
        FROM w a JOIN w b ON a.match_id = b.match_id AND a.role = b.role AND a.team <> b.team
    """)
    return con.execute("SELECT count(*) FROM ld").fetchone()[0]


def champ_econ(con: duckdb.DuckDBPyConnection) -> list[tuple]:
    """Rows (champion_id, role, games, behind, ahead, wr_behind, wr_ahead, econ_pp, snowball_pp)."""
    rows = con.execute(f"""
        SELECT champion_id, role, count(*) AS n, sum(y) AS w,
               count(*) FILTER (WHERE gd12 <= -{LEAD_GOLD}) AS nb,
               coalesce(sum(y) FILTER (WHERE gd12 <= -{LEAD_GOLD}), 0) AS wb,
               count(*) FILTER (WHERE gd12 >= {LEAD_GOLD}) AS na,
               coalesce(sum(y) FILTER (WHERE gd12 >= {LEAD_GOLD}), 0) AS wa
        FROM ld WHERE gd12 IS NOT NULL GROUP BY 1, 2
    """).fetchall()
    role_tot: dict[str, list[float]] = {}
    for _, role, n, w, nb, wb, na, wa in rows:
        t = role_tot.setdefault(role, [0, 0, 0, 0, 0, 0])
        for i, v in enumerate((n, w, nb, wb, na, wa)):
            t[i] += v
    gaps = {}
    for role, (n, w, nb, wb, na, wa) in role_tot.items():
        wr = w / n if n else 0.5
        gaps[role] = ((wb / nb - wr) if nb else 0.0, (wa / na - wr) if na else 0.0)
    out = []
    for c, role, n, w, nb, wb, na, wa in rows:
        wr = w / n
        gb, ga = gaps[role]
        # Shrink towards "behaves like the average champion": own win rate + the role's gap.
        wr_b = (wb + ECON_K * (wr + gb)) / (nb + ECON_K)
        wr_a = (wa + ECON_K * (wr + ga)) / (na + ECON_K)
        econ = 100 * ((wr_b - wr) - gb)
        snow = 100 * ((wr_a - wr) - ga)
        out.append((c, role, int(n), int(nb), int(na), round(wr_b, 4), round(wr_a, 4), round(econ, 2), round(snow, 2)))
    return out


def lane_champ(con: duckdb.DuckDBPyConnection) -> list[tuple]:
    """Rows (champion_id, role, games, gd10, gd15, xpd15, csd15, ahead15)."""
    return [tuple(round(v, 3) if isinstance(v, float) else v for v in r) for r in con.execute("""
        SELECT champion_id, role, count(*) FILTER (WHERE gd15 IS NOT NULL) AS n,
               avg(gd10), avg(gd15), avg(xpd15), avg(csd15), avg((gd15 > 0)::INT)
        FROM ld GROUP BY 1, 2 HAVING n > 0
    """).fetchall()]


def lane_matchup(con: duckdb.DuckDBPyConnection) -> list[tuple]:
    """Rows (champion_id, role, enemy_id, games, gd15, xpd15, csd15, ahead15)."""
    return [tuple(round(v, 3) if isinstance(v, float) else v for v in r) for r in con.execute(f"""
        SELECT champion_id, role, enemy_id, count(*) AS n,
               avg(gd15), avg(xpd15), avg(csd15), avg((gd15 > 0)::INT)
        FROM ld WHERE gd15 IS NOT NULL GROUP BY 1, 2, 3 HAVING n >= {MIN_MATCHUP_GAMES}
    """).fetchall()]


def lane_curve(con: duckdb.DuckDBPyConnection) -> list[tuple]:
    """Rows (champion_id, role, enemy_id, minute, games, gd); enemy_id 0 = vs anyone. Needs ``lf``."""
    minutes = ",".join(map(str, GOLD_MINUTES))
    con.execute(f"""
        CREATE OR REPLACE TABLE lcurve AS
        SELECT a.champion_id, a.role, b.champion_id AS enemy_id, a.minute, (a.gold - b.gold) AS gd
        FROM lf a JOIN lf b
          ON a.match_id = b.match_id AND a.role = b.role AND a.team <> b.team AND a.minute = b.minute
        WHERE a.minute IN ({minutes})
    """)
    rows = con.execute(f"""
        SELECT champion_id, role, enemy_id, minute, count(*) AS n, avg(gd) FROM lcurve
        GROUP BY 1, 2, 3, 4 HAVING n >= {MIN_MATCHUP_GAMES}
        UNION ALL
        SELECT champion_id, role, 0, minute, count(*), avg(gd) FROM lcurve GROUP BY 1, 2, 4
        ORDER BY 1, 2, 3, 4
    """).fetchall()
    return [(c, r, e, int(m), int(n), round(g, 1)) for c, r, e, m, n, g in rows]


def build_lane_fights(con: duckdb.DuckDBPyConnection) -> int:
    """Temp table ``lfight``: one row per laner in a game with a timeline (the matches in ``ld``).

    Columns: match_id, role, champion_id, enemy_id, kf (first kill between the two laners was ours),
    df (theirs), sk / sd (solo kills of / deaths to the lane opponent), fb / fbd (we got / gave first
    blood), pk0.. / pd0.. (kills of / deaths to the lane opponent per ``PHASES`` part).
    Lane phase only (``LANE_END_MIN``); needs ``parts``, ``ld`` and ``events_raw``."""
    end = LANE_END_MIN * 60000
    in_phase = [f"k.ts >= {lo * 60000} AND k.ts < {hi * 60000}" for lo, hi in PHASES]
    per_phase = "".join(
        f", count(*) FILTER (WHERE k.killer_id = pr.{who} AND {when})::UTINYINT AS {col}{i}"
        for i, when in enumerate(in_phase) for who, col in (("me", "pk"), ("them", "pd")))
    phase_cols = "".join(f", coalesce(d.{col}{i}, 0) AS {col}{i}" for i in range(len(PHASES)) for col in ("pk", "pd"))
    con.execute("CREATE OR REPLACE TABLE lf_games AS SELECT DISTINCT match_id FROM ld")
    # One scan of the events; the slices below read this much smaller table.
    con.execute(f"""
        CREATE OR REPLACE TABLE lf_kills AS
        SELECT e.match_id, e.ts, e.killer_id, e.victim_id, coalesce(len(e.assists), 0) AS na
        FROM events_raw e SEMI JOIN lf_games g ON g.match_id = e.match_id
        WHERE e.type = 'CHAMPION_KILL' AND e.ts < {end}
    """)
    for i in range(MATCH_SLICES):
        head = "CREATE OR REPLACE TABLE lfight AS" if i == 0 else "INSERT INTO lfight"
        con.execute(f"""
            {head}
            WITH k AS (SELECT * FROM lf_kills WHERE {match_slice(i)}),
            p AS (SELECT match_id, team, role, champion_id, participant_id
                  FROM parts SEMI JOIN lf_games USING (match_id) WHERE {match_slice(i)}),
            fb AS (SELECT match_id, arg_min(killer_id, ts) AS fk, arg_min(victim_id, ts) AS fv FROM k GROUP BY 1),
            pr AS (
                SELECT a.match_id, a.role, a.champion_id, b.champion_id AS enemy_id,
                       a.participant_id AS me, b.participant_id AS them
                FROM p a JOIN p b ON a.match_id = b.match_id AND a.role = b.role AND a.team <> b.team),
            duel AS (
                SELECT pr.match_id, pr.me, pr.them, arg_min(k.killer_id, k.ts) AS first_killer,
                       count(*) FILTER (WHERE k.killer_id = pr.me AND k.na = 0) AS sk,
                       count(*) FILTER (WHERE k.killer_id = pr.them AND k.na = 0) AS sd{per_phase}
                FROM pr JOIN k ON k.match_id = pr.match_id
                  AND ((k.killer_id = pr.me AND k.victim_id = pr.them)
                       OR (k.killer_id = pr.them AND k.victim_id = pr.me))
                GROUP BY 1, 2, 3)
            SELECT pr.match_id, pr.role, pr.champion_id, pr.enemy_id,
                   (d.first_killer IS NOT DISTINCT FROM pr.me)::INT AS kf,
                   (d.first_killer IS NOT DISTINCT FROM pr.them)::INT AS df,
                   coalesce(d.sk, 0) AS sk, coalesce(d.sd, 0) AS sd,
                   (fb.fk IS NOT DISTINCT FROM pr.me)::INT AS fb,
                   (fb.fv IS NOT DISTINCT FROM pr.me)::INT AS fbd{phase_cols}
            FROM pr
            LEFT JOIN duel d ON d.match_id = pr.match_id AND d.me = pr.me AND d.them = pr.them
            LEFT JOIN fb ON fb.match_id = pr.match_id
        """)
    con.execute("DROP TABLE lf_kills")
    con.execute("DROP TABLE lf_games")
    return con.execute("SELECT count(*) FROM lfight").fetchone()[0]


def lane_fight(con: duckdb.DuckDBPyConnection) -> list[tuple]:
    """Rows (champion_id, role, enemy_id, games, kill_first, death_first, solo_kills, solo_deaths,
    first_blood, first_blood_died); enemy_id 0 = vs anyone. Builds ``lfight`` first."""
    build_lane_fights(con)
    agg = "count(*) AS n, avg(kf), avg(df), avg(sk), avg(sd), avg(fb), avg(fbd)"
    rows = con.execute(f"""
        SELECT champion_id, role, enemy_id, {agg} FROM lfight GROUP BY 1, 2, 3 HAVING n >= {MIN_MATCHUP_GAMES}
        UNION ALL
        SELECT champion_id, role, 0, {agg} FROM lfight GROUP BY 1, 2
        ORDER BY 1, 2, 3
    """).fetchall()
    return [(c, r, e, int(n), *(round(v, 4) for v in vals)) for c, r, e, n, *vals in rows]


def lane_phase(con: duckdb.DuckDBPyConnection) -> list[tuple]:
    """Rows (champion_id, role, enemy_id, phase, games, kills, deaths) per game; enemy_id 0 = vs
    anyone. Needs ``lfight``."""
    out = []
    for i in range(len(PHASES)):
        rows = con.execute(f"""
            SELECT champion_id, role, enemy_id, count(*) AS n, avg(pk{i}), avg(pd{i}) FROM lfight
            GROUP BY 1, 2, 3 HAVING n >= {MIN_MATCHUP_GAMES}
            UNION ALL
            SELECT champion_id, role, 0, count(*), avg(pk{i}), avg(pd{i}) FROM lfight GROUP BY 1, 2
            ORDER BY 1, 2, 3
        """).fetchall()
        out += [(c, r, e, i, int(n), round(k, 4), round(d, 4)) for c, r, e, n, k, d in rows]
    return out


def champ_curve(con: duckdb.DuckDBPyConnection) -> list[tuple]:
    """Rows (champion_id, role, bucket, games, wins, dev) with dev = shrunk log-odds vs 50%.

    Needs ``parts`` (with ``duration_s``). Bucket i covers ``CURVE_BUCKETS[i]`` minutes."""
    cases = " ".join(f"WHEN duration_s < {hi * 60} THEN {i}" for i, (_, hi) in enumerate(CURVE_BUCKETS))
    rows = con.execute(f"""
        SELECT champion_id, role, CASE {cases} END AS bucket, count(*), sum(y)
        FROM parts GROUP BY 1, 2, 3
    """).fetchall()
    out = []
    for c, role, b, n, w in rows:
        p = (w + CURVE_K * 0.5) / (n + CURVE_K)
        out.append((c, role, int(b), int(n), int(w), round(math.log(p / (1 - p)), 4)))
    return out
