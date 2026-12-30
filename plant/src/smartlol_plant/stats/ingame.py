"""In-game win model (M3) and item WPA at purchase time.

One row per (match, minute) from the timeline frames, seen from blue's side. Every feature can also
be computed live from the Live Client Data API (127.0.0.1:2999), so the client can run the same
model during a game:

* ``spent_gold``: total minus current gold in the timeline; live: sum of item prices of the
  inventory (Data Dragon ``gold.total``).
* kills, levels, CS: scoreboard; towers, inhibitors, dragons, elder, barons, heralds, grubs: the
  public event feed (``TurretKilled``, ``InhibKilled``, ``DragonKill``, ``BaronKill``, ...).
* ``baron_active``/``elder_active``/``inhibs_down``: derived from the times of those events.
* ``draft_z``: the draft model's pre-game log-odds for blue (from the bundle).

The model is a small LightGBM ensemble exported as its JSON tree dump; the Rust client walks the
trees directly (no ONNX runtime needed). ``predict(x) = sigmoid(sum of leaf values)``.

Item WPA: for each completed legendary/boots purchase, ``win - p_ingame`` at the minute of the
purchase, using out-of-fold predictions (2 folds) so a game never scores against a model trained on
it. This replaces M1's pre-game baseline for core items and removes its late-item bias.
"""

from __future__ import annotations

import json
import logging
import math

import duckdb
import numpy as np
import pyarrow as pa

from .lanes import MATCH_SLICES, match_slice

log = logging.getLogger(__name__)

FEATURES = [
    "minute", "draft_z",
    "kills", "spent_gold", "levels", "cs",
    "towers", "inhibs", "inhibs_down", "dragons", "elder", "barons", "heralds", "grubs",
    "baron_active", "elder_active",
    "blue_dragons", "red_dragons",  # soul race: 4 dragons wins the soul
]
BARON_BUFF_S, ELDER_BUFF_S, INHIB_RESPAWN_S = 180, 150, 300
MAX_MINUTE = 45
PARAMS = {
    "objective": "binary", "learning_rate": 0.05, "num_leaves": 15, "min_data_in_leaf": 200,
    "feature_fraction": 0.9, "bagging_fraction": 0.8, "bagging_freq": 1, "lambda_l2": 1.0,
    "verbose": -1, "num_threads": 3, "seed": 7,
}
ROUNDS = 300
# The per-frame grouping holds ~30 rows per game, so it needs smaller slices than the lane joins:
# with 16 of them the NAS build kept running out of its 2 GB at ~1.7M games.
FRAME_SLICES = 64


