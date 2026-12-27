"""Build branches: what follows a chosen first item, and what to buy on the first back.

``path_rows`` returns, per champion, role and first legendary (0 = whatever it is):

* ``back``: everything bought on the first shop visit after the start ("1036x2+1001"), without
  potions and wards;
* ``boots``, ``item2``, ``item3``: the later slots of the build;
* ``late``: everything finished from the 4th item on;
* ``keystone``: the rune played with it.

WPA is ``win - p_ingame`` at the purchase, as in ``ingame.item_wpa``. For the first back it is also
corrected for the gold spent: a player with 1300 gold is ahead in ways the team-level model misses
(up to 3 points). A branch is pulled towards the same option over all first items, because the
exact combination alone is too noisy. Checked on held-out halves of 124k games (2026-12-23):

* second item given the first: +1.13 points for the pulled ranking, +0.94 ignoring the first item;
* late items (4th on) given the first: no better over all builds (+2.0 for the top three, like the
  general list), but for builds under 10% of a champion's games +2.9 against +1.4 (small sample), and
  42% of what those players buy against 29%. Pulled hard, as the pull made no difference;
* first back: +1.0 for the best option, +0.5 for the most popular one; within one gold budget the
  top options are close (+0.54 against +0.47).
"""

from __future__ import annotations

import duckdb

from .lanes import MATCH_SLICES, match_slice

BACK_FROM_MS, BACK_UNTIL_MS = 90_000, 900_000  # after the start purchases, before any late first back
BACK_VISIT_MS = 30_000  # purchases this close together are one shop visit
GOLD_STEP, GOLD_STEPS = 250, 7
SHRINK = {"back": 1000.0, "boots": 300.0, "item2": 300.0, "item3": 300.0, "late": 1000.0, "keystone": 300.0}
BASE_K = 50.0


def _gear(con: duckdb.DuckDBPyConnection, prices: dict[int, int]) -> None:
    con.execute("CREATE OR REPLACE TABLE gear (item_id INT PRIMARY KEY, gold INT)")
    if prices:
        con.executemany("INSERT INTO gear VALUES (?, ?)", sorted(prices.items()))


def _backs(con: duckdb.DuckDBPyConnection) -> None:
    """``backs``(match_id, participant_id, option, step, p): the first shop visit per player."""
    for i in range(MATCH_SLICES):
        head = "CREATE OR REPLACE TABLE backs AS" if i == 0 else "INSERT INTO backs"
        con.execute(f"""
            {head}
            WITH b AS (
                SELECT match_id, participant_id, ts, type,
                       CASE WHEN type = 'ITEM_PURCHASED' THEN item_id ELSE before_id END AS item_id,
                       CASE WHEN type = 'ITEM_PURCHASED' THEN 1 ELSE -1 END AS d
                FROM ev WHERE {match_slice(i)} AND type IN ('ITEM_PURCHASED', 'ITEM_UNDO')
                          AND ts > {BACK_FROM_MS} AND ts < {BACK_UNTIL_MS}
            ),
            g AS (SELECT b.*, gear.gold FROM b JOIN gear USING (item_id)),
            t AS (SELECT match_id, participant_id, min(ts) AS t0 FROM g WHERE d = 1 GROUP BY 1, 2),
            n AS (
                SELECT match_id, participant_id, item_id, any_value(t0) AS t0, any_value(gold) AS gold, sum(d) AS n
                FROM g JOIN t USING (match_id, participant_id)
                WHERE ts BETWEEN t0 AND t0 + {BACK_VISIT_MS}
                GROUP BY 1, 2, 3 HAVING sum(d) > 0
            ),
            v AS (
                SELECT match_id, participant_id, any_value(t0) AS t0, sum(gold * n) AS spent,
                       string_agg(CASE WHEN n > 1 THEN item_id || 'x' || n ELSE item_id::VARCHAR END, '+'
                                  ORDER BY gold DESC, item_id) AS option
                FROM n GROUP BY 1, 2
            ),
            -- One minute per player first. DuckDB guesses a slice has a few rows and would otherwise join
            -- every player to every minute of the game: 2 GB per slice at 1.3M games.
            q AS MATERIALIZED (
                SELECT v.match_id, v.participant_id, v.option, v.spent, i.p_blue
                FROM v JOIN (SELECT * FROM ig_p WHERE {match_slice(i)}) i
                  ON i.match_id = v.match_id AND i.minute = greatest(1, (v.t0 // 60000)::INT)
            )
            SELECT q.match_id, q.participant_id, q.option,
                   least(q.spent // {GOLD_STEP}, {GOLD_STEPS})::INT AS step,
                   CASE WHEN p.team = 100 THEN q.p_blue ELSE 1 - q.p_blue END AS p
            FROM q JOIN (SELECT * FROM parts WHERE {match_slice(i)}) p USING (match_id, participant_id)
        """)


