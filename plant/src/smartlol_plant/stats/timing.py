"""When players buy things: parts ahead of their item, boots early or late, parts against one opponent.

What the rankings of finished items can't say. All of it is what players do, not a win rate: on 124k
games (2026-12-28) the order most players of a build choose was also the better or an equal one, but
the parts have too few games to tell. Found there:

* 92% of players with a Tear item 2nd have the Tear before their 1st item. No other part is bought
  ahead by everyone; some are by one champion (Tiamat on Rengar, Bami's Cinder on Zac).
* Boots come before the 1st item for most players in 12% of games (Yone 90%), and after the 2nd in
  7% (Rengar, Graves). Boots first in builds that rarely do it: -2.7 points at that purchase.
* Executioner's Calling by minute 10: 24% against Warwick top, 1% for the same champions otherwise.
"""

from __future__ import annotations

import duckdb

from .lanes import MATCH_SLICES, match_slice

HELD_MIN = 1.5  # bought at least this long before the item before it was finished: not the same visit
EARLY_GOLD = 400  # a Dagger or Sapphire Crystal lying around is no plan
PART_GOLD = (250, 1600)
PART_MINUTES = (1.5, 10.0)


def _bought(i: int) -> str:
    """Purchases in slice ``i`` as (match_id, participant_id, item_id, minute), without undone ones."""
    return f"""(
        SELECT match_id, participant_id, item_id, ts / 60000.0 AS minute FROM (
            SELECT *, lead(type) OVER w AS next_type, lead(ts) OVER w AS next_ts FROM (
                SELECT match_id, participant_id, ts, type,
                       CASE WHEN type = 'ITEM_UNDO' THEN before_id ELSE item_id END AS item_id
                FROM ev SEMI JOIN timing_parts t
                  ON t.part = CASE WHEN type = 'ITEM_UNDO' THEN before_id ELSE item_id END
                WHERE {match_slice(i)}
            ) WINDOW w AS (PARTITION BY match_id, participant_id, item_id ORDER BY ts)
        ) WHERE type = 'ITEM_PURCHASED' AND NOT (coalesce(next_type, '') = 'ITEM_UNDO' AND next_ts - ts < 180000))"""


def _parts(con: duckdb.DuckDBPyConnection, recipes: dict[int, set[int]], prices: dict[int, int]) -> None:
    con.execute("CREATE OR REPLACE TABLE timing_tree (item_id INT, part INT)")
    con.execute("CREATE OR REPLACE TABLE timing_parts (part INT PRIMARY KEY, gold INT)")
    tree = [(i, p) for i, ps in recipes.items() for p in sorted(ps)]
    if tree:
        con.executemany("INSERT INTO timing_tree VALUES (?, ?)", tree)
        con.executemany("INSERT INTO timing_parts VALUES (?, ?)",
                        sorted({(p, prices.get(p, 0)) for _, p in tree}))


