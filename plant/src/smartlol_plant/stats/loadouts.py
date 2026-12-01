"""Loadout options per player and their WPA (win probability added over the pre-game estimate)."""

from __future__ import annotations

import duckdb

KINDS = ["keystone", "runes", "spells", "start", "skill_max", "boots", "core1", "core2", "core3", "core_path"]
START_WINDOW_MS = 60_000
MIN_SKILL_LEVEL = 13


def _id_table(con: duckdb.DuckDBPyConnection, name: str, ids: set[int]) -> None:
    con.execute(f"CREATE OR REPLACE TEMP TABLE {name} (item_id INT PRIMARY KEY)")
    if ids:
        con.executemany(f"INSERT INTO {name} VALUES (?)", [(i,) for i in sorted(ids)])


def build_options(con: duckdb.DuckDBPyConnection, items: dict[str, set[int]]) -> None:
    """Create ``opts``(match_id, participant_id, champion_id, role, kind, option)."""
    _id_table(con, "legendary_items", items["legendary"])
    _id_table(con, "boot_items", items["boots"])
    con.execute("""
        CREATE OR REPLACE TEMP TABLE ev AS
        SELECT e.match_id, e.participant_id, e.ts, e.type, e.item_id, e.before_id, e.skill_slot, e.level_up_type
        FROM events_raw e SEMI JOIN games g ON g.match_id = e.match_id
        WHERE e.type IN ('ITEM_PURCHASED', 'ITEM_UNDO', 'SKILL_LEVEL_UP')
    """)
    con.execute(f"""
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
        UNION ALL
        -- starting items: purchases in the first minute minus undos, e.g. '1055+2003x2'
        SELECT p.match_id, p.participant_id, p.champion_id, p.role, 'start',
               string_agg(CASE WHEN s.n > 1 THEN s.item_id || 'x' || s.n ELSE s.item_id::VARCHAR END, '+'
                          ORDER BY s.item_id)
        FROM (
            SELECT match_id, participant_id, item_id, sum(d) AS n FROM (
                SELECT match_id, participant_id, item_id, 1 AS d FROM ev
                WHERE type = 'ITEM_PURCHASED' AND ts <= {START_WINDOW_MS}
                UNION ALL
                SELECT match_id, participant_id, before_id, -1 FROM ev
                WHERE type = 'ITEM_UNDO' AND ts <= {START_WINDOW_MS} AND before_id > 0
            ) GROUP BY 1, 2, 3 HAVING sum(d) > 0
        ) s JOIN parts p USING (match_id, participant_id)
        GROUP BY 1, 2, 3, 4
        UNION ALL
        -- skill max order: when Q/W/E reach rank 5 ('QEW'); unfinished skills last by points
        SELECT p.match_id, p.participant_id, p.champion_id, p.role, 'skill_max',
               string_agg(['Q', 'W', 'E'][k.skill_slot], '' ORDER BY k.t5 NULLS LAST, k.n DESC, k.skill_slot)
        FROM (
            SELECT match_id, participant_id, skill_slot, count(*) AS n,
                   min(CASE WHEN rn = 5 THEN ts END) AS t5
            FROM (
                SELECT *, row_number() OVER (PARTITION BY match_id, participant_id, skill_slot ORDER BY ts) AS rn
                FROM ev WHERE type = 'SKILL_LEVEL_UP' AND level_up_type = 'NORMAL' AND skill_slot BETWEEN 1 AND 3
            ) GROUP BY 1, 2, 3
        ) k JOIN parts p USING (match_id, participant_id)
        WHERE p.champ_level >= {MIN_SKILL_LEVEL}
        GROUP BY 1, 2, 3, 4 HAVING count(*) = 3
        UNION ALL
        SELECT p.match_id, p.participant_id, p.champion_id, p.role, 'boots', arg_min(e.item_id, e.ts)::VARCHAR
        FROM ev e SEMI JOIN boot_items b ON b.item_id = e.item_id
        JOIN parts p USING (match_id, participant_id)
        WHERE e.type = 'ITEM_PURCHASED'
        GROUP BY 1, 2, 3, 4
    """)
    # Core items: first three distinct legendaries in purchase order.
    con.execute("""
        CREATE OR REPLACE TEMP TABLE core AS
        SELECT match_id, participant_id, item_id,
               row_number() OVER (PARTITION BY match_id, participant_id ORDER BY t, item_id) AS rk
        FROM (
            SELECT e.match_id, e.participant_id, e.item_id, min(e.ts) AS t
            FROM ev e SEMI JOIN legendary_items l ON l.item_id = e.item_id
            WHERE e.type = 'ITEM_PURCHASED'
            GROUP BY 1, 2, 3
        )
    """)
    con.execute("""
        INSERT INTO opts
        SELECT p.match_id, p.participant_id, p.champion_id, p.role, 'core' || c.rk, c.item_id::VARCHAR
        FROM core c JOIN parts p USING (match_id, participant_id) WHERE c.rk <= 3
        UNION ALL
        SELECT p.match_id, p.participant_id, p.champion_id, p.role, 'core_path',
               string_agg(c.item_id::VARCHAR, '>' ORDER BY c.rk)
        FROM core c JOIN parts p USING (match_id, participant_id) WHERE c.rk <= 3
        GROUP BY 1, 2, 3, 4 HAVING count(*) = 3
    """)


def wpa_table(con: duckdb.DuckDBPyConnection, *, min_games: int = 20, shrink_k: float = 50.0) -> list[tuple]:
    """Rows (champion_id, role, kind, option, games, wins, pick_rate, win_rate, wpa, wpa_se).

    ``wpa`` = sum(w * (win - p_pre)) / (sum(w) + shrink_k): shrunk toward 0 for small samples.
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
               a.score / (a.wsum + {shrink_k}) AS wpa,
               sqrt(a.var) / nullif(a.wsum, 0) AS wpa_se
        FROM agg a JOIN tot t USING (champion_id, role, kind)
        WHERE a.games >= {min_games}
        ORDER BY 1, 2, 3, wpa DESC
    """).fetchall()
