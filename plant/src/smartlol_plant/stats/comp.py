"""Enemy-comp buckets for context-aware item WPA.

A participant's *enemy comp* gets flags from the five enemy champions' Data Dragon tags
(same damage-class mapping as the client's ``m5::damage_class``) plus a list of champions
with notable healing. Item WPA is then computed per flag, so the client can rank e.g.
armor items higher into an AD-heavy team or anti-heal into a healing comp.
"""

from __future__ import annotations

import duckdb

# Flags and their thresholds (enemy champions of that class on the 5-man team).
CTX = ("ad_heavy", "ap_heavy", "tanky", "healing")
AD_HEAVY, AP_HEAVY, TANKY, HEALING = 3, 3, 2, 2

# Champions whose kit heals or sustains enough that anti-heal is a standard answer (by champion id).
HEALERS = frozenset({
    266,  # Aatrox
    16,   # Soraka
    8,    # Vladimir
    517,  # Sylas
    350,  # Yuumi
    37,   # Sona
    267,  # Nami
    19,   # Warwick
    36,   # Dr. Mundo
    9,    # Fiddlesticks
    50,   # Swain
    233,  # Briar
    2,    # Olaf
    106,  # Volibear
    75,   # Nasus
    887,  # Gwen
    420,  # Illaoi
    902,  # Milio
    147,  # Seraphine
    48,   # Trundle
    11,   # Master Yi
    77,   # Udyr
    114,  # Fiora
    57,   # Maokai
    154,  # Zac
    234,  # Viego
    44,   # Taric
})


def damage_class(tags: list[str]) -> str:
    """Mirror of the client's ``m5::damage_class``: Mage anywhere wins, then AD classes, Tank, Support."""
    has = {t.lower() for t in tags}.__contains__
    if has("mage"):
        return "AP"
    if has("marksman") or has("assassin") or has("fighter"):
        return "AD"
    if has("tank"):
        return "tank"
    if has("support"):
        return "utility"
    return "AD"


def meta() -> dict:
    """Shipped in bundle meta (``enemy_ctx``) so the client flags live comps exactly like the plant."""
    return {"healers": sorted(HEALERS), "ad_heavy": AD_HEAVY, "ap_heavy": AP_HEAVY, "tanky": TANKY,
            "healing": HEALING}


def register_classes(con: duckdb.DuckDBPyConnection, champ_tags: dict[int, list[str]]) -> None:
    """Create ``champ_class(champion_id, dmg, healer)`` for the SQL below."""
    con.execute("CREATE OR REPLACE TABLE champ_class (champion_id INTEGER, dmg VARCHAR, healer BOOLEAN)")
    rows = [(cid, damage_class(tags), cid in HEALERS) for cid, tags in champ_tags.items()]
    if rows:
        con.executemany("INSERT INTO champ_class VALUES (?, ?, ?)", rows)


def build_enemy_ctx(con: duckdb.DuckDBPyConnection) -> None:
    """``enemy_ctx(match_id, team, ctx)``: one row per flag that the *enemies of* ``team`` trigger."""
    con.execute(f"""
        CREATE OR REPLACE TABLE enemy_ctx AS
        WITH counts AS (
            SELECT p.match_id, p.team AS enemy_team,
                   count(*) FILTER (WHERE c.dmg = 'AD') AS ad,
                   count(*) FILTER (WHERE c.dmg = 'AP') AS ap,
                   count(*) FILTER (WHERE c.dmg = 'tank') AS tanks,
                   count(*) FILTER (WHERE c.healer) AS healers
            FROM parts p JOIN champ_class c USING (champion_id)
            GROUP BY 1, 2
        ),
        flags AS (
            SELECT match_id, 300 - enemy_team AS team, ad >= {AD_HEAVY} AS ad_heavy, ap >= {AP_HEAVY} AS ap_heavy,
                   tanks >= {TANKY} AS tanky, healers >= {HEALING} AS healing
            FROM counts
        )
        SELECT match_id, team, 'ad_heavy' AS ctx FROM flags WHERE ad_heavy
        UNION ALL SELECT match_id, team, 'ap_heavy' FROM flags WHERE ap_heavy
        UNION ALL SELECT match_id, team, 'tanky' FROM flags WHERE tanky
        UNION ALL SELECT match_id, team, 'healing' FROM flags WHERE healing
    """)


# ---------------------------------------------------------------------------
# Champion comp profiles and the comp win model (bundle schema v5)
# ---------------------------------------------------------------------------

import numpy as np  # noqa: E402

