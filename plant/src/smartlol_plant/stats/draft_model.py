"""Additive log-odds draft model.

logit P(team wins) = side + sum(strength[ally]) - sum(strength[enemy])
                     + sum(synergy[ally pairs]) - sum(synergy[enemy pairs])
                     + sum(counter[ally vs enemy])

Stage 1 fits ``strength`` (one coefficient per champion-role) with a weighted, L2-regularised
logistic regression; the L2 penalty is a Normal(0, strength_sd) prior. Stage 2 estimates each
pair term by one Newton step on the stage-1 residuals. How far it may move from 0 depends on how much
pairs of those two roles really differ (top vs top: a lot; support vs enemy top: hardly), which is
measured from the data itself (empirical Bayes), so pairs with few games stay close to 0.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field

import duckdb
import numpy as np
from scipy import sparse
from sklearn.linear_model import LogisticRegression


@dataclass
class ModelConfig:
    strength_sd: float = 0.2
    pair_sd: float = 0.03  # start value; the spread per role pair is estimated from the data
    min_pair_games: int = 5


@dataclass
class DraftModel:
    side: float  # log-odds bonus for blue side
    strength: dict[tuple[int, str], float]
    metrics: dict[str, float]
    pair_spread: dict[str, float] = field(default_factory=dict)  # "counter:TOP-TOP" -> SD of real effects


def _sigmoid(x):
    return 1.0 / (1.0 + np.exp(-x))


def _design(con: duckdb.DuckDBPyConnection, where: str):
    """Sparse game x champion-role matrix (+1 blue, -1 red). Fetched as number columns: ten Python
    tuples per game took several GB on a full patch."""
    keys = con.execute(f"""
        SELECT DISTINCT p.champion_id, p.role FROM games g JOIN parts p USING (match_id) WHERE {where}
    """).fetchall()
    index = {k: i for i, k in enumerate(sorted(keys))}
    con.execute("CREATE OR REPLACE TABLE _cols (champion_id INT, role VARCHAR, col INT)")
    if index:
        con.executemany("INSERT INTO _cols VALUES (?, ?, ?)", [(c, r, i) for (c, r), i in index.items()])
    con.execute(f"""
        CREATE OR REPLACE TABLE _rows AS
        SELECT g.match_id, (row_number() OVER (ORDER BY g.match_id) - 1)::INT AS row,
               g.blue_win::DOUBLE AS y, g.w::DOUBLE AS w
        FROM games g WHERE {where} AND EXISTS (FROM parts p WHERE p.match_id = g.match_id)
    """)
    g = con.execute("SELECT y, w FROM _rows ORDER BY row").fetchnumpy()
    cells = con.execute("""
        SELECT r.row, c.col, (CASE WHEN p.team = 100 THEN 1 ELSE -1 END)::TINYINT AS v
        FROM parts p JOIN _rows r USING (match_id) JOIN _cols c USING (champion_id, role)
    """).fetchnumpy()
    con.execute("DROP TABLE _rows")
    con.execute("DROP TABLE _cols")
    y, w = np.asarray(g["y"]), np.asarray(g["w"])
    x = sparse.csr_matrix((np.asarray(cells["v"], dtype=float), (cells["row"], cells["col"])),
                          shape=(len(y), len(index)))
    x.sort_indices()
    return x, y, w, index


def _metrics(y, w, p) -> dict[str, float]:
    p = np.clip(p, 1e-6, 1 - 1e-6)
    wsum = w.sum() or 1.0
    logloss = float(-(w * (y * np.log(p) + (1 - y) * np.log(1 - p))).sum() / wsum)
    brier = float((w * (p - y) ** 2).sum() / wsum)
    order = np.argsort(p)
    ranks = np.empty_like(order, dtype=float)
    ranks[order] = np.arange(1, len(p) + 1)
    n_pos, n_neg = (y == 1).sum(), (y == 0).sum()
    auc = float((ranks[y == 1].sum() - n_pos * (n_pos + 1) / 2) / (n_pos * n_neg)) if n_pos and n_neg else 0.5
    return {"logloss": logloss, "brier": brier, "auc": auc, "n": int(len(y))}


def fit_strength(con: duckdb.DuckDBPyConnection, cfg: ModelConfig, where: str = "true") -> DraftModel:
    x, y, w, index = _design(con, where)
    if len(y) < 10:
        raise ValueError(f"not enough games to fit ({len(y)})")
    # sklearn minimises C * sum(w * loss) + 0.5 * ||beta||^2  ->  prior sd^2 = C (per unit weight)
    clf = LogisticRegression(C=cfg.strength_sd**2, solver="lbfgs", max_iter=2000)
    clf.fit(x, y, sample_weight=w)
    coef = clf.coef_[0]
    strength = {k: float(coef[i]) for k, i in index.items()}
    return DraftModel(side=float(clf.intercept_[0]), strength=strength, metrics={})


def team_logits(con: duckdb.DuckDBPyConnection, model: DraftModel, table: str = "team_base") -> None:
    """Create ``table``(match_id, team, z): stage-1 log-odds of each team winning."""
    con.execute("CREATE OR REPLACE TABLE _strength (champion_id INT, role VARCHAR, s DOUBLE)")
    con.executemany("INSERT INTO _strength VALUES (?, ?, ?)",
                    [(c, r, s) for (c, r), s in model.strength.items()])
    con.execute(f"""
        CREATE OR REPLACE TABLE {table} AS
        WITH ts AS (
            SELECT p.match_id, p.team, sum(coalesce(s.s, 0)) AS s
            FROM parts p LEFT JOIN _strength s USING (champion_id, role)
            GROUP BY 1, 2
        )
        SELECT a.match_id, a.team,
               a.s - b.s + CASE WHEN a.team = 100 THEN ({model.side}) ELSE ({-model.side}) END AS z
        FROM ts a JOIN ts b ON a.match_id = b.match_id AND a.team <> b.team
    """)


def _true_var(s: np.ndarray, i: np.ndarray, j: np.ndarray, start: float, iters: int = 30) -> float:
    """Variance of the real pair effects (log-odds) behind noisy scores.

    ``s`` = sum of residuals, ``i`` = information, ``j`` = variance of ``s`` from chance alone.
    Method of moments: E[s^2] = j + v * i^2, weighted by how precisely each pair is known."""
    v = start
    for _ in range(iters):
        var = (j + v * i * i) ** 2
        v = max(float((i * i * (s * s - j) / var).sum() / (i**4 / var).sum()), 1e-6)
    return v


def fit_pairs(con: duckdb.DuckDBPyConnection, cfg: ModelConfig, where: str = "true") -> dict[str, float]:
    """Create ``synergy`` and ``counter`` tables from stage-1 residuals (needs ``team_base``).

    Returns the estimated spread (SD, log-odds) per kind and role pair."""
    con.execute(f"""
        CREATE OR REPLACE TABLE pt AS
        SELECT p.match_id, p.participant_id, p.team, p.champion_id, p.role, p.y, p.w, p.holdout,
               1 / (1 + exp(-t.z)) AS p
        FROM parts p JOIN team_base t USING (match_id, team)
        WHERE {where}
    """)
    spread: dict[str, float] = {}
    for name, cond in (("synergy", "a.team = b.team AND a.participant_id <> b.participant_id"),
                       ("counter", "a.team <> b.team")):
        con.execute(f"""
            CREATE OR REPLACE TABLE _score AS
            SELECT a.champion_id, a.role, b.champion_id AS other_id, b.role AS other_role,
                   least(a.role, b.role) || '-' || greatest(a.role, b.role) AS pair,
                   count(*) AS games, sum(a.y) AS wins,
                   sum(a.w * (a.y - a.p)) AS s, sum(a.w * a.p * (1 - a.p)) AS i,
                   sum(a.w * a.w * a.p * (1 - a.p)) AS j
            FROM pt a JOIN pt b ON a.match_id = b.match_id AND {cond}
            GROUP BY ALL
            HAVING count(*) >= {cfg.min_pair_games}
        """)
        con.execute("CREATE OR REPLACE TABLE _spread (pair VARCHAR, v DOUBLE)")
        for (pair,) in con.execute("SELECT DISTINCT pair FROM _score ORDER BY 1").fetchall():
            c = con.execute("SELECT s, i, j FROM _score WHERE pair = ? AND i > 0", [pair]).fetchnumpy()
            if len(c["s"]) == 0:
                continue
            v = _true_var(*(np.asarray(c[k], dtype=float) for k in ("s", "i", "j")), start=cfg.pair_sd**2)
            con.execute("INSERT INTO _spread VALUES (?, ?)", [pair, v])
            spread[f"{name}:{pair}"] = round(math.sqrt(v), 4)
        # j / i is the average game weight: the prior is scaled by it so weights cancel out.
        con.execute(f"""
            CREATE OR REPLACE TABLE {name} AS
            SELECT champion_id, role, other_id, other_role, games, wins, s / (i + j / (i * v)) AS delta
            FROM _score JOIN _spread USING (pair) WHERE i > 0
        """)
        con.execute("DROP TABLE _score")
        con.execute("DROP TABLE _spread")
    return spread


SCORE_BATCHES = 32


def full_logits(con: duckdb.DuckDBPyConnection, base: str = "team_base", out: str = "team_full",
                pair_scale: float = 1.0) -> None:
    """Stage-1 logits plus ``pair_scale`` x pair terms, per team: ``out``(match_id, team, z, p).

    Pair terms are estimated independently on shared residuals, so their sum over-counts;
    ``pair_scale`` (fitted on the holdout) corrects that.

    Runs in ``SCORE_BATCHES`` slices of the matches: in one go, the joins over 11 M player rows
    ran out of the NAS bundler's 2 GB, and at 1.3M games 8 slices left little room.
    """
    a = float(pair_scale)
    con.execute(f"CREATE OR REPLACE TABLE {out} (match_id VARCHAR, team SMALLINT, z DOUBLE, p DOUBLE)")
    for k in range(SCORE_BATCHES):
        _score_batch(con, base, out, a, f"hash(match_id) % {SCORE_BATCHES} = {k}")


def _score_batch(con: duckdb.DuckDBPyConnection, base: str, out: str, a: float, batch: str) -> None:
    con.execute(f"""
        INSERT INTO {out}
        WITH pb AS MATERIALIZED (
            SELECT match_id, participant_id, team, champion_id, role FROM parts WHERE {batch}
        ),
        syn AS (
            SELECT a.match_id, a.team, sum(coalesce(s.delta, 0)) / 2 AS v
            FROM pb a JOIN pb b ON a.match_id = b.match_id AND a.team = b.team
                                     AND a.participant_id <> b.participant_id
            LEFT JOIN synergy s ON s.champion_id = a.champion_id AND s.role = a.role
                               AND s.other_id = b.champion_id AND s.other_role = b.role
            GROUP BY 1, 2
        ),
        cnt AS (
            SELECT a.match_id, a.team, sum(coalesce(c.delta, 0)) AS v
            FROM pb a JOIN pb b ON a.match_id = b.match_id AND a.team <> b.team
            LEFT JOIN counter c ON c.champion_id = a.champion_id AND c.role = a.role
                               AND c.other_id = b.champion_id AND c.other_role = b.role
            GROUP BY 1, 2
        )
        SELECT t.match_id, t.team,
               t.z + {a} * (s1.v - s2.v + (c1.v - c2.v) / 2) AS z,
               1 / (1 + exp(-(t.z + {a} * (s1.v - s2.v + (c1.v - c2.v) / 2)))) AS p
        FROM (SELECT * FROM {base} WHERE {batch}) t
        JOIN syn s1 ON s1.match_id = t.match_id AND s1.team = t.team
        JOIN syn s2 ON s2.match_id = t.match_id AND s2.team <> t.team
        JOIN cnt c1 ON c1.match_id = t.match_id AND c1.team = t.team
        JOIN cnt c2 ON c2.match_id = t.match_id AND c2.team <> t.team
    """)


def evaluate(con: duckdb.DuckDBPyConnection, cfg: ModelConfig) -> dict[str, float]:
    """Fit on the training split, score the holdout: constant, strength-only and full model."""
    model = fit_strength(con, cfg, "NOT g.holdout")
    team_logits(con, model)
    fit_pairs(con, cfg, "NOT p.holdout")
    full_logits(con)
    rows = con.execute("""
        SELECT g.blue_win, g.w, b.z, f.z
        FROM games g
        JOIN team_base b ON b.match_id = g.match_id AND b.team = 100
        JOIN team_full f ON f.match_id = g.match_id AND f.team = 100
        WHERE g.holdout
    """).fetchall()
    if not rows:
        return {}
    arr = np.array(rows, dtype=float)
    y, w, zb, zf = arr[:, 0], arr[:, 1], arr[:, 2], arr[:, 3]
    scale = _fit_scale(y, w, zb, zf - zb)
    train_rate = con.execute("SELECT sum(w * blue_win) / sum(w) FROM games WHERE NOT holdout").fetchone()[0]
    out: dict[str, float] = {"pair_scale": scale}
    for label, p in (("const", np.full_like(y, train_rate)), ("strength", _sigmoid(zb)),
                     ("full", _sigmoid(zb + scale * (zf - zb)))):
        for k, v in _metrics(y, w, p).items():
            out[f"{label}_{k}"] = v
    return out


def _fit_scale(y, w, z0, d, iters: int = 25) -> float:
    """1-D weighted logistic fit of a in sigmoid(z0 + a*d), clipped to [0, 1]."""
    a = 0.5
    for _ in range(iters):
        p = _sigmoid(z0 + a * d)
        grad = (w * (y - p) * d).sum()
        hess = (w * p * (1 - p) * d * d).sum() + 1e-9
        a = float(np.clip(a + grad / hess, 0.0, 1.0))
    return a


def fit(con: duckdb.DuckDBPyConnection, cfg: ModelConfig, holdout_eval: bool = True) -> DraftModel:
    """Evaluate on a holdout (optional), then fit everything on all games and leave
    ``team_base``, ``team_full``, ``synergy`` and ``counter`` tables in ``con``."""
    metrics = evaluate(con, cfg) if holdout_eval else {}
    model = fit_strength(con, cfg)
    team_logits(con, model)
    model.pair_spread = fit_pairs(con, cfg)
    full_logits(con, pair_scale=metrics.get("pair_scale", 1.0))
    model.metrics = metrics
    return model


def blind_risk(con: duckdb.DuckDBPyConnection, min_games: int = 20, worst: int = 3) -> dict[tuple[int, str], float]:
    """Mean size of the ``worst`` most negative lane-counter deltas a champion-role faces."""
    rows = con.execute(f"""
        SELECT champion_id, role, avg(-delta) FROM (
            SELECT champion_id, role, delta,
                   row_number() OVER (PARTITION BY champion_id, role ORDER BY delta) AS rk
            FROM counter WHERE role = other_role AND games >= {min_games} AND delta < 0
        ) WHERE rk <= {worst} GROUP BY 1, 2
    """).fetchall()
    return {(c, r): float(v) for c, r, v in rows if v is not None and not math.isnan(v)}
