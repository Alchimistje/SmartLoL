"""Build the per-patch stats bundle (SQLite) that the desktop client loads."""

from __future__ import annotations

import json
import logging
import sqlite3
import time
from pathlib import Path

from ..config import Settings
from ..riot.routing import patch_key
from ..staticdata.ddragon import ITEM_GROUPS
from ..store.state import State
from . import comp, dataset, draft_model, form, ingame, items, lanes, loadouts, path, timing

log = logging.getLogger(__name__)

SCHEMA_VERSION = 11
MIN_GAMES = 200
# A new patch takes over from the one before it with this many games (under a day of crawling). With
# fewer, item and matchup numbers are missing or noise, and the old patch still says more.
MIN_NEW_PATCH_GAMES = 30_000
MIN_TIMELINE_GAMES = 300

SCHEMA = """
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE model (key TEXT PRIMARY KEY, value REAL NOT NULL);
CREATE TABLE champions (champion_id INTEGER PRIMARY KEY, key TEXT, name TEXT, tags TEXT);
CREATE TABLE champ_role (
    champion_id INTEGER, role TEXT, games INTEGER, wins INTEGER, pick_rate REAL, ban_rate REAL,
    win_rate REAL, strength REAL, blind_risk REAL, cs_min_p50 REAL, cs_min_p75 REAL,
    PRIMARY KEY (champion_id, role));
CREATE TABLE synergy (
    champion_id INTEGER, role TEXT, ally_id INTEGER, ally_role TEXT, games INTEGER, wins INTEGER, delta REAL,
    PRIMARY KEY (champion_id, role, ally_id, ally_role));
CREATE TABLE counter (
    champion_id INTEGER, role TEXT, enemy_id INTEGER, enemy_role TEXT, games INTEGER, wins INTEGER, delta REAL,
    PRIMARY KEY (champion_id, role, enemy_id, enemy_role));
CREATE TABLE loadout (
    champion_id INTEGER, role TEXT, kind TEXT, option TEXT, games INTEGER, wins INTEGER,
    pick_rate REAL, win_rate REAL, wpa REAL, wpa_se REAL, PRIMARY KEY (champion_id, role, kind, option));
CREATE TABLE loadout_vs (
    champion_id INTEGER, role TEXT, enemy_id INTEGER, kind TEXT, option TEXT, games INTEGER, share REAL,
    usual_share REAL, PRIMARY KEY (champion_id, role, enemy_id, kind, option));
CREATE TABLE ingame_model (key TEXT PRIMARY KEY, value TEXT NOT NULL);
-- What follows a chosen first item (0 = any) and what to buy on the first back; see stats/path.py,
-- and stats/timing.py for the kinds 'early2'/'early3' (option part>item) and 'boots_at'.
CREATE TABLE build_path (
    champion_id INTEGER, role TEXT, first_item INTEGER, kind TEXT, option TEXT, games INTEGER, share REAL,
    wpa REAL, wpa_se REAL, PRIMARY KEY (champion_id, role, first_item, kind, option)) WITHOUT ROWID;
CREATE TABLE item_wpa (
    champion_id INTEGER, role TEXT, item_id INTEGER, slot INTEGER, games INTEGER, wins INTEGER,
    wpa REAL, wpa_se REAL, avg_minute REAL, avg_p REAL, PRIMARY KEY (champion_id, role, item_id, slot));
CREATE TABLE item_wpa_state (
    champion_id INTEGER, role TEXT, item_id INTEGER, slot INTEGER, state TEXT, games INTEGER, wins INTEGER,
    wpa REAL, wpa_se REAL, PRIMARY KEY (champion_id, role, item_id, slot, state));
CREATE TABLE champ_profile (
    champion_id INTEGER, role TEXT, games INTEGER, dmg_class TEXT, magic_share REAL, physical_share REAL,
    true_share REAL, frontline INTEGER, taken_share REAL, dmg_share REAL, ranged INTEGER, cc_per_min REAL,
    scaling_pp REAL, PRIMARY KEY (champion_id, role));
CREATE TABLE comp_model (feature TEXT PRIMARY KEY, coef REAL, se REAL, rate REAL);
CREATE TABLE item_wpa_ctx (
    champion_id INTEGER, role TEXT, item_id INTEGER, slot INTEGER, ctx TEXT, games INTEGER, wins INTEGER,
    wpa REAL, wpa_se REAL, PRIMARY KEY (champion_id, role, item_id, slot, ctx));
CREATE TABLE champ_econ (
    champion_id INTEGER, role TEXT, games INTEGER, behind INTEGER, ahead INTEGER, wr_behind REAL, wr_ahead REAL,
    econ_pp REAL, snowball_pp REAL, PRIMARY KEY (champion_id, role));
CREATE TABLE lane_champ (
    champion_id INTEGER, role TEXT, games INTEGER, gd10 REAL, gd15 REAL, xpd15 REAL, csd15 REAL, ahead15 REAL,
    PRIMARY KEY (champion_id, role));
CREATE TABLE lane_matchup (
    champion_id INTEGER, role TEXT, enemy_id INTEGER, games INTEGER, gd15 REAL, xpd15 REAL, csd15 REAL,
    ahead15 REAL, PRIMARY KEY (champion_id, role, enemy_id));
CREATE TABLE lane_curve (
    champion_id INTEGER, role TEXT, enemy_id INTEGER, minute INTEGER, games INTEGER, gd REAL,
    PRIMARY KEY (champion_id, role, enemy_id, minute));
CREATE TABLE lane_fight (
    champion_id INTEGER, role TEXT, enemy_id INTEGER, games INTEGER, kill_first REAL, death_first REAL,
    solo_kills REAL, solo_deaths REAL, first_blood REAL, first_blood_died REAL,
    PRIMARY KEY (champion_id, role, enemy_id));
CREATE TABLE lane_phase (
    champion_id INTEGER, role TEXT, enemy_id INTEGER, phase INTEGER, games INTEGER, kills REAL, deaths REAL,
    PRIMARY KEY (champion_id, role, enemy_id, phase)) WITHOUT ROWID;
CREATE TABLE champ_bench (
    champion_id INTEGER, role TEXT, metric TEXT, games INTEGER, avg REAL, sd REAL,
    PRIMARY KEY (champion_id, role, metric));
CREATE TABLE champ_curve (
    champion_id INTEGER, role TEXT, bucket INTEGER, games INTEGER, wins INTEGER, dev REAL,
    PRIMARY KEY (champion_id, role, bucket));
"""