def build_frames(con: duckdb.DuckDBPyConnection, frames_glob: str) -> int:
    """Create ``ig``(match_id, minute, holdout, fold, w, y, *FEATURES) for games with a timeline.

    Needs ``games``, ``parts``, ``events_raw`` and ``team_full`` (draft model) in ``con``."""
    con.execute(f"CREATE OR REPLACE VIEW frames_raw AS SELECT * FROM {frames_glob}")
    con.execute(f"""
        CREATE OR REPLACE TABLE fr AS
        SELECT f.match_id, f.minute, any_value(f.ts) AS ts,
               sum(CASE WHEN f.participant_id <= 5 THEN 1 ELSE -1 END * (f.total_gold - f.current_gold)) AS spent_gold,
               sum(CASE WHEN f.participant_id <= 5 THEN 1 ELSE -1 END * f.level) AS levels,
               sum(CASE WHEN f.participant_id <= 5 THEN 1 ELSE -1 END * (f.cs + f.jungle_cs)) AS cs
        FROM frames_raw f SEMI JOIN games g ON g.match_id = f.match_id
        WHERE f.minute BETWEEN 1 AND {MAX_MINUTE}
        GROUP BY 1, 2 HAVING count(*) = 10
    """)
    # Objective events as +1 (blue gained it) / -1 (red gained it).
    con.execute("""
        CREATE OR REPLACE TABLE obj AS
        SELECT e.match_id, e.ts,
               CASE
                 WHEN e.type = 'CHAMPION_KILL' THEN 'kills'
                 WHEN e.type = 'BUILDING_KILL' AND e.building_type = 'TOWER_BUILDING' THEN 'towers'
                 WHEN e.type = 'BUILDING_KILL' AND e.building_type = 'INHIBITOR_BUILDING' THEN 'inhibs'
                 WHEN e.monster_sub_type = 'ELDER_DRAGON' THEN 'elder'
                 WHEN e.monster_type = 'DRAGON' THEN 'dragons'
                 WHEN e.monster_type = 'BARON_NASHOR' THEN 'barons'
                 WHEN e.monster_type = 'RIFTHERALD' THEN 'heralds'
                 WHEN e.monster_type = 'HORDE' THEN 'grubs'
               END AS kind,
               CASE
                 WHEN e.type = 'CHAMPION_KILL' THEN CASE WHEN e.victim_id > 5 THEN 1 ELSE -1 END
                 -- buildings carry the team that LOST them
                 WHEN e.type = 'BUILDING_KILL' THEN CASE WHEN e.team_id = 200 THEN 1 ELSE -1 END
                 ELSE CASE WHEN e.team_id = 100 THEN 1 WHEN e.team_id = 200 THEN -1 ELSE 0 END
               END AS s
        FROM events_raw e SEMI JOIN games g ON g.match_id = e.match_id
        WHERE e.type IN ('CHAMPION_KILL', 'BUILDING_KILL', 'ELITE_MONSTER_KILL')
    """)
    con.execute("DELETE FROM obj WHERE kind IS NULL OR s = 0")
    counts = ", ".join(f"coalesce(sum(o.s) FILTER (WHERE o.kind = '{k}'), 0) AS {k}"
                       for k in ("kills", "towers", "inhibs", "dragons", "elder", "barons", "heralds", "grubs"))
    for i in range(FRAME_SLICES):
        part = match_slice(i, slices=FRAME_SLICES)
        head = "CREATE OR REPLACE TABLE ig AS" if i == 0 else "INSERT INTO ig"
        con.execute(f"""
            {head}
            SELECT f.match_id, f.minute, g.holdout, (hash(f.match_id || 'fold') % 2)::INT AS fold, g.w,
                   g.blue_win AS y, f.minute::DOUBLE AS minute, t.z AS draft_z,
                   {counts},
                   f.spent_gold, f.levels, f.cs,
                   coalesce(sum(o.s) FILTER (WHERE o.kind = 'inhibs' AND o.ts > f.ts - {INHIB_RESPAWN_S * 1000}), 0)
                       AS inhibs_down,
                   coalesce(sum(o.s) FILTER (WHERE o.kind = 'barons' AND o.ts > f.ts - {BARON_BUFF_S * 1000}), 0)
                       AS baron_active,
                   coalesce(sum(o.s) FILTER (WHERE o.kind = 'elder' AND o.ts > f.ts - {ELDER_BUFF_S * 1000}), 0)
                       AS elder_active,
                   coalesce(count(*) FILTER (WHERE o.kind = 'dragons' AND o.s > 0), 0) AS blue_dragons,
                   coalesce(count(*) FILTER (WHERE o.kind = 'dragons' AND o.s < 0), 0) AS red_dragons
            FROM fr f
            JOIN (SELECT * FROM games WHERE {part}) g USING (match_id)
            JOIN (SELECT match_id, z FROM team_full WHERE team = 100 AND {part}) t
              ON t.match_id = f.match_id
            LEFT JOIN (SELECT * FROM obj WHERE {part}) o ON o.match_id = f.match_id AND o.ts <= f.ts
            WHERE {match_slice(i, "f.match_id", FRAME_SLICES)}
            GROUP BY ALL
        """)
    return con.execute("SELECT count(*) FROM ig").fetchall()[0][0]


