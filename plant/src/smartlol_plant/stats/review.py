"""Post-game review export (M4): win-probability timelines of own/duo games.

Writes ``profiles/review.sqlite`` for the desktop client. For each own/duo game with a timeline in
the last ``REVIEW_DAYS`` days:

* ``wp``: the team's in-game win probability per minute (latest bundle's in-game model),
* ``swings``: the biggest minute-to-minute changes and what happened in that minute,
* ``items``: each completed legendary/boots, its WPA, and the best-WPA option for that slot.

Only own and duo players' rows are written (privacy rule). Other players appear only as aggregates
(team kills, objectives) inside the per-minute state.
"""

from __future__ import annotations

import json
import logging
import sqlite3
import time
from pathlib import Path

import duckdb
import numpy as np
import pyarrow as pa

from ..store.state import State
from . import dataset, form, ingame, items, lanes
from .purchases import find_undone

log = logging.getLogger(__name__)

SCHEMA_VERSION = 2
REVIEW_DAYS = 45
SWINGS_PER_GAME = 4
TURN_DROP = 0.06  # one-minute change in win probability that counts as the game turning (client: review.rs)
MIN_BEST_GAMES = 50  # an alternative item needs this many games to be shown as "best"

SCHEMA = """
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE games (
    match_id TEXT, owner TEXT, start_ts INTEGER, queue INTEGER, duration_s INTEGER, champion_id INTEGER,
    role TEXT, team INTEGER, win INTEGER, kills INTEGER, deaths INTEGER, assists INTEGER, cs INTEGER,
    p_pre REAL, PRIMARY KEY (match_id, owner));
CREATE TABLE wp (match_id TEXT, minute INTEGER, p_blue REAL, PRIMARY KEY (match_id, minute));
CREATE TABLE swings (
    match_id TEXT, minute INTEGER, delta_blue REAL, kills_blue INTEGER, kills_red INTEGER, objectives TEXT,
    PRIMARY KEY (match_id, minute));
CREATE TABLE items (
    match_id TEXT, owner TEXT, slot INTEGER, item_id INTEGER, minute REAL, wpa REAL, games INTEGER,
    best_item_id INTEGER, best_wpa REAL, best_games INTEGER, PRIMARY KEY (match_id, owner, slot));
CREATE TABLE form (match_id TEXT, owner TEXT, metric TEXT, value REAL, PRIMARY KEY (match_id, owner, metric));
"""


def _union(roots: list[Path], table: str) -> str | None:
    return _files([root / "parquet" / table for root in roots])


def _files(folders: list[Path]) -> str | None:
    parts = [f"SELECT * FROM read_parquet('{d.as_posix()}/**/*.parquet', hive_partitioning=false, union_by_name=true)"
             for d in folders if d.exists() and any(d.rglob("*.parquet"))]
    return f"({' UNION ALL BY NAME '.join(parts)})" if parts else None


def _own_rows(con: duckdb.DuckDBPyConnection, data_dir: Path, table: str, name: str) -> bool:
    """Temp table ``name``: the rows of ``table`` for our ``games``. Those are nearly all in the own store;
    of the general store (every crawled game, gigabytes) only the folders of the rest are read."""
    rest = con.execute("SELECT DISTINCT patch, region FROM games WHERE NOT in_own").fetchall()
    folders = [data_dir / "own" / "parquet" / table]
    folders += [data_dir / "parquet" / table / f"patch={p}" / f"region={r}" for p, r in rest]
    src = _files(folders)
    if src is None:
        return False
    # DISTINCT: a game can be in both stores, or stored twice after a crash.
    con.execute(f"CREATE OR REPLACE TEMP TABLE {name} AS SELECT DISTINCT * FROM {src} SEMI JOIN games USING (match_id)")
    return True


def _predict(model: dict, x: np.ndarray) -> np.ndarray:
    return np.array([ingame.predict_json(model, list(row)) for row in x])


