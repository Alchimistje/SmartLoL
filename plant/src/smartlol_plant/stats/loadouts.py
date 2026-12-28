"""Loadout options per player and their WPA (win probability added over the pre-game estimate)."""

from __future__ import annotations

import duckdb

from .lanes import MATCH_SLICES, match_slice
from .purchases import find_undone

KINDS = ["keystone", "runes", "spells", "start", "skill_max", "boots", "core1", "core2", "core3", "core_path"]
START_WINDOW_MS = 60_000
MIN_SKILL_LEVEL = 13
# Start sets of one champion barely differ: across 16.24 the true spread is about 1 point, and under
# 300 games what shows is all noise. The usual pull let rare sets top the list at +5 (2026-12-28).
START_SHRINK_K = 1000.0


def _id_table(con: duckdb.DuckDBPyConnection, name: str, ids: set[int]) -> None:
    con.execute(f"CREATE OR REPLACE TABLE {name} (item_id INT PRIMARY KEY)")
    if ids:
        con.executemany(f"INSERT INTO {name} VALUES (?)", [(i,) for i in sorted(ids)])


def build_options(con: duckdb.DuckDBPyConnection, items: dict[str, set[int]]) -> None:
    """Create ``opts``(match_id, participant_id, champion_id, role, kind, option), and ``ev`` (item
    purchases and undos), ``undone``, ``legendary_items`` and ``boot_items`` for the steps after it."""
    _id_table(con, "legendary_items", items["legendary"])
    _id_table(con, "boot_items", items["boots"])
    _id_table(con, "trinket_items", items.get("trinkets", set()))
    find_undone(con, items["legendary"] | items["boots"])
    con.execute("""
        CREATE OR REPLACE TABLE ev AS
        SELECT e.match_id, e.participant_id, e.ts, e.type, e.item_id, e.before_id
        FROM events_raw e SEMI JOIN games g ON g.match_id = e.match_id
        WHERE e.type IN ('ITEM_PURCHASED', 'ITEM_UNDO')
    """)
    con.execute("""
        CREATE OR REPLACE TABLE skill_ev AS
        SELECT e.match_id, e.participant_id, e.ts, e.skill_slot
        FROM events_raw e SEMI JOIN games g ON g.match_id = e.match_id
        WHERE e.type = 'SKILL_LEVEL_UP' AND e.level_up_type = 'NORMAL' AND e.skill_slot BETWEEN 1 AND 3
    """)
    con.execute("""
        CREATE OR REPLACE TABLE opts AS
        SELECT match_id, participant_id, champion_id, role, 'keystone' AS kind,
               rune_keystone::VARCHAR AS option
        FROM parts WHERE rune_keystone IS NOT NULL
        UNION ALL
        SELECT match_id, participant_id, champion_id, role, 'runes',
               rune_primary_style || ':' || rune_keystone || ',' || array_to_string(rune_primary, ',')
               || '|' || rune_sub_style || ':' || array_to_string(list_sort(rune_sub), ',')
               || '|' || array_to_string(rune_shards, ',')
        FROM parts WHERE rune_keystone IS NOT NULL
        UNION ALL
        SELECT match_id, participant_id, champion_id, role, 'spells',
               least(spell1, spell2) || '+' || greatest(spell1, spell2)
        FROM parts WHERE spell1 IS NOT NULL
    """)
    # The rest groups events per player. One kind and one slice of matches at a time: the state of
    # those groups can't be moved to disk, and all of them at once outgrew the limit at 1.3M games.
    for i in range(MATCH_SLICES):
        for query in _event_options(i):
            con.execute(f"INSERT INTO opts {query}")
    con.execute("DROP TABLE skill_ev")