# Frontline = mean share of the team's self-mitigated damage at/above this (needs DMG_SPLIT_MIN games
# with the column); before that, the Tank class tag. Total damage taken is no good: it counts minion
# and monster damage, which makes every jungler look tanky.
FRONTLINE_SHARE = 0.25
RANGED_RANGE = 300.0  # Data Dragon attackrange at/above this = ranged
EARLY_S, LATE_S = 25 * 60, 32 * 60  # game length buckets for the scaling estimate
SCALE_K = 100.0  # shrinkage (games) of the bucket win rates toward the champion's overall win rate
DMG_SPLIT_MIN = 50  # games with a damage split needed to trust it over the class tags
COMP_FEATURES = ("no_ap", "no_ad", "no_frontline", "heavy_frontline", "low_ranged", "high_ranged",
                 "frontline_vs_mono")


def champ_profiles(con: duckdb.DuckDBPyConnection, ranges: dict[int, float],
                   tags: dict[int, list[str]], min_games: int = 30) -> list[tuple]:
    """Rows (champion_id, role, games, dmg_class, magic_share, physical_share, true_share, frontline,
    taken_share, dmg_share, ranged, cc_per_min, scaling_pp).

    ``scaling_pp`` = shrunk win rate in games >= 32 min minus in games < 25 min (percentage points):
    positive = the champion gets better the longer the game goes."""
    rows = con.execute(f"""
        WITH t AS (
            SELECT match_id, team, sum(damage_taken) AS team_taken, sum(damage_to_champions) AS team_dmg,
                   sum(damage_self_mitigated) AS team_mit
            FROM parts GROUP BY 1, 2
        )
        SELECT p.champion_id, p.role, count(*) AS games, avg(p.y) AS wr,
               avg(p.damage_taken / nullif(t.team_taken, 0)) AS taken_share,
               avg(p.damage_to_champions / nullif(t.team_dmg, 0)) AS dmg_share,
               avg(p.damage_self_mitigated / nullif(t.team_mit, 0)) AS mit_share,
               count(p.damage_self_mitigated) AS n_mit,
               sum(p.magic_damage_to_champions) / nullif(sum(p.damage_to_champions)
                   FILTER (WHERE p.magic_damage_to_champions IS NOT NULL), 0) AS magic,
               sum(p.physical_damage_to_champions) / nullif(sum(p.damage_to_champions)
                   FILTER (WHERE p.physical_damage_to_champions IS NOT NULL), 0) AS phys,
               sum(p.true_damage_to_champions) / nullif(sum(p.damage_to_champions)
                   FILTER (WHERE p.true_damage_to_champions IS NOT NULL), 0) AS tru,
               count(p.magic_damage_to_champions) AS n_split,
               avg(p.time_ccing_others / (p.duration_s / 60.0)) AS cc,
               count(*) FILTER (WHERE p.duration_s < {EARLY_S}) AS n_early,
               coalesce(sum(p.y) FILTER (WHERE p.duration_s < {EARLY_S}), 0) AS w_early,
               count(*) FILTER (WHERE p.duration_s >= {LATE_S}) AS n_late,
               coalesce(sum(p.y) FILTER (WHERE p.duration_s >= {LATE_S}), 0) AS w_late
        FROM parts p JOIN t USING (match_id, team)
        WHERE p.role IS NOT NULL
        GROUP BY 1, 2
        HAVING count(*) >= {min_games}
    """).fetchall()
    out = []
    for (cid, role, games, wr, taken, dmg, mit, n_mit, magic, phys, tru, n_split, cc,
         n_early, w_early, n_late, w_late) in rows:
        def shrunk(w: float, n: int, wr: float = wr) -> float:
            return (w + SCALE_K * wr) / (n + SCALE_K)
        scaling = (shrunk(w_late, n_late) - shrunk(w_early, n_early)) * 100.0
        if n_split >= DMG_SPLIT_MIN and magic is not None and phys is not None:
            dmg_class = "AP" if magic >= 0.55 else "AD" if phys >= 0.55 else "mixed"
        else:
            dmg_class = "AP" if damage_class(tags.get(cid, [])) == "AP" else "AD"  # tanks/utility: AD until split data
        if n_mit >= DMG_SPLIT_MIN and mit is not None:
            frontline = int(mit >= FRONTLINE_SHARE)
        else:
            frontline = int("Tank" in tags.get(cid, []))
        ranged = int(ranges.get(cid, 0.0) >= RANGED_RANGE)
        out.append((cid, role, games, dmg_class, magic, phys, tru, frontline, taken, dmg, ranged, cc,
                    round(scaling, 2)))
    return out