def build(state: State, data_dir: Path, *, now: float | None = None, memory_limit: str = "512MB",
          temp_dir: Path | None = None) -> Path | None:
    latest = data_dir / "bundles" / "latest.json"
    if not latest.exists():
        log.info("review: no bundle yet")
        return None
    bundle_path = data_dir / "bundles" / json.loads(latest.read_text())["file"]
    b = sqlite3.connect(bundle_path)
    model_row = b.execute("SELECT value FROM ingame_model WHERE key='model'").fetchone() if _has(b, "ingame_model") \
        else None
    if not model_row:
        b.close()
        log.info("review: bundle has no in-game model yet")
        return None
    model = json.loads(model_row[0])
    version = b.execute("SELECT value FROM meta WHERE key='ddragon_version'").fetchone()[0]
    side, pair_scale = (dict(b.execute("SELECT key, value FROM model").fetchall()).get(k, 0.0)
                        for k in ("side", "pair_scale"))

    hashes = state.own_hashes()
    own_root, roots = data_dir / "own", [data_dir / "own", data_dir]
    m_src, p_src = (_union(roots, t) for t in ("matches", "participants"))
    if not (hashes and m_src and p_src):
        b.close()
        return None

    # A writable spill folder: without one DuckDB tries ./.tmp in the read-only app folder and the
    # whole review export fails once the form query no longer fits in memory.
    con = dataset.connect(memory_limit, temp_dir or data_dir / ".duckdb_tmp")
    con.execute("SET preserve_insertion_order=false")
    con.execute("CREATE TABLE who (puuid_hash VARCHAR, owner VARCHAR)")
    con.executemany("INSERT INTO who VALUES (?, ?)", list(hashes.items()))
    since_ms = int(((time.time() if now is None else now) - REVIEW_DAYS * 86400) * 1000)
    own_m = _union([own_root], "matches")
    in_own = f"m.match_id IN (SELECT match_id FROM {own_m} WHERE has_timeline)" if own_m else "false"
    con.execute(f"""
        CREATE TABLE games AS
        SELECT DISTINCT ON (m.match_id) m.match_id, m.start_ts, m.queue, m.duration_s,
               (m.winner_team = 100)::INT AS blue_win, false AS holdout, 1.0 AS w, m.patch, m.region,
               {in_own} AS in_own
        FROM {m_src} m
        WHERE m.has_timeline AND NOT m.remake AND m.winner_team IN (100, 200) AND m.start_ts >= {since_ms}
          AND m.match_id IN (SELECT match_id FROM {p_src} p SEMI JOIN who USING (puuid_hash))
    """)
    if not (_own_rows(con, data_dir, "participants", "parts_own") and _own_rows(con, data_dir, "events", "events_raw")
            and _own_rows(con, data_dir, "frames", "frames_own")):
        b.close()
        con.close()
        return None
    con.execute("""
        CREATE TABLE parts AS
        SELECT DISTINCT ON (p.match_id, p.participant_id) p.*, p.win::INT AS y, g.duration_s, g.w
        FROM parts_own p JOIN games g ON g.match_id = p.match_id
    """)
    # One row per game and owner, also when two of their accounts were in it.
    con.execute("""
        CREATE TABLE mine AS
        SELECT DISTINCT ON (p.match_id, w.owner) p.match_id, w.owner, p.participant_id
        FROM parts p JOIN who w USING (puuid_hash) ORDER BY p.match_id, w.owner, p.participant_id
    """)
    n_games = con.execute("SELECT count(*) FROM games").fetchall()[0][0]

    # Draft log-odds for blue from the bundle tables (same formula as the client).
    for table in ("champ_role", "synergy", "counter"):
        rows = b.execute(f"SELECT * FROM {table}").fetchall()
        cols = [d[0] for d in b.execute(f"SELECT * FROM {table} LIMIT 0").description]
        con.execute(f"CREATE TABLE b_{table} ({', '.join(c + ' ' + _type(c) for c in cols)})")
        if rows:  # as one Arrow table: row by row these hundreds of thousands took minutes
            con.register("_rows", pa.table(dict(zip(cols, map(list, zip(*rows, strict=True)), strict=True))))
            con.execute(f"INSERT INTO b_{table} SELECT * FROM _rows")
            con.unregister("_rows")
    con.execute(f"""
        CREATE TABLE team_full AS
        WITH s AS (
            SELECT p.match_id, p.team, sum(coalesce(c.strength, 0)) AS v
            FROM parts p LEFT JOIN b_champ_role c USING (champion_id, role) GROUP BY 1, 2),
        syn AS (
            SELECT a.match_id, a.team, sum(coalesce(y.delta, 0)) / 2 AS v
            FROM parts a JOIN parts o ON a.match_id = o.match_id AND a.team = o.team
                                     AND a.participant_id <> o.participant_id
            LEFT JOIN b_synergy y ON y.champion_id = a.champion_id AND y.role = a.role
                                 AND y.ally_id = o.champion_id AND y.ally_role = o.role
            GROUP BY 1, 2),
        cnt AS (
            SELECT a.match_id, sum(coalesce(k.delta, 0)) AS v
            FROM parts a JOIN parts o ON a.match_id = o.match_id AND a.team = 100 AND o.team = 200
            LEFT JOIN b_counter k ON k.champion_id = a.champion_id AND k.role = a.role
                                 AND k.enemy_id = o.champion_id AND k.enemy_role = o.role
            GROUP BY 1)
        SELECT g.match_id, 100 AS team,
               ({side}) + sb.v - sr.v + ({pair_scale}) * (yb.v - yr.v + coalesce(c.v, 0)) AS z
        FROM games g
        JOIN s sb ON sb.match_id = g.match_id AND sb.team = 100
        JOIN s sr ON sr.match_id = g.match_id AND sr.team = 200
        JOIN syn yb ON yb.match_id = g.match_id AND yb.team = 100
        JOIN syn yr ON yr.match_id = g.match_id AND yr.team = 200
        LEFT JOIN cnt c ON c.match_id = g.match_id
    """)

    ingame.build_frames(con, "frames_own")
    cols = ", ".join(ingame.FEATURES)
    arr = con.execute(f"SELECT match_id, minute, {cols} FROM ig ORDER BY match_id, minute").fetchnumpy()
    x = np.column_stack([np.asarray(arr[c], dtype=np.float64) for c in ingame.FEATURES]) if len(arr["match_id"]) \
        else np.zeros((0, len(ingame.FEATURES)))
    p = _predict(model, x)
    wp_rows = [(str(m), int(mi), float(v)) for m, mi, v in zip(arr["match_id"], arr["minute"], p, strict=True)]

    own_games = con.execute("""
        SELECT p.match_id, w.owner, g.start_ts, g.queue, g.duration_s, p.champion_id, p.role, p.team, p.y,
               p.kills, p.deaths, p.assists, p.cs,
               CASE WHEN p.team = 100 THEN 1 / (1 + exp(-t.z)) ELSE 1 - 1 / (1 + exp(-t.z)) END
        FROM parts p JOIN mine w USING (match_id, participant_id) JOIN games g USING (match_id)
        JOIN team_full t USING (match_id)
    """).fetchall()

    swings = _swings(con, wp_rows)
    classes = items.load(data_dir / "static" / version)
    find_undone(con, classes["legendary"] | classes["boots"])
    item_rows = _items(con, b, classes)
    have_lanes = lanes.build_lane_diffs(con, "frames_own") > 0
    form.build(con, classes["legendary"], have_lanes=have_lanes)
    form_rows = form.own_rows(con)
    b.close()
    con.close()

    path = _write(data_dir / "profiles", own_games, wp_rows, swings, item_rows, form_rows,
                  {"schema_version": SCHEMA_VERSION, "built_ts": int(time.time()), "bundle": bundle_path.name,
                   "review_days": REVIEW_DAYS})
    log.info("review written: %d games, %d own rows, %d minutes", n_games, len(own_games), len(wp_rows))
    return path