# LightGBM needs nowhere near every frame of ~300k games (~10M rows): training sets are a fixed
# sample of whole games up to this size, and so is the holdout. Predictions still cover every frame.
TRAIN_MAX_ROWS = 3_000_000


# float32 is what the model gets anyway; casting in SQL halves the fetched size.
_COLS = ", ".join(f"{c}::FLOAT AS {c}" for c in FEATURES)


def _matrix(arr: dict) -> np.ndarray:
    """Feature matrix from fetched columns, dropping each column from ``arr`` as it is copied."""
    x = np.empty((len(arr[FEATURES[0]]), len(FEATURES)), dtype=np.float32)
    for i, c in enumerate(FEATURES):
        x[:, i] = arr.pop(c)
    return x


def _xy(con, where: str, max_rows: int | None = None):
    """float32 features + labels + weights; with max_rows, a deterministic sample of whole games."""
    if max_rows is not None:
        n = con.execute(f"SELECT count(*) FROM ig WHERE {where}").fetchall()[0][0]
        if n > max_rows:
            keep = max(1, int(1000 * max_rows / n))
            where = f"({where}) AND hash(match_id || 'train') % 1000 < {keep}"
    arr = con.execute(f"SELECT {_COLS}, y, w FROM ig WHERE {where} ORDER BY match_id, minute").fetchnumpy()
    x = _matrix(arr)
    return x, np.asarray(arr["y"], dtype=np.float32), np.asarray(arr["w"], dtype=np.float32)


def _train(x, y, w, rounds: int = ROUNDS):
    import lightgbm as lgb

    return lgb.train(PARAMS, lgb.Dataset(x, y, weight=w, feature_name=FEATURES, free_raw_data=True),
                     num_boost_round=rounds)


def _metrics(y, w, p, minutes) -> dict:
    from sklearn.metrics import roc_auc_score

    p = np.clip(p, 1e-6, 1 - 1e-6)
    out = {
        "logloss": float(-np.average(y * np.log(p) + (1 - y) * np.log(1 - p), weights=w)),
        "brier": float(np.average((p - y) ** 2, weights=w)),
        "brier_const": float(np.average((np.average(y, weights=w) - y) ** 2, weights=w)),
        "auc": float(roc_auc_score(y, p, sample_weight=w)) if len(set(y)) > 1 else float("nan"),
        "rows": int(len(y)),
    }
    # calibration: weighted mean prediction vs outcome per decile; max abs gap
    bins = np.clip((p * 10).astype(int), 0, 9)
    gaps = [abs(np.average(p[bins == b], weights=w[bins == b]) - np.average(y[bins == b], weights=w[bins == b]))
            for b in range(10) if w[bins == b].sum() > 50]
    out["calibration_max_gap"] = float(max(gaps)) if gaps else float("nan")
    for m in (10, 20, 30):
        sel = minutes == m
        if sel.sum() > 50 and len(set(y[sel])) > 1:
            out[f"auc_min{m}"] = float(roc_auc_score(y[sel], p[sel], sample_weight=w[sel]))
    return out