def early_parts(con: duckdb.DuckDBPyConnection, *, min_games: int = 100, min_share: float = 0.5) -> list[tuple]:
    """``build_path`` rows of kind ``early2`` and ``early3``, first item 0, option ``part>item``: the
    share of players with ``item`` as their 2nd (3rd) who had bought ``part`` before the item before it was done."""
    # part 0 = everyone who bought the item
    con.execute("""CREATE OR REPLACE TABLE early_part (champion_id INT, role VARCHAR, item_id INT, slot INT, part INT,
                   n BIGINT)""")
    for i in range(MATCH_SLICES):
        con.execute(f"""
            INSERT INTO early_part
            WITH s AS MATERIALIZED (SELECT * FROM buys_scored WHERE {match_slice(i)}),
            x AS MATERIALIZED (
                SELECT s.match_id, s.participant_id, s.champion_id, s.role, s.item_id, s.slot,
                       q.minute AS prev
                FROM s JOIN s q ON q.match_id = s.match_id AND q.participant_id = s.participant_id
                               AND q.slot = s.slot - 1
                WHERE s.slot IN (2, 3)
            ),
            had AS (
                SELECT DISTINCT x.match_id, x.participant_id, x.champion_id, x.role, x.item_id, x.slot, t.part
                FROM x JOIN timing_tree t ON t.item_id = x.item_id
                JOIN timing_parts g ON g.part = t.part AND g.gold >= {EARLY_GOLD}
                JOIN {_bought(i)} b ON b.match_id = x.match_id AND b.participant_id = x.participant_id
                                   AND b.item_id = t.part AND b.minute <= x.prev - {HELD_MIN}
            ),
            -- a part of something finished by then went into that
            used AS (
                SELECT DISTINCT x.match_id, x.participant_id, x.item_id, t.part
                FROM x JOIN s ON s.match_id = x.match_id AND s.participant_id = x.participant_id
                             AND s.minute <= x.prev
                JOIN timing_tree t ON t.item_id = s.item_id
            )
            SELECT champion_id, role, item_id, slot, 0, count(*) FROM x GROUP BY 1, 2, 3, 4
            UNION ALL
            SELECT champion_id, role, item_id, slot, part, count(*)
            FROM had ANTI JOIN used USING (match_id, participant_id, item_id, part) GROUP BY 1, 2, 3, 4, 5
        """)
    rows = con.execute(f"""
        WITH a AS (SELECT * EXCLUDE (n), sum(n) AS n FROM early_part GROUP BY ALL),
        r AS (
            SELECT a.*, a.n / b.n AS share
            FROM a JOIN a b ON b.champion_id = a.champion_id AND b.role = a.role AND b.item_id = a.item_id
                           AND b.slot = a.slot AND b.part = 0
            WHERE a.part <> 0 AND b.n >= {min_games} AND a.n >= {min_share} * b.n
        )
        SELECT champion_id, role, 0, 'early' || slot, part || '>' || item_id, n::BIGINT, share, NULL, NULL
        FROM r
        -- the Ruby Crystal that went into a Bami's Cinder: only the Cinder counts
        WHERE NOT EXISTS (SELECT 1 FROM r o JOIN timing_tree t ON t.item_id = o.part AND t.part = r.part
                          WHERE o.champion_id = r.champion_id AND o.role = r.role AND o.item_id = r.item_id
                            AND o.slot = r.slot)
        ORDER BY 1, 2, 4, 5
    """).fetchall()
    con.execute("DROP TABLE early_part")
    return rows


def boots_at(con: duckdb.DuckDBPyConnection, *, min_games: int = 100) -> list[tuple]:
    """``build_path`` rows of kind ``boots_at`` per first item (0 = any): the share of players with
    finished boots ``before1`` (before the 1st item) and ``before2``, and of those who ``never`` got
    them with two items done. ``games`` = the players counted."""
    con.execute("CREATE OR REPLACE TABLE boots_part (champion_id INT, role VARCHAR, first_item INT,"
                " option VARCHAR, n BIGINT, yes BIGINT)")
    for i in range(MATCH_SLICES):
        con.execute(f"""
            INSERT INTO boots_part
            WITH g AS MATERIALIZED (
                SELECT any_value(champion_id) AS champion_id, any_value(role) AS role,
                       any_value(item_id) FILTER (slot = 1) AS first_item,
                       coalesce(min(minute) FILTER (slot = 0), 999) AS boots,
                       min(minute) FILTER (slot = 1) AS m1, min(minute) FILTER (slot = 2) AS m2
                FROM buys_scored WHERE {match_slice(i)} GROUP BY match_id, participant_id
                HAVING m1 IS NOT NULL
            ),
            o AS (
                SELECT champion_id, role, first_item, 'before1' AS option, boots < m1 AS yes FROM g
                UNION ALL
                SELECT champion_id, role, first_item, 'before2', boots < m2 FROM g WHERE m2 IS NOT NULL
                UNION ALL
                SELECT champion_id, role, first_item, 'never', boots = 999 FROM g WHERE m2 IS NOT NULL
            )
            SELECT champion_id, role, first_item, option, count(*), count(*) FILTER (yes) FROM o GROUP BY 1, 2, 3, 4
        """)
    rows = con.execute(f"""
        SELECT champion_id, role, coalesce(first_item, 0) AS first_item, 'boots_at', option, sum(n)::BIGINT AS games,
               sum(yes) / sum(n) AS share, NULL, NULL
        FROM boots_part GROUP BY GROUPING SETS ((champion_id, role, first_item, option), (champion_id, role, option))
        HAVING sum(n) >= {min_games} ORDER BY 1, 2, 3, 5
    """).fetchall()
    con.execute("DROP TABLE boots_part")
    return rows