def _has(db: sqlite3.Connection, table: str) -> bool:
    return db.execute("SELECT 1 FROM sqlite_master WHERE name=?", (table,)).fetchone() is not None


def _type(col: str) -> str:
    return "VARCHAR" if col.endswith("role") else "DOUBLE"


def _swings(con: duckdb.DuckDBPyConnection, wp_rows: list[tuple]) -> list[tuple]:
    by_match: dict[str, list[tuple[int, float]]] = {}
    for m, mi, v in wp_rows:
        by_match.setdefault(m, []).append((mi, v))
    picked = []
    for m, seq in by_match.items():
        deltas = [(mi, v - pv) for (pmi, pv), (mi, v) in zip(seq, seq[1:], strict=False) if mi == pmi + 1]
        keep = dict(sorted(deltas, key=lambda t: -abs(t[1]))[:SWINGS_PER_GAME])
        # Also the first clear drop of each side: where the game started to go wrong for them.
        for sign in (1, -1):
            keep.update(next(([(mi, d)] for mi, d in deltas if sign * d >= TURN_DROP), []))
        picked += [(m, mi, d) for mi, d in sorted(keep.items())]
    if not picked:
        return []
    con.execute("CREATE OR REPLACE TEMP TABLE pick (match_id VARCHAR, minute INT, delta DOUBLE)")
    con.executemany("INSERT INTO pick VALUES (?, ?, ?)", picked)
    # what happened in (minute-1, minute]: team kills and objectives (aggregates only)
    return con.execute("""
        SELECT k.match_id, k.minute, k.delta,
               count(*) FILTER (WHERE o.kind = 'kills' AND o.s > 0),
               count(*) FILTER (WHERE o.kind = 'kills' AND o.s < 0),
               coalesce(string_agg(CASE WHEN o.kind <> 'kills'
                                        THEN o.kind || CASE WHEN o.s > 0 THEN ':blue' ELSE ':red' END END, ','
                                   ORDER BY o.ts), '')
        FROM pick k LEFT JOIN obj o ON o.match_id = k.match_id
             AND o.ts > (k.minute - 1) * 60000 AND o.ts <= k.minute * 60000
        GROUP BY 1, 2, 3 ORDER BY 1, 2
    """).fetchall()