class NotEnoughGamesError(RuntimeError):
    """A new patch that is still being crawled."""


def pick_patch(state: State, patch: str | None) -> tuple[str, str]:
    rows = {p: v for p, v, _ in state.patches()}
    if not rows:
        raise RuntimeError("no patch known: run `smartlol-plant static` first")
    patch = patch or max(rows, key=patch_key)
    return patch, rows.get(patch) or rows[max(rows, key=patch_key)]


def latest_info(out_dir: Path) -> dict | None:
    """``latest.json``: the bundle clients load (patch, file, built_ts, games)."""
    try:
        info = json.loads((out_dir / "latest.json").read_text(encoding="utf-8"))
        return info if patch_key(info["patch"]) else None
    except (OSError, ValueError, KeyError):
        return None


def schema_of(bundle: Path) -> int:
    """Schema version of a bundle file; 0 when it can't be read."""
    if not bundle.exists():
        return 0
    db = sqlite3.connect(bundle)
    try:
        return int(db.execute("SELECT value FROM meta WHERE key='schema_version'").fetchone()[0])
    except (sqlite3.Error, TypeError, ValueError):
        return 0
    finally:
        db.close()


def _publish(out_dir: Path, info: dict) -> None:
    """Point clients at a bundle; never back to an older patch."""
    now = latest_info(out_dir)
    if now and patch_key(info["patch"]) < patch_key(now["patch"]):
        log.info("bundle %s: not published, clients are on %s", info["patch"], now["patch"])
        return
    tmp = out_dir / ".latest.json.tmp"
    tmp.write_text(json.dumps(info), encoding="utf-8")
    tmp.replace(out_dir / "latest.json")