def path_rows(con: duckdb.DuckDBPyConnection, prices: dict[int, int], *, min_first: int = 100,
              min_first_share: float = 0.02, min_games: int = 30, min_share: float = 0.01) -> list[tuple]:
    """Rows (champion_id, role, first_item, kind, option, games, share, wpa, wpa_se).

    ``share`` = part of the branch's games with this option. Call after ``ingame.item_wpa`` (needs
    ``buys_scored``, ``ig_p``) and ``loadouts.build_options`` (``ev``)."""
    _gear(con, prices)
    _backs(con)
    con.execute("""
        CREATE OR REPLACE TABLE back_gold AS
        SELECT b.step, sum(p.w * (p.y - b.p)) / nullif(sum(p.w), 0) AS off
        FROM backs b JOIN parts p USING (match_id, participant_id) GROUP BY 1
    """)
    # Partial sums per slice of matches; the full join would not fit in memory.
    con.execute("""CREATE OR REPLACE TABLE path_part (champion_id INT, role VARCHAR, first_item INT, kind VARCHAR,
                   option VARCHAR, n BIGINT, sw DOUBLE, sr DOUBLE, sv DOUBLE)""")
    for i in range(MATCH_SLICES):
        con.execute(f"""
            INSERT INTO path_part
            WITH p AS (SELECT * FROM parts WHERE {match_slice(i)}),
            s AS (SELECT * FROM buys_scored WHERE {match_slice(i)}),
            f AS (SELECT match_id, participant_id, item_id AS first_item, p FROM s WHERE slot = 1),
            b AS (
                SELECT k.match_id, k.participant_id, k.option, k.p, g.off
                FROM (SELECT * FROM backs WHERE {match_slice(i)}) k JOIN back_gold g USING (step)
            ),
            x AS (
                SELECT match_id, participant_id, 0 AS first_item, 'back' AS kind, option, p, off FROM b
                UNION ALL
                SELECT match_id, participant_id, first_item, 'back', option, b.p, off
                FROM b JOIN f USING (match_id, participant_id)
                UNION ALL
                -- one pair of boots per player: the first
                SELECT match_id, participant_id, first_item, 'boots', min_by(item_id, minute)::VARCHAR,
                       min_by(s.p, minute), 0
                FROM s JOIN f USING (match_id, participant_id) WHERE slot = 0 GROUP BY 1, 2, 3
                UNION ALL
                SELECT match_id, participant_id, first_item, 'item' || slot, item_id::VARCHAR, s.p, 0
                FROM s JOIN f USING (match_id, participant_id) WHERE slot IN (2, 3)
                UNION ALL
                SELECT match_id, participant_id, first_item, 'late', item_id::VARCHAR, s.p, 0
                FROM s JOIN f USING (match_id, participant_id) WHERE slot >= 4
                UNION ALL
                SELECT match_id, participant_id, first_item, 'keystone', p.rune_keystone::VARCHAR, f.p, 0
                FROM p JOIN f USING (match_id, participant_id) WHERE p.rune_keystone IS NOT NULL
            )
            SELECT p.champion_id, p.role, x.first_item, x.kind, x.option, count(*), sum(p.w),
                   sum(p.w * (p.y - x.p - x.off)), sum(p.w * p.w * x.p * (1 - x.p))
            FROM x JOIN p USING (match_id, participant_id)
            GROUP BY 1, 2, 3, 4, 5
        """)
    pull = "CASE kind " + " ".join(f"WHEN '{k}' THEN {v}" for k, v in SHRINK.items()) + " END"
    rows = con.execute(f"""
        WITH a AS (
            SELECT champion_id, role, first_item, kind, option, sum(n) AS n, sum(sw) AS sw, sum(sr) AS sr, sum(sv) AS sv
            FROM path_part GROUP BY 1, 2, 3, 4, 5
        ),
        -- the same option over all first items ('back' has its own row for that)
        parent AS (
            SELECT champion_id, role, kind, option, sum(sr) / (sum(sw) + {BASE_K}) AS m,
                   sqrt(sum(sv)) / (sum(sw) + {BASE_K}) AS se
            FROM a WHERE (kind = 'back') = (first_item = 0) GROUP BY 1, 2, 3, 4
        ),
        t AS (
            SELECT *, sum(n) OVER (PARTITION BY champion_id, role, first_item, kind) AS branch FROM a
        ),
        firsts AS (
            SELECT champion_id, role, first_item, max(n) AS n,
                   max(n) / sum(max(n)) OVER (PARTITION BY champion_id, role) AS share
            FROM (SELECT champion_id, role, first_item, sum(n) AS n FROM a WHERE kind = 'keystone' GROUP BY 1, 2, 3)
            GROUP BY 1, 2, 3
        )
        SELECT t.champion_id, t.role, t.first_item, t.kind, t.option, t.n::BIGINT, t.n / t.branch AS share,
               CASE WHEN t.first_item = 0 THEN q.m ELSE (t.sr + {pull} * q.m) / (t.sw + {pull}) END AS wpa,
               CASE WHEN t.first_item = 0 THEN q.se
                    ELSE sqrt(t.sv + ({pull} * q.se) * ({pull} * q.se)) / (t.sw + {pull}) END AS wpa_se
        FROM t JOIN parent q USING (champion_id, role, kind, option)
        LEFT JOIN firsts f USING (champion_id, role, first_item)
        WHERE t.n >= {min_games} AND t.n >= {min_share} * t.branch
          AND (t.first_item = 0 OR (f.n >= {min_first} AND f.share >= {min_first_share}))
        ORDER BY 1, 2, 3, 4, wpa DESC
    """).fetchall()
    for name in ("backs", "back_gold", "path_part", "gear"):
        con.execute(f"DROP TABLE IF EXISTS {name}")
    return rows