def _team_counts(con: duckdb.DuckDBPyConnection, profiles: list[tuple]) -> None:
    """Table ``team_comp(match_id, team, n_ap, n_ad, n_mixed, n_front, n_ranged, strength)``."""
    con.execute("""CREATE OR REPLACE TEMP TABLE prof (champion_id INTEGER, role VARCHAR, dmg VARCHAR,
                   front INTEGER, ranged INTEGER)""")
    con.executemany("INSERT INTO prof VALUES (?, ?, ?, ?, ?)",
                    [(r[0], r[1], r[3], r[7], r[10]) for r in profiles])
    con.execute("""
        CREATE OR REPLACE TEMP TABLE team_comp AS
        SELECT p.match_id, p.team, any_value(p.y) AS y, any_value(p.w) AS w,
               count(*) FILTER (WHERE f.dmg = 'AP') AS n_ap,
               count(*) FILTER (WHERE f.dmg = 'AD') AS n_ad,
               count(*) FILTER (WHERE f.dmg = 'mixed') AS n_mixed,
               coalesce(sum(f.front), 0) AS n_front,
               coalesce(sum(f.ranged), 0) AS n_ranged,
               coalesce(sum(s.s), 0) AS strength,
               count(f.champion_id) AS known
        FROM parts p
        LEFT JOIN prof f USING (champion_id, role)
        LEFT JOIN strength s USING (champion_id, role)
        GROUP BY 1, 2
    """)


def _flags(n_ap, n_ad, n_mixed, n_front, n_ranged):
    return np.stack([
        (n_ap + n_mixed == 0), (n_ad + n_mixed <= 1), (n_front == 0), (n_front >= 3),
        (n_ranged <= 1), (n_ranged >= 4),
    ], axis=1).astype(float)


def comp_model(con: duckdb.DuckDBPyConnection, profiles: list[tuple], strength: dict[tuple[int, str], float],
               l2: float = 2.0) -> list[tuple]:
    """Rows (feature, coef, se, rate): logistic effect (log-odds) of each team-comp flag on winning,
    on top of the champions' draft-model strength (offset). ``rate`` = share of teams with the flag.
    Features are blue-minus-red differences of the team flags in :data:`COMP_FEATURES`."""
    con.execute("CREATE OR REPLACE TEMP TABLE strength (champion_id INTEGER, role VARCHAR, s DOUBLE)")
    con.executemany("INSERT INTO strength VALUES (?, ?, ?)", [(c, r, v) for (c, r), v in strength.items()])
    _team_counts(con, profiles)
    rows = con.execute("""
        SELECT b.y, b.w, b.n_ap, b.n_ad, b.n_mixed, b.n_front, b.n_ranged, b.strength,
               r.n_ap, r.n_ad, r.n_mixed, r.n_front, r.n_ranged, r.strength
        FROM team_comp b JOIN team_comp r ON r.match_id = b.match_id AND r.team = 200
        WHERE b.team = 100 AND b.known = 5 AND r.known = 5
    """).fetchnumpy()
    if len(rows["y"]) < 500:
        return []
    keys = list(rows)
    y, w = rows[keys[0]].astype(float), rows[keys[1]].astype(float)
    blue = [rows[k].astype(float) for k in keys[2:7]]
    red = [rows[k].astype(float) for k in keys[8:13]]
    fb, fr = _flags(*blue), _flags(*red)
    mono_b, mono_r = np.maximum(fb[:, 0], fb[:, 1]), np.maximum(fr[:, 0], fr[:, 1])
    ib = ((blue[3] >= 2) * mono_r)[:, None]
    ir = ((red[3] >= 2) * mono_b)[:, None]
    x = np.hstack([fb - fr, ib - ir])
    offset = rows[keys[7]].astype(float) - rows[keys[13]].astype(float)
    xx = np.hstack([np.ones((len(y), 1)), x])  # intercept = blue side
    beta = np.zeros(xx.shape[1])
    pen = np.full(xx.shape[1], l2)
    pen[0] = 0.0
    for _ in range(25):
        p = 1 / (1 + np.exp(-(xx @ beta + offset)))
        g = xx.T @ (w * (y - p)) - pen * beta
        h = (xx * (w * p * (1 - p))[:, None]).T @ xx + np.diag(pen)
        step = np.linalg.solve(h, g)
        beta += step
        if np.abs(step).max() < 1e-8:
            break
    se = np.sqrt(np.diag(np.linalg.inv(h)))
    rates = np.vstack([np.vstack([fb, fr]).mean(axis=0)[:, None], [[np.concatenate([ib, ir]).mean()]]]).ravel()
    out = [("blue_side", float(beta[0]), float(se[0]), 1.0)]
    out += [(f, float(b), float(s), float(r)) for f, b, s, r in zip(COMP_FEATURES, beta[1:], se[1:], rates,
                                                                     strict=True)]
    return out