def build(settings: Settings, patch: str | None = None, *, cfg: draft_model.ModelConfig | None = None,
          weights: dataset.Weights | None = None, holdout_eval: bool = True, memory_limit: str = "3GB",
          min_new_patch_games: int = MIN_NEW_PATCH_GAMES) -> Path:
    t0 = time.time()
    cfg = cfg or draft_model.ModelConfig()
    weights = weights or dataset.Weights()
    state = State(settings.db_path)
    patch, version = pick_patch(state, patch)
    static_dir = settings.data_dir / "static" / version
    with dataset.workspace(memory_limit, settings.state_dir / "duckdb_tmp") as con:
        return _build(con, settings, patch, version, static_dir, cfg, weights, holdout_eval, min_new_patch_games, t0)


def _build(con, settings: Settings, patch: str, version: str, static_dir: Path, cfg: draft_model.ModelConfig,
           weights: dataset.Weights, holdout_eval: bool, min_new_patch_games: int, t0: float) -> Path:
    counts = dataset.load(con, settings.data_dir, patch, weights)
    if counts["games"] < MIN_GAMES:
        raise RuntimeError(f"patch {patch}: only {counts['games']} usable games (need {MIN_GAMES})")
    current = latest_info(settings.data_dir / "bundles")
    if current and patch_key(current["patch"]) < patch_key(patch) and counts["games"] < min_new_patch_games:
        raise NotEnoughGamesError(f"patch {patch}: {counts['games']} of {min_new_patch_games} games; "
                                  f"clients stay on {current['patch']}")
    log.info("bundle %s: %d games (%.0f weighted)", patch, counts["games"], counts["weighted_games"])

    model = draft_model.fit(con, cfg, holdout_eval=holdout_eval)
    risk = draft_model.blind_risk(con)
    log.info("bundle %s: model fitted, metrics %s", patch, {k: round(v, 4) for k, v in model.metrics.items()})

    n_games = counts["games"]
    champ_rows = con.execute(f"""
        WITH b AS (
            SELECT champion_id, count(DISTINCT match_id) AS banned
            FROM bans_raw SEMI JOIN games USING (match_id) GROUP BY 1
        )
        SELECT p.champion_id, p.role, count(*) AS games, sum(p.y) AS wins,
               count(*) / {n_games} AS pick_rate, coalesce(any_value(b.banned), 0) / {n_games} AS ban_rate,
               sum(p.y) / count(*) AS win_rate,
               -- CS/min benchmark over games of normal length (no early surrenders)
               quantile_cont(p.cs / (p.duration_s / 60.0), 0.5) FILTER (WHERE p.duration_s >= 1200) AS cs50,
               quantile_cont(p.cs / (p.duration_s / 60.0), 0.75) FILTER (WHERE p.duration_s >= 1200) AS cs75
        FROM parts p LEFT JOIN b USING (champion_id)
        GROUP BY 1, 2
    """).fetchall()
    champ_role = [(*r[:7], model.strength.get((r[0], r[1]), 0.0), risk.get((r[0], r[1]), 0.0), r[7], r[8])
                  for r in champ_rows]
    synergy = con.execute("SELECT champion_id, role, other_id, other_role, games, wins, delta FROM synergy").fetchall()
    counter = con.execute("SELECT champion_id, role, other_id, other_role, games, wins, delta FROM counter").fetchall()

    loadouts.build_options(con, items.load(static_dir))
    loadout = loadouts.wpa_table(con)
    vs_rows = loadouts.vs_opponent(con)
    con.execute("DROP TABLE opts")  # over 100M rows, done with

    champions = json.loads((static_dir / "champion.json").read_text(encoding="utf-8"))["data"]
    champ_meta = [(int(c["key"]), c["id"], c["name"], ",".join(c.get("tags", []))) for c in champions.values()]
    comp.register_classes(con, {int(c["key"]): c.get("tags", []) for c in champions.values()})
    profiles = comp.champ_profiles(
        con, {int(c["key"]): float(c.get("stats", {}).get("attackrange", 0)) for c in champions.values()},
        {int(c["key"]): c.get("tags", []) for c in champions.values()})
    comp_rows = comp.comp_model(con, profiles, model.strength)
    log.info("bundle %s: %d champion profiles, comp model %s", patch, len(profiles),
             {f: round(b, 3) for f, b, _, _ in comp_rows})

    curve_rows = lanes.champ_curve(con)
    econ_rows, lane_rows, matchup_rows, lcurve_rows, fight_rows, phase_rows = _lanes(con, settings, patch)
    n_form = form.build(con, items.load(static_dir)["legendary"], have_lanes=bool(lane_rows))
    bench_rows = form.benchmarks(con)
    # The lane temp tables (millions of rows) are done with: free their memory before the in-game
    # model, which otherwise pushed the process past the container's 4 GB and got it OOM-killed.
    for t in ("lf", "ld", "lcurve", "lfight", "form"):
        con.execute(f"DROP TABLE IF EXISTS {t}")
    log.info("bundle %s: form over %d player-games, %d benchmark rows", patch, n_form, len(bench_rows))
    log.info("bundle %s: %d econ, %d lane, %d lane-matchup, %d lane-curve, %d lane-fight, %d lane-phase, "
             "%d curve rows", patch,
             len(econ_rows), len(lane_rows), len(matchup_rows), len(lcurve_rows), len(fight_rows), len(phase_rows),
             len(curve_rows))
    ingame_rows, item_rows, ctx_rows, state_rows, path_rows, part_rows = _ingame(
        con, settings, patch, holdout_eval, items.prices(static_dir), items.recipes(static_dir))

    meta = {
        "schema_version": SCHEMA_VERSION, "patch": patch, "ddragon_version": version,
        "built_ts": int(time.time()), "games": n_games, "weighted_games": round(counts["weighted_games"], 1),
        "metrics": model.metrics, "weights": weights.__dict__, "model_config": cfg.__dict__,
        "pair_spread": model.pair_spread, "item_state": {"behind": ingame.BEHIND_P, "ahead": ingame.AHEAD_P},
        "build_seconds": None, "enemy_ctx": comp.meta(),
        "lanes": {"lead_gold": lanes.LEAD_GOLD, "econ_k": lanes.ECON_K,
                  "curve_buckets": lanes.CURVE_BUCKETS, "curve_k": lanes.CURVE_K,
                  "gold_minutes": list(lanes.GOLD_MINUTES), "lane_end_min": lanes.LANE_END_MIN,
                  "phases": lanes.PHASES},
        "form": {"metrics": form.METRICS, "lower_is_better": sorted(form.LOWER_IS_BETTER), "bench_k": form.BENCH_K},
    }
    groups = static_dir / ITEM_GROUPS
    if groups.exists():  # without it clients use the groups they were built with
        meta["item_groups"] = json.loads(groups.read_text(encoding="utf-8"))
    model_rows = {"side": model.side, "pair_scale": model.metrics.get("pair_scale", 1.0),
                  "strength_sd": cfg.strength_sd, "pair_sd": cfg.pair_sd}

    out_dir = settings.data_dir / "bundles"
    out_dir.mkdir(parents=True, exist_ok=True)
    final = out_dir / f"{patch}.sqlite"
    tmp = out_dir / f".{patch}.sqlite.tmp"
    tmp.unlink(missing_ok=True)
    db = sqlite3.connect(tmp)
    try:
        db.executescript(SCHEMA)
        meta["build_seconds"] = round(time.time() - t0, 1)
        db.executemany("INSERT INTO meta VALUES (?, ?)",
                       [(k, v if isinstance(v, str) else json.dumps(v)) for k, v in meta.items()])
        db.executemany("INSERT INTO model VALUES (?, ?)", list(model_rows.items()))
        db.executemany("INSERT INTO champions VALUES (?, ?, ?, ?)", champ_meta)
        db.executemany("INSERT INTO champ_role VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", champ_role)
        db.executemany("INSERT INTO synergy VALUES (?, ?, ?, ?, ?, ?, ?)", synergy)
        db.executemany("INSERT INTO counter VALUES (?, ?, ?, ?, ?, ?, ?)", counter)
        db.executemany("INSERT INTO loadout VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", loadout)
        db.executemany("INSERT INTO loadout_vs VALUES (?, ?, ?, ?, ?, ?, ?, ?)", vs_rows + part_rows)
        db.executemany("INSERT INTO ingame_model VALUES (?, ?)", ingame_rows)
        db.executemany("INSERT INTO item_wpa VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", item_rows)
        db.executemany("INSERT INTO build_path VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", path_rows)
        db.executemany("INSERT INTO item_wpa_state VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", state_rows)
        db.executemany("INSERT INTO champ_profile VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", profiles)
        db.executemany("INSERT INTO comp_model VALUES (?, ?, ?, ?)", comp_rows)
        db.executemany("INSERT INTO item_wpa_ctx VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", ctx_rows)
        db.executemany("INSERT INTO champ_econ VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", econ_rows)
        db.executemany("INSERT INTO lane_champ VALUES (?, ?, ?, ?, ?, ?, ?, ?)", lane_rows)
        db.executemany("INSERT INTO lane_matchup VALUES (?, ?, ?, ?, ?, ?, ?, ?)", matchup_rows)
        db.executemany("INSERT INTO lane_curve VALUES (?, ?, ?, ?, ?, ?)", lcurve_rows)
        db.executemany("INSERT INTO lane_fight VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", fight_rows)
        db.executemany("INSERT INTO lane_phase VALUES (?, ?, ?, ?, ?, ?, ?)", phase_rows)
        db.executemany("INSERT INTO champ_curve VALUES (?, ?, ?, ?, ?, ?)", curve_rows)
        db.executemany("INSERT INTO champ_bench VALUES (?, ?, ?, ?, ?, ?)", bench_rows)
        db.commit()
    finally:
        db.close()
    tmp.replace(final)
    _publish(out_dir, {"patch": patch, "file": final.name, "built_ts": meta["built_ts"], "games": n_games})
    log.info("bundle %s written: %s (%.0fs, %d champ-roles, %d synergy, %d counter, %d loadout, %d item-wpa, %d ctx)",
             patch, final, time.time() - t0, len(champ_role), len(synergy), len(counter), len(loadout),
             len(item_rows), len(ctx_rows))
    return final


