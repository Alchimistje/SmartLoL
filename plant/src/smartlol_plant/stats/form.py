"""Per-game performance metrics ("form") and their benchmarks per champion-role.

The same per-game numbers feed two outputs:

* the bundle's ``champ_bench``: weighted mean and SD per champion-role and metric over the crawl, with the
  game weights of ``dataset`` (centred on the owner's elo), shrunk towards the role average with
  ``BENCH_K`` pseudo-games;
* the review export's ``form``: my own (and duo) games, one row per game and metric.

Metrics (``None`` when the data is missing, e.g. no timeline):

``cs10``        CS (lane + jungle) at minute 10
``gd15``        gold difference to the lane opponent at 15
``xpd15``       XP difference to the lane opponent at 15
``csd15``       CS difference to the lane opponent at 15
``deaths14``    deaths before 14:00
``vision_pm``   vision score per minute
``kp``          kill participation, (kills + assists) / team kills
``dmg_pm``      damage to champions per minute
``item1_min``   minute the first legendary item was bought

Needs tables ``parts`` (match_id, participant_id, team, role, champion_id, y, w, duration_s, kills, deaths,
assists, vision_score, damage_to_champions) and view ``events_raw``; the lane metrics need ``lanes.build_lane_diffs``
to have run (temp tables ``lf``, ``ld``).
"""

from __future__ import annotations

import duckdb

from .lanes import MATCH_SLICES, match_slice

METRICS = ["cs10", "gd15", "xpd15", "csd15", "deaths14", "vision_pm", "kp", "dmg_pm", "item1_min"]
# Lower is better for these; the client flips the sign when it says "better/worse".
LOWER_IS_BETTER = {"deaths14", "item1_min"}
BENCH_K = 30.0
MIN_BENCH_GAMES = 10


def build(con: duckdb.DuckDBPyConnection, legendary: set[int], *, have_lanes: bool) -> int:
    """Temp table ``form``(match_id, participant_id, champion_id, role, w, <METRICS>). Returns its row count.
    Needs table ``undone`` (``purchases.find_undone``)."""
    leg = ",".join(str(i) for i in legendary) or "NULL"
    # One scan of the events: early deaths (participant = victim) and legendary purchases.
    con.execute("CREATE OR REPLACE TEMP TABLE form_tl AS SELECT DISTINCT match_id FROM events_raw")
    con.execute(f"""
        CREATE OR REPLACE TEMP TABLE form_ev AS
        SELECT match_id, ts, type = 'CHAMPION_KILL' AS death,
               CASE WHEN type = 'CHAMPION_KILL' THEN victim_id ELSE participant_id END AS participant_id
        FROM events_raw e
        ANTI JOIN undone n ON n.match_id = e.match_id AND n.participant_id = e.participant_id
                          AND n.item_id = e.item_id AND n.ts = e.ts
        WHERE (type = 'CHAMPION_KILL' AND ts < 14 * 60000) OR (type = 'ITEM_PURCHASED' AND item_id IN ({leg}))
    """)
    lane_cols = "c.cs10, l.gd15, l.xpd15, l.csd15" if have_lanes else \
        "NULL::DOUBLE AS cs10, NULL::DOUBLE AS gd15, NULL::DOUBLE AS xpd15, NULL::DOUBLE AS csd15"
    for i in range(MATCH_SLICES):  # slices of whole matches keep the joins within the memory limit
        cond = match_slice(i)
        head = "CREATE OR REPLACE TEMP TABLE form AS" if i == 0 else "INSERT INTO form"
        lane = f"""
            LEFT JOIN (SELECT match_id, team, role, max(cs) FILTER (WHERE minute = 10) AS cs10
                       FROM lf WHERE {cond} GROUP BY 1, 2, 3) c
              ON c.match_id = p.match_id AND c.team = p.team AND c.role = p.role
            LEFT JOIN (SELECT * FROM ld WHERE {cond}) l
              ON l.match_id = p.match_id AND l.role = p.role AND l.champion_id = p.champion_id
        """ if have_lanes else ""
        con.execute(f"""
            {head}
            WITH ps AS (SELECT * FROM parts WHERE {cond}),
            tk AS (SELECT match_id, team, sum(kills) AS k FROM ps GROUP BY 1, 2),
            tl AS (SELECT match_id FROM form_tl WHERE {cond}),
            e AS (SELECT match_id, participant_id, count(*) FILTER (WHERE death) AS deaths,
                         min(ts) FILTER (WHERE NOT death) / 60000.0 AS item1
                  FROM form_ev WHERE {cond} GROUP BY 1, 2)
            SELECT p.match_id, p.participant_id, p.champion_id, p.role, p.w,
                   {lane_cols},
                   CASE WHEN tl.match_id IS NOT NULL THEN coalesce(e.deaths, 0) END::DOUBLE AS deaths14,
                   p.vision_score / (p.duration_s / 60.0) AS vision_pm,
                   CASE WHEN tk.k > 0 THEN (p.kills + p.assists) / tk.k END AS kp,
                   p.damage_to_champions / (p.duration_s / 60.0) AS dmg_pm,
                   e.item1 AS item1_min
            FROM ps p
            JOIN tk ON tk.match_id = p.match_id AND tk.team = p.team
            LEFT JOIN tl ON tl.match_id = p.match_id
            LEFT JOIN e ON e.match_id = p.match_id AND e.participant_id = p.participant_id
            {lane}
            WHERE p.duration_s >= 900
        """)
    con.execute("DROP TABLE form_ev")
    con.execute("DROP TABLE form_tl")
    return con.execute("SELECT count(*) FROM form").fetchone()[0]


def benchmarks(con: duckdb.DuckDBPyConnection) -> list[tuple]:
    """Rows (champion_id, role, metric, games, avg, sd): weighted, shrunk towards the role."""
    out = []
    for m in METRICS:
        rows = con.execute(f"""
            WITH x AS (SELECT champion_id, role, w, {m} AS v FROM form WHERE {m} IS NOT NULL AND w > 0),
            r AS (SELECT role, sum(w * v) / sum(w) AS mu,
                         sqrt(greatest(sum(w * v * v) / sum(w) - pow(sum(w * v) / sum(w), 2), 0)) AS sd
                  FROM x GROUP BY 1)
            SELECT x.champion_id, x.role, count(*) AS n, sum(x.w) AS sw, sum(x.w * x.v) AS swv,
                   sum(x.w * x.v * x.v) AS swv2, any_value(r.mu), any_value(r.sd)
            FROM x JOIN r USING (role) GROUP BY 1, 2 HAVING n >= {MIN_BENCH_GAMES}
        """).fetchall()
        for c, role, n, sw, swv, swv2, mu, sd in rows:
            # Effective sample size of the weighted games, so the shrink is in "games".
            k = BENCH_K * sw / n
            avg = (swv + k * mu) / (sw + k)
            var = max((swv2 + k * (sd * sd + mu * mu)) / (sw + k) - avg * avg, 0.0)
            out.append((c, role, m, int(n), round(avg, 3), round(var ** 0.5, 3)))
    return out


def own_rows(con: duckdb.DuckDBPyConnection) -> list[tuple]:
    """Rows (match_id, owner, metric, value); needs table ``mine``(match_id, owner, participant_id)."""
    cols = ", ".join(METRICS)
    rows = con.execute(f"""
        SELECT f.match_id, w.owner, {cols}
        FROM form f JOIN mine w USING (match_id, participant_id)
    """).fetchall()
    return [(r[0], r[1], m, round(float(v), 3)) for r in rows for m, v in zip(METRICS, r[2:], strict=True)
            if v is not None]