def _event_options(i: int) -> list[str]:
    """Queries for the options that come from events, for match slice ``i``."""
    players = f"""(SELECT match_id, participant_id, champion_id, role, champ_level
                   FROM parts WHERE {match_slice(i)}) p"""
    bought = f"""(SELECT e.match_id, e.participant_id, e.item_id, e.ts FROM ev e
                  ANTI JOIN undone n ON n.match_id = e.match_id AND n.participant_id = e.participant_id
                                    AND n.item_id = e.item_id AND n.ts = e.ts
                  WHERE e.type = 'ITEM_PURCHASED' AND {match_slice(i, "e.match_id")})"""
    # Core items: first three distinct legendaries in purchase order.
    core = f"""(
        SELECT match_id, participant_id, item_id,
               row_number() OVER (PARTITION BY match_id, participant_id ORDER BY t, item_id) AS rk
        FROM (SELECT e.match_id, e.participant_id, e.item_id, min(e.ts) AS t
              FROM {bought} e SEMI JOIN legendary_items l ON l.item_id = e.item_id GROUP BY 1, 2, 3)
        QUALIFY rk <= 3)"""
    return [
        # starting items: purchases in the first minute minus undos, e.g. '1055+2003x2'. No trinkets: they
        # are free, and clicking one twice (or not at all) split the same start over several options.
        f"""
        SELECT p.match_id, p.participant_id, p.champion_id, p.role, 'start',
               string_agg(CASE WHEN s.n > 1 THEN s.item_id || 'x' || s.n ELSE s.item_id::VARCHAR END, '+'
                          ORDER BY s.item_id)
        FROM (
            SELECT match_id, participant_id, item_id, sum(d) AS n FROM (
                SELECT match_id, participant_id, item_id, 1 AS d FROM ev
                WHERE type = 'ITEM_PURCHASED' AND ts <= {START_WINDOW_MS} AND {match_slice(i)}
                UNION ALL
                SELECT match_id, participant_id, before_id, -1 FROM ev
                WHERE type = 'ITEM_UNDO' AND ts <= {START_WINDOW_MS} AND before_id > 0 AND {match_slice(i)}
            ) GROUP BY 1, 2, 3 HAVING sum(d) > 0
        ) s ANTI JOIN trinket_items t ON t.item_id = s.item_id
        JOIN {players} USING (match_id, participant_id)
        GROUP BY 1, 2, 3, 4
        """,
        # skill max order: when Q/W/E reach rank 5 ('QEW'); unfinished skills last by points
        f"""
        SELECT p.match_id, p.participant_id, p.champion_id, p.role, 'skill_max',
               string_agg(['Q', 'W', 'E'][k.skill_slot], '' ORDER BY k.t5 NULLS LAST, k.n DESC, k.skill_slot)
        FROM (
            SELECT match_id, participant_id, skill_slot, count(*) AS n,
                   min(CASE WHEN rn = 5 THEN ts END) AS t5
            FROM (
                SELECT *, row_number() OVER (PARTITION BY match_id, participant_id, skill_slot ORDER BY ts) AS rn
                FROM skill_ev WHERE {match_slice(i)}
            ) GROUP BY 1, 2, 3
        ) k JOIN {players} USING (match_id, participant_id)
        WHERE p.champ_level >= {MIN_SKILL_LEVEL}
        GROUP BY 1, 2, 3, 4 HAVING count(*) = 3
        """,
        f"""
        SELECT p.match_id, p.participant_id, p.champion_id, p.role, 'boots', arg_min(e.item_id, e.ts)::VARCHAR
        FROM {bought} e SEMI JOIN boot_items b ON b.item_id = e.item_id
        JOIN {players} USING (match_id, participant_id)
        GROUP BY 1, 2, 3, 4
        """,
        f"""
        WITH c AS MATERIALIZED {core}
        SELECT p.match_id, p.participant_id, p.champion_id, p.role, 'core' || c.rk, c.item_id::VARCHAR
        FROM c JOIN {players} USING (match_id, participant_id)
        UNION ALL
        SELECT p.match_id, p.participant_id, p.champion_id, p.role, 'core_path',
               string_agg(c.item_id::VARCHAR, '>' ORDER BY c.rk)
        FROM c JOIN {players} USING (match_id, participant_id)
        GROUP BY 1, 2, 3, 4 HAVING count(*) = 3
        """,
    ]