def _lanes(con, settings: Settings, patch: str) -> tuple[list[tuple], ...]:
    """Econ/snowball, lane forecasts, gold curves and lane fights from timelines (empty without frames)."""
    frames = settings.data_dir / "parquet" / "frames" / f"patch={patch}"
    if not frames.exists():
        return [], [], [], [], [], []
    n = lanes.build_lane_diffs(con, dataset._parquet(settings.data_dir, "frames", patch))
    if n == 0:
        return [], [], [], [], [], []
    return (lanes.champ_econ(con), lanes.lane_champ(con), lanes.lane_matchup(con), lanes.lane_curve(con),
            lanes.lane_fight(con), lanes.lane_phase(con))


def _ingame(con, settings: Settings, patch: str,
            holdout_eval: bool, prices: dict[int, int],
            recipes: dict[int, set[int]]) -> tuple[list[tuple], ...]:
    """In-game model + item WPA, when enough games have a timeline. Empty tables otherwise."""
    frames = settings.data_dir / "parquet" / "frames" / f"patch={patch}"
    if not frames.exists():
        return [], [], [], [], [], []
    n_rows = ingame.build_frames(con, dataset._parquet(settings.data_dir, "frames", patch))
    n_games = con.execute("SELECT count(DISTINCT match_id) FROM ig").fetchall()[0][0]
    if n_games < MIN_TIMELINE_GAMES:
        log.info("bundle %s: only %d timeline games, skipping in-game model", patch, n_games)
        return [], [], [], [], [], []
    for t in ("fr", "obj"):  # large, and only needed to build the frames
        con.execute(f"DROP TABLE IF EXISTS {t}")
    dump, metrics = ingame.fit(con, holdout_eval=holdout_eval)
    con.execute("DROP TABLE ig")
    metrics.update({"games": int(n_games), "frames": int(n_rows)})
    log.info("bundle %s: in-game model on %d games, metrics %s", patch, n_games,
             {k: round(v, 4) if isinstance(v, float) else v for k, v in metrics.items()})
    rows = [("model", ingame.model_json(dump)), ("metrics", json.dumps(metrics)),
            ("features", json.dumps(ingame.FEATURES))]
    item_rows = ingame.item_wpa(con)
    comp.build_enemy_ctx(con)
    ctx_rows, state_rows = ingame.item_wpa_ctx(con), ingame.item_wpa_state(con)
    paths = path.path_rows(con, prices)
    more, part_rows = timing.rows(con, recipes, prices)
    log.info("bundle %s: %d build-path rows, %d on timing, %d parts against an opponent", patch, len(paths),
             len(more), len(part_rows))
    return rows, item_rows, ctx_rows, state_rows, paths + more, part_rows