def fit(con: duckdb.DuckDBPyConnection, holdout_eval: bool = True) -> tuple[dict, dict]:
    """Train on everything; return (lightgbm JSON dump, metrics). Also writes out-of-fold
    predictions to table ``ig_p``(match_id, minute, p_blue) for item WPA."""
    metrics: dict = {}
    if holdout_eval:
        xt, yt, wt = _xy(con, "NOT holdout", TRAIN_MAX_ROWS)
        booster = _train(xt, yt, wt) if len(yt) else None
        del xt, yt, wt
        xh, yh, wh = _xy(con, "holdout", TRAIN_MAX_ROWS)
        if booster is not None and len(yh):
            metrics = _metrics(yh, wh, booster.predict(xh), xh[:, FEATURES.index("minute")])
        del xh, yh, wh, booster
    # out-of-fold predictions for WPA
    con.execute("CREATE OR REPLACE TABLE ig_p (match_id VARCHAR, minute INT, p_blue DOUBLE)")
    for fold in (0, 1):
        xa, ya, wa = _xy(con, f"fold <> {fold}", TRAIN_MAX_ROWS)
        booster = _train(xa, ya, wa) if len(ya) else None
        del xa, ya, wa
        if booster is None:
            continue
        # One slice of matches at a time: a whole fold is ~14M rows at 1M games.
        for i in range(MATCH_SLICES):
            arr = con.execute(f"SELECT match_id, minute::INT AS mi, {_COLS} FROM ig "
                              f"WHERE fold = {fold} AND {match_slice(i)}").fetchnumpy()
            if len(arr["mi"]) == 0:
                continue
            ids, mi = arr.pop("match_id"), arr.pop("mi")
            part = pa.table({"match_id": pa.array(ids, pa.string()), "minute": pa.array(mi, pa.int32()),
                             "p_blue": pa.array(booster.predict(_matrix(arr)), pa.float64())})
            del arr, ids, mi
            con.register("_ig_part", part)
            con.execute("INSERT INTO ig_p SELECT * FROM _ig_part")
            con.unregister("_ig_part")
            del part
        del booster
    x, y, w = _xy(con, "true", TRAIN_MAX_ROWS)
    booster = _train(x, y, w)
    del x, y, w
    return booster.dump_model(), metrics


def _scored_buys(con: duckdb.DuckDBPyConnection) -> None:
    """Table ``buys_scored``: each first purchase of a legendary/boots (slot 0 = boots, 1..6 = nth
    legendary) with the buyer's team, outcome, weight and out-of-fold win probability at that minute."""
    for i in range(MATCH_SLICES):
        head = "CREATE OR REPLACE TABLE buys_scored AS" if i == 0 else "INSERT INTO buys_scored"
        con.execute(f"""
            {head}
            WITH buys AS (
                SELECT e.match_id, e.participant_id, e.item_id, min(e.ts) AS ts,
                       (e.item_id IN (SELECT item_id FROM boot_items)) AS is_boots
                FROM ev e
                ANTI JOIN undone n ON n.match_id = e.match_id AND n.participant_id = e.participant_id
                                  AND n.item_id = e.item_id AND n.ts = e.ts
                WHERE e.type = 'ITEM_PURCHASED' AND {match_slice(i, "e.match_id")}
                  AND (e.item_id IN (SELECT item_id FROM legendary_items)
                       OR e.item_id IN (SELECT item_id FROM boot_items))
                GROUP BY 1, 2, 3
            ),
            ranked AS (
                SELECT *, CASE WHEN is_boots THEN 0 ELSE
                         row_number() OVER (PARTITION BY match_id, participant_id, is_boots
                                            ORDER BY ts, item_id) END AS slot
                FROM buys
            ),
            -- One minute per purchase first, for the same reason as in ``path._backs``.
            q AS MATERIALIZED (
                SELECT r.*, i.p_blue
                FROM ranked r JOIN (SELECT * FROM ig_p WHERE {match_slice(i)}) i
                  ON i.match_id = r.match_id
                 AND i.minute = greatest(1, least({MAX_MINUTE}, (r.ts // 60000)::INT))
                WHERE r.slot <= 6
            )
            SELECT q.match_id, q.participant_id, p.team, p.champion_id, p.role, q.item_id, q.slot, p.y, p.w,
                   q.ts / 60000.0 AS minute,
                   CASE WHEN p.team = 100 THEN q.p_blue ELSE 1 - q.p_blue END AS p
            FROM q JOIN (SELECT * FROM parts WHERE {match_slice(i)}) p USING (match_id, participant_id)
        """)


_AGG = """count(*) AS games, sum(y) AS wins,
               sum(w * (y - p)) / (sum(w) + {k}) AS wpa,
               sqrt(sum(w * w * p * (1 - p))) / nullif(sum(w), 0) AS wpa_se"""