def parts_vs_opponent(con: duckdb.DuckDBPyConnection, *, min_games: int = 100, min_option_games: int = 20,
                      min_shift: float = 0.1, min_z: float = 3.0) -> list[tuple]:
    """``loadout_vs`` rows of kind ``part``: parts bought by minute 10 clearly more against one lane
    opponent than against everyone else (see ``loadouts.vs_opponent``)."""
    con.execute("""CREATE OR REPLACE TABLE part_vs (champion_id INT, role VARCHAR, enemy_id INT, part INT,
                   n BIGINT)""")  # part 0 = the games of the matchup
    for i in range(MATCH_SLICES):
        con.execute(f"""
            INSERT INTO part_vs
            WITH p AS (SELECT * FROM parts WHERE {match_slice(i)}),
            l AS MATERIALIZED (
                SELECT a.match_id, a.participant_id, a.champion_id, a.role, b.champion_id AS enemy_id
                FROM p a JOIN p b ON b.match_id = a.match_id AND b.role = a.role AND b.team <> a.team
                -- without purchases (no timeline) it says nothing
                WHERE a.match_id IN (SELECT match_id FROM ev WHERE {match_slice(i)})
            ),
            b AS (
                SELECT DISTINCT match_id, participant_id, item_id AS part
                FROM {_bought(i)} x JOIN timing_parts t ON t.part = x.item_id
                WHERE minute BETWEEN {PART_MINUTES[0]} AND {PART_MINUTES[1]}
                  AND gold BETWEEN {PART_GOLD[0]} AND {PART_GOLD[1]}
            )
            SELECT champion_id, role, enemy_id, 0, count(*) FROM l GROUP BY 1, 2, 3
            UNION ALL
            SELECT champion_id, role, enemy_id, part, count(*)
            FROM l JOIN b USING (match_id, participant_id) GROUP BY 1, 2, 3, 4
        """)
    rows = con.execute(f"""
        WITH a AS (SELECT champion_id, role, enemy_id, part, sum(n) AS n FROM part_vs GROUP BY 1, 2, 3, 4),
        s AS (SELECT *, sum(n) OVER (PARTITION BY champion_id, role, part) AS part_all FROM a),
        r AS (
            SELECT s.*, g.n AS vs_all, g.part_all AS total, s.n / g.n AS share,
                   (s.part_all - s.n) / nullif(g.part_all - g.n, 0) AS usual
            FROM s JOIN s g ON g.champion_id = s.champion_id AND g.role = s.role AND g.enemy_id = s.enemy_id
                           AND g.part = 0
            WHERE s.part <> 0 AND s.n >= {min_option_games} AND g.n >= {min_games} AND g.part_all > g.n
        )
        SELECT champion_id, role, enemy_id, 'part', part::VARCHAR, n::BIGINT, share, usual FROM r
        WHERE share - usual >= {min_shift}
          AND share - usual >= {min_z} * sqrt(greatest(usual * (1 - usual), 0.01) * (1 / vs_all + 1 / (total - vs_all)))
        ORDER BY 1, 2, 3, 5
    """).fetchall()
    con.execute("DROP TABLE part_vs")
    return rows


def rows(con: duckdb.DuckDBPyConnection, recipes: dict[int, set[int]],
         prices: dict[int, int]) -> tuple[list[tuple], list[tuple]]:
    """Extra (``build_path``, ``loadout_vs``) rows. Call after ``ingame.item_wpa`` (``buys_scored``,
    ``ev``, ``parts``)."""
    _parts(con, recipes, prices)
    out = early_parts(con) + boots_at(con), parts_vs_opponent(con)
    for name in ("timing_tree", "timing_parts"):
        con.execute(f"DROP TABLE {name}")
    return out