def _items(con, bundle: sqlite3.Connection, classes: dict[str, set[int]]) -> list[tuple]:
    legendary, boots = classes["legendary"], classes["boots"]
    if not (legendary or boots):
        return []
    wanted = ",".join(str(i) for i in legendary | boots)
    buys = con.execute(f"""
        SELECT e.match_id, w.owner, p.champion_id, p.role, p.team, p.y, e.item_id, min(e.ts) AS ts
        FROM events_raw e
        JOIN parts p ON p.match_id = e.match_id AND p.participant_id = e.participant_id
        JOIN mine w ON w.match_id = e.match_id AND w.participant_id = e.participant_id
        ANTI JOIN undone n ON n.match_id = e.match_id AND n.participant_id = e.participant_id
                          AND n.item_id = e.item_id AND n.ts = e.ts
        WHERE e.type = 'ITEM_PURCHASED' AND e.item_id IN ({wanted})
        GROUP BY ALL ORDER BY 1, 2, ts
    """).fetchall()
    wpa = {}
    for c, r, i, s, g, v in bundle.execute("SELECT champion_id, role, item_id, slot, games, wpa FROM item_wpa"):
        wpa[(c, r, s, i)] = (v, g)
    best: dict[tuple, tuple] = {}
    for (c, r, s, i), (v, g) in wpa.items():
        if g >= MIN_BEST_GAMES and ((c, r, s) not in best or v > best[(c, r, s)][1]):
            best[(c, r, s)] = (i, v, g)
    out, slots, booted = [], {}, set()
    for m, owner, champ, role, _team, _y, item, ts in buys:
        key = (m, owner)
        if item in boots:
            slot = 0
            if (m, owner) in booted:
                continue
            booted.add((m, owner))
        else:
            slots[key] = slot = slots.get(key, 0) + 1
            if slot > 6:
                continue
        mine = wpa.get((champ, role, slot, item))
        alt = best.get((champ, role, slot))
        out.append((m, owner, slot, item, round(ts / 60000, 2), mine[0] if mine else None,
                    mine[1] if mine else 0, alt[0] if alt else None, alt[1] if alt else None,
                    alt[2] if alt else 0))
    return out


def _write(out_dir: Path, own_games, wp_rows, swings, item_rows, form_rows, meta: dict) -> Path:
    out_dir.mkdir(parents=True, exist_ok=True)
    final, tmp = out_dir / "review.sqlite", out_dir / ".review.sqlite.tmp"
    tmp.unlink(missing_ok=True)
    db = sqlite3.connect(tmp)
    try:
        db.executescript(SCHEMA)
        db.executemany("INSERT INTO meta VALUES (?, ?)",
                       [(k, v if isinstance(v, str) else json.dumps(v)) for k, v in meta.items()])
        db.executemany("INSERT INTO games VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", own_games)
        db.executemany("INSERT INTO wp VALUES (?, ?, ?)", wp_rows)
        db.executemany("INSERT INTO swings VALUES (?, ?, ?, ?, ?, ?)", swings)
        db.executemany("INSERT OR IGNORE INTO items VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", item_rows)
        db.executemany("INSERT OR IGNORE INTO form VALUES (?, ?, ?, ?)", form_rows)
        db.commit()
    finally:
        db.close()
    tmp.replace(final)
    return final