def item_wpa(con: duckdb.DuckDBPyConnection, *, min_games: int = 20, shrink_k: float = 50.0) -> list[tuple]:
    """Rows (champion_id, role, item_id, slot, games, wins, wpa, wpa_se, avg_minute, avg_p).

    ``avg_p`` = the buyer's win probability just before buying: well above the slot's average means a
    "win more" item, bought mostly by players who were ahead anyway.
    ``slot`` 0 = boots, 1..6 = nth completed legendary. Needs ``core``-style purchase events in table
    ``ev`` and ``legendary_items``/``boot_items`` (from ``loadouts.build_options``)."""
    _scored_buys(con)
    return con.execute(f"""
        SELECT champion_id, role, item_id, slot, {_AGG.format(k=shrink_k)}, avg(minute) AS avg_minute,
               sum(w * p) / nullif(sum(w), 0) AS avg_p
        FROM buys_scored GROUP BY 1, 2, 3, 4
        HAVING count(*) >= {min_games}
        ORDER BY 1, 2, 4, wpa DESC
    """).fetchall()


def item_wpa_ctx(con: duckdb.DuckDBPyConnection, *, min_games: int = 20,
                 shrink_k: float = 50.0) -> list[tuple]:
    """Rows (champion_id, role, item_id, slot, ctx, games, wins, wpa, wpa_se): item WPA restricted to
    games where the buyer's enemies trigger flag ``ctx`` (table ``enemy_ctx`` from ``comp``).
    Call after :func:`item_wpa` (which builds ``buys_scored``)."""
    return con.execute(f"""
        SELECT b.champion_id, b.role, b.item_id, b.slot, c.ctx, {_AGG.format(k=shrink_k)}
        FROM buys_scored b JOIN enemy_ctx c ON c.match_id = b.match_id AND c.team = b.team
        GROUP BY 1, 2, 3, 4, 5
        HAVING count(*) >= {min_games}
        ORDER BY 1, 2, 4, 5, wpa DESC
    """).fetchall()


# Win probability before the purchase: under / over these = behind / ahead.
BEHIND_P, AHEAD_P = 0.40, 0.60


def item_wpa_state(con: duckdb.DuckDBPyConnection, *, min_games: int = 50,
                   shrink_k: float = 50.0) -> list[tuple]:
    """Rows (champion_id, role, item_id, slot, state, games, wins, wpa, wpa_se): item WPA split by how
    the game stood at the purchase: ``behind``, ``even`` or ``ahead``. Call after :func:`item_wpa`."""
    return con.execute(f"""
        SELECT champion_id, role, item_id, slot,
               CASE WHEN p < {BEHIND_P} THEN 'behind' WHEN p > {AHEAD_P} THEN 'ahead' ELSE 'even' END AS state,
               {_AGG.format(k=shrink_k)}
        FROM buys_scored
        GROUP BY 1, 2, 3, 4, 5
        HAVING count(*) >= {min_games}
        ORDER BY 1, 2, 4, 5, wpa DESC
    """).fetchall()


def model_json(dump: dict) -> str:
    """Compact JSON for the bundle: feature names + trees (split feature/threshold/children/leaf)."""
    def node(n: dict) -> dict:
        if "leaf_value" in n:
            return {"v": n["leaf_value"]}
        return {"f": n["split_feature"], "t": n["threshold"], "d": n["decision_type"],
                "m": n.get("default_left", True), "l": node(n["left_child"]), "r": node(n["right_child"])}

    trees = [node(t["tree_structure"]) for t in dump["tree_info"]]
    return json.dumps({"features": FEATURES, "trees": trees}, separators=(",", ":"))


def predict_json(model: dict, x: list[float]) -> float:
    """Reference evaluator for the exported JSON (the Rust client must match this)."""
    z = 0.0
    for t in model["trees"]:
        n = t
        while "v" not in n:
            val = x[n["f"]]
            go_left = n["m"] if math.isnan(val) else val <= n["t"]  # NaN -> default direction
            n = n["l"] if go_left else n["r"]
        z += n["v"]
    return 1.0 / (1.0 + np.exp(-z))