def wpa_table(con: duckdb.DuckDBPyConnection, *, min_games: int = 20, shrink_k: float = 50.0) -> list[tuple]:
    """Rows (champion_id, role, kind, option, games, wins, pick_rate, win_rate, wpa, wpa_se).

    ``wpa`` = sum(w * (win - p_pre)) / (sum(w) + shrink_k): shrunk toward 0 for small samples
    (start sets with ``START_SHRINK_K``).
    ``p_pre`` is the full draft model's win probability for the player's team (table team_full).
    """
    return con.execute(f"""
        WITH o AS (
            SELECT o.champion_id, o.role, o.kind, o.option, p.y, p.w, t.p
            FROM opts o
            JOIN parts p USING (match_id, participant_id)
            JOIN team_full t ON t.match_id = p.match_id AND t.team = p.team
        ),
        agg AS (
            SELECT champion_id, role, kind, option, count(*) AS games, sum(y) AS wins,
                   sum(w) AS wsum, sum(w * (y - p)) AS score, sum(w * w * p * (1 - p)) AS var
            FROM o GROUP BY 1, 2, 3, 4
        ),
        tot AS (SELECT champion_id, role, kind, sum(games) AS n FROM agg GROUP BY 1, 2, 3)
        SELECT a.champion_id, a.role, a.kind, a.option, a.games, a.wins,
               a.games / t.n AS pick_rate, a.wins / a.games AS win_rate,
               a.score / (a.wsum + CASE WHEN a.kind = 'start' THEN {START_SHRINK_K} ELSE {shrink_k} END) AS wpa,
               sqrt(a.var) / nullif(a.wsum, 0) AS wpa_se
        FROM agg a JOIN tot t USING (champion_id, role, kind)
        WHERE a.games >= {min_games}
        ORDER BY 1, 2, 3, wpa DESC
    """).fetchall()


VS_KINDS = ("keystone", "spells", "boots")


def vs_opponent(con: duckdb.DuckDBPyConnection, *, min_games: int = 100, min_option_games: int = 20,
                min_shift: float = 0.05, min_z: float = 3.0) -> list[tuple]:
    """Options players pick clearly more against one lane opponent.

    Rows (champion_id, role, enemy_id, kind, option, games, share, usual_share): ``games`` with the
    option in the matchup, its ``share`` there and against everyone else. Pick rates only: win rates
    per opponent did not improve the advice on held-out games (2026-12-23), so ``wpa_table`` stays
    over all games.
    """
    con.execute("""
        CREATE OR REPLACE TABLE lane_enemy AS
        SELECT a.match_id, a.participant_id, b.champion_id AS enemy_id
        FROM parts a JOIN parts b ON b.match_id = a.match_id AND b.role = a.role AND b.team <> a.team
    """)
    out: list[tuple] = []
    for kind in VS_KINDS:  # one at a time keeps the memory down
        out += con.execute(f"""
            WITH x AS (
                SELECT o.champion_id, o.role, e.enemy_id, o.option, count(*) AS n
                FROM opts o JOIN lane_enemy e USING (match_id, participant_id)
                WHERE o.kind = '{kind}' GROUP BY 1, 2, 3, 4
            ),
            s AS (
                SELECT *, sum(n) OVER (PARTITION BY champion_id, role, enemy_id) AS vs_all,
                       sum(n) OVER (PARTITION BY champion_id, role, option) AS opt_all,
                       sum(n) OVER (PARTITION BY champion_id, role) AS total
                FROM x
            ),
            r AS (
                SELECT *, n / vs_all AS share, (opt_all - n) / (total - vs_all) AS usual
                FROM s WHERE vs_all >= {min_games} AND n >= {min_option_games} AND total > vs_all
            )
            SELECT champion_id, role, enemy_id, '{kind}', option, n, share, usual FROM r
            WHERE share - usual >= {min_shift}
              AND share - usual >= {min_z} * sqrt(greatest(usual * (1 - usual), 0.01)
                                                  * (1 / vs_all + 1 / (total - vs_all)))
            ORDER BY 1, 2, 3, 5
        """).fetchall()
    con.execute("DROP TABLE lane_enemy")
    return out
