"""Own/duo profile export: stacked per-champion experience across all linked accounts.

Writes ``profiles/profile.sqlite`` for the desktop client. Only the owner's and the duo's own games
and mastery go in (privacy rule: nothing about other players). Games are deduplicated by match id,
mastery points are summed over accounts and the highest level is kept.

``comfort`` is a heuristic log-odds adjustment for picking that champion: about ``-COMFORT_MAX`` for
a champion never played, rising to 0 with experience. Experience is the larger of real games in the
store and a mastery-based estimate (mastery also counts normals/ARAM and games older than the store).
"""

from __future__ import annotations

import asyncio
import json
import logging
import math
import sqlite3
import time
from collections import defaultdict
from pathlib import Path

import httpx

from ..riot.client import ForeignIdError, KeyInvalidError, RiotClient
from ..store.state import State
from . import dataset

log = logging.getLogger(__name__)

SCHEMA_VERSION = 4
COMFORT_MAX = 0.15  # log-odds cost of a never-played champion
COMFORT_SCALE = 15.0  # games of experience for the cost to drop to 1/e
POINTS_PER_GAME = 1500.0  # rough mastery points per game, to turn mastery into games
RECENT_DAYS = 60
LANE_END_MS = 14 * 60000  # lane kills/deaths count before this
SR_QUEUES = (400, 420, 430, 440, 490, 700)

SCHEMA = """
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE champ (
    owner TEXT, champion_id INTEGER, role TEXT, games INTEGER, wins INTEGER, recent_games INTEGER,
    recent_wins INTEGER, last_ts INTEGER, mastery_points INTEGER, mastery_level INTEGER, comfort REAL,
    PRIMARY KEY (owner, champion_id, role));
CREATE TABLE pool (
    owner TEXT, role TEXT, rank INTEGER, champion_id INTEGER, kind TEXT, gain_wp REAL, blind_wp REAL, covers TEXT,
    PRIMARY KEY (owner, role, rank));
CREATE TABLE alerts (
    owner TEXT, champion_id INTEGER, role TEXT, kind TEXT, old TEXT, new TEXT, delta_wp REAL, games INTEGER,
    old_patch TEXT, new_patch TEXT);
CREATE TABLE games (
    match_id TEXT, owner TEXT, start_ts INTEGER, queue INTEGER, champion_id INTEGER, role TEXT, team INTEGER,
    win INTEGER, opponent_id INTEGER, gd15 REAL, lane_kills INTEGER, lane_deaths INTEGER,
    PRIMARY KEY (match_id, owner));
"""


def comfort(games: float, mastery_points: float) -> float:
    experience = max(games, mastery_points / POINTS_PER_GAME)
    return -COMFORT_MAX * math.exp(-experience / COMFORT_SCALE)


MASTERY_MAX_AGE_S = 6 * 3600
MASTERY_SPACING_S = 3.0  # the crawler runs near the rate limit in another process: trickle these calls


async def fetch_mastery(client: RiotClient, state: State) -> dict[str, dict[int, tuple[int, int]]]:
    """owner -> champion_id -> (summed points, max level) over that owner's accounts."""
    out: dict[str, dict[int, tuple[int, int]]] = defaultdict(dict)
    rows = state.db.execute("SELECT owner, puuid, platform FROM own_accounts WHERE removed=0").fetchall()
    for i, (owner, puuid, platform) in enumerate(rows):
        if i:
            await asyncio.sleep(MASTERY_SPACING_S)
        try:
            masteries = await client.champion_masteries(platform, puuid)
        except (ForeignIdError, httpx.HTTPStatusError) as e:
            # PUUIDs are encrypted per API key: rows saved under an older key fail to decrypt (the
            # client raises ForeignIdError; a bare 400 from older paths too). They stay in the table
            # (their hash still matches older stored games); skip them here.
            if isinstance(e, httpx.HTTPStatusError) and e.response.status_code != 400:
                raise
            log.warning("mastery: skipping an account the current key cannot decrypt (%s)", owner)
            continue
        for m in masteries:
            cid = m["championId"]
            pts, lvl = out[owner].get(cid, (0, 0))
            out[owner][cid] = (pts + int(m.get("championPoints", 0)), max(lvl, int(m.get("championLevel", 0))))
    return out


def _glob(root: Path, table: str) -> str | None:
    base = root / "parquet" / table
    if not base.exists() or not any(base.rglob("*.parquet")):
        return None
    return f"read_parquet('{base.as_posix()}/**/*.parquet', hive_partitioning=false, union_by_name=true)"


def own_games(data_dir: Path, hashes: dict[str, str], memory_limit: str = "256MB",
              temp_dir: Path | None = None) -> list[tuple]:
    """Rows (owner, champion_id, role, win, start_ts, match_id, team, queue, opponent_id, gd15, lane_kills,
    lane_deaths) for every own/duo game, deduplicated per (match, account).

    ``opponent_id`` is the lane opponent's champion (same role, other team; 0 if none). ``gd15`` is the
    gold difference to them at 15 minutes, ``lane_kills`` / ``lane_deaths`` the kills of / deaths to them
    before ``LANE_END_MS``; these three are None without a timeline. Only champions of other players are
    read (privacy rule). Reads the permanent own store and the main store (own games first reached by
    the general crawl)."""
    if not hashes:
        return []
    # Somewhere to spill to: by default that is a folder in the read-only app directory.
    con = dataset.connect(memory_limit, temp_dir or data_dir / ".duckdb_tmp")
    con.execute("CREATE TABLE who (puuid_hash VARCHAR, owner VARCHAR)")
    con.executemany("INSERT INTO who VALUES (?, ?)", list(hashes.items()))
    roots = (data_dir / "own", data_dir)
    selects, parts_src, frames_src, events_src = [], [], [], []
    for root in roots:
        parts, matches = _glob(root, "participants"), _glob(root, "matches")
        if parts and matches:
            # Our few rows first: joining all participants to all matches held every match of three
            # patches in memory.
            mine = f"mine{len(selects)}"
            con.execute(f"""
                CREATE TABLE {mine} AS
                SELECT w.owner, p.match_id, p.puuid_hash, p.participant_id, p.champion_id, p.role, p.win, p.team
                FROM {parts} p JOIN who w USING (puuid_hash)""")
            selects.append(f"""
                SELECT o.*, m.start_ts, m.queue, m.remake
                FROM {matches} m JOIN {mine} o USING (match_id)""")
            parts_src.append(f"SELECT match_id, participant_id, team, role, champion_id FROM {parts}")
        if frames := _glob(root, "frames"):
            frames_src.append(f"SELECT match_id, participant_id, minute, total_gold FROM {frames} WHERE minute = 15")
        if events := _glob(root, "events"):
            events_src.append(f"""SELECT match_id, killer_id, victim_id, ts FROM {events}
                                  WHERE type = 'CHAMPION_KILL' AND ts < {LANE_END_MS}""")
    if not selects:
        return []
    queues = ",".join(map(str, SR_QUEUES))
    con.execute(f"""
        CREATE TABLE og AS
        SELECT owner, champion_id, coalesce(role, 'UNKNOWN') AS role, win, start_ts, match_id, team, queue,
               participant_id
        FROM ({' UNION ALL '.join(selects)})
        WHERE queue IN ({queues}) AND NOT coalesce(remake, false)
        QUALIFY row_number() OVER (PARTITION BY match_id, puuid_hash ORDER BY start_ts) = 1
    """)
    con.execute(f"""
        CREATE TABLE opp AS
        SELECT DISTINCT ON (o.match_id, o.participant_id) o.match_id, o.participant_id,
               p.participant_id AS opp_pid, p.champion_id AS opp_champ
        FROM og o JOIN ({' UNION ALL '.join(parts_src)}) p
          ON p.match_id = o.match_id AND p.role = o.role AND p.team <> o.team AND o.role <> 'UNKNOWN'
        ORDER BY o.match_id, o.participant_id, p.participant_id
    """)
    con.execute("CREATE TABLE fr (match_id VARCHAR, participant_id TINYINT, total_gold INTEGER)")
    if frames_src:
        con.execute(f"""
            INSERT INTO fr SELECT DISTINCT ON (match_id, participant_id) match_id, participant_id, total_gold
            FROM ({' UNION ALL '.join(frames_src)}) SEMI JOIN og USING (match_id)""")
    con.execute("CREATE TABLE kl (match_id VARCHAR, killer_id TINYINT, victim_id TINYINT)")
    if events_src:
        # the same game can be stored twice (in both stores, or by a crash in between): count a kill once
        con.execute(f"""
            INSERT INTO kl SELECT match_id, killer_id, victim_id FROM (
                SELECT DISTINCT * FROM ({' UNION ALL '.join(events_src)}) SEMI JOIN og USING (match_id))""")
    has_tl = "(o.match_id IN (SELECT match_id FROM fr) OR o.match_id IN (SELECT match_id FROM kl))"
    rows = con.execute(f"""
        SELECT o.owner, o.champion_id, o.role, o.win, o.start_ts, o.match_id, o.team, o.queue,
               coalesce(x.opp_champ, 0),
               (SELECT a.total_gold - b.total_gold FROM fr a JOIN fr b USING (match_id)
                WHERE a.match_id = o.match_id AND a.participant_id = o.participant_id
                  AND b.participant_id = x.opp_pid),
               CASE WHEN x.opp_pid IS NOT NULL AND {has_tl} THEN
                    (SELECT count(*) FROM kl WHERE kl.match_id = o.match_id AND kl.killer_id = o.participant_id
                                              AND kl.victim_id = x.opp_pid) END,
               CASE WHEN x.opp_pid IS NOT NULL AND {has_tl} THEN
                    (SELECT count(*) FROM kl WHERE kl.match_id = o.match_id AND kl.killer_id = x.opp_pid
                                              AND kl.victim_id = o.participant_id) END
        FROM og o LEFT JOIN opp x ON x.match_id = o.match_id AND x.participant_id = o.participant_id
        ORDER BY o.start_ts, o.match_id
    """).fetchall()
    con.close()
    return rows


def aggregate(games: list[tuple], mastery: dict[str, dict[int, tuple[int, int]]],
              now: float | None = None) -> list[tuple]:
    """champ rows per (owner, champion, role) plus an 'ANY' role row per (owner, champion)."""
    recent_cut = ((time.time() if now is None else now) - RECENT_DAYS * 86400) * 1000
    acc: dict[tuple[str, int, str], list[int]] = defaultdict(lambda: [0, 0, 0, 0, 0])
    for owner, champ, role, win, ts, *_ in games:
        for r in (role, "ANY"):
            a = acc[(owner, champ, r)]
            a[0] += 1
            a[1] += bool(win)
            if ts and ts >= recent_cut:
                a[2] += 1
                a[3] += bool(win)
            a[4] = max(a[4], ts or 0)
    for owner, champs in mastery.items():  # mastered champions with no games in the store
        for champ in champs:
            acc.setdefault((owner, champ, "ANY"), [0, 0, 0, 0, 0])
    rows = []
    for (owner, champ, role), (g, w, rg, rw, last) in sorted(acc.items()):
        pts, lvl = mastery.get(owner, {}).get(champ, (0, 0))
        # role rows judge experience by games in that role; mastery only counts towards 'ANY'
        c = comfort(g, pts if role == "ANY" else 0)
        rows.append((owner, champ, role, g, w, rg, rw, last // 1000 if last else None, pts, lvl, round(c, 4)))
    return rows


def game_rows(games: list[tuple]) -> list[tuple]:
    """games rows (match_id, owner, start_ts, queue, champion_id, role, team, win, opponent_id, gd15, lane_kills,
    lane_deaths), one per (match, owner).

    Duo stats in the client pair "me" and "duo" rows of the same match. If an owner had two of their
    accounts in one game, the first account (by row order) is kept."""
    out: dict[tuple[str, str], tuple] = {}
    for owner, champ, role, win, ts, match_id, team, queue, *lane in games:
        out.setdefault((match_id, owner), (match_id, owner, ts, queue, champ, role, team, int(bool(win)), *lane))
    return sorted(out.values(), key=lambda r: (r[2] or 0, r[0], r[1]))


def write(out_dir: Path, rows: list[tuple], accounts: list[tuple[str, str, str, float | None]],
          pool_rows: list[tuple] = (), alert_rows: list[tuple] = (), games: list[tuple] = ()) -> Path:
    out_dir.mkdir(parents=True, exist_ok=True)
    final, tmp = out_dir / "profile.sqlite", out_dir / ".profile.sqlite.tmp"
    tmp.unlink(missing_ok=True)
    db = sqlite3.connect(tmp)
    try:
        db.executescript(SCHEMA)
        meta = {"schema_version": SCHEMA_VERSION, "built_ts": int(time.time()),
                "accounts": [{"owner": o, "riot_id": r, "platform": p} for o, r, p, _ in accounts],
                "comfort": {"max": COMFORT_MAX, "scale_games": COMFORT_SCALE, "points_per_game": POINTS_PER_GAME},
                "recent_days": RECENT_DAYS}
        db.executemany("INSERT INTO meta VALUES (?, ?)",
                       [(k, v if isinstance(v, str) else json.dumps(v)) for k, v in meta.items()])
        db.executemany("INSERT INTO champ VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", rows)
        db.executemany("INSERT INTO pool VALUES (?, ?, ?, ?, ?, ?, ?, ?)", list(pool_rows))
        db.executemany("INSERT INTO alerts VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", list(alert_rows))
        db.executemany("INSERT INTO games VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", list(games))
        db.commit()
    finally:
        db.close()
    tmp.replace(final)
    return final


async def cached_mastery(client: RiotClient, state: State, cache: Path | None) -> dict:
    """Mastery changes slowly: refetch at most every MASTERY_MAX_AGE_S (cache in the state dir)."""
    saved_ts, saved = 0.0, None
    if cache is not None:
        try:
            raw = json.loads(cache.read_text(encoding="utf-8"))
            saved = {o: {int(c): tuple(v) for c, v in champs.items()} for o, champs in raw["data"].items()}
            saved_ts = raw["ts"]
        except (OSError, ValueError, KeyError, AttributeError):
            saved = None  # none yet, or half written: fetch it again
    if saved is not None and time.time() - saved_ts < MASTERY_MAX_AGE_S:
        return saved
    try:
        data = await fetch_mastery(client, state)
    except (KeyInvalidError, httpx.HTTPError) as e:
        # An expired key or a Riot outage must not keep new games out of the profile.
        log.warning("mastery not refreshed (%s): using %s", e, "the last known" if saved else "none")
        return saved or {}
    if cache is not None:
        tmp = cache.with_suffix(".tmp")
        tmp.write_text(json.dumps({"ts": time.time(), "data": data}), encoding="utf-8")
        tmp.replace(cache)
    return data


def _from_bundles(data_dir: Path, rows: list[tuple]) -> tuple[list[tuple], list[tuple]]:
    """Pool suggestions from the newest bundle, and patch alerts vs. the previous patch's bundle."""
    from . import alerts, pool

    bundles = data_dir / "bundles"
    latest = bundles / "latest.json"
    if not latest.exists():
        return [], []
    info = json.loads(latest.read_text())
    new = sqlite3.connect(bundles / info["file"])
    try:
        pool_rows = pool.build(new, rows)
        prev = alerts.previous_bundle(bundles, info["patch"])
        alert_rows = []
        if prev is not None:
            old = sqlite3.connect(prev)
            try:
                alert_rows = [(*r, prev.stem, info["patch"]) for r in alerts.build(new, old, rows)]
            finally:
                old.close()
        return pool_rows, alert_rows
    finally:
        new.close()


async def build(client: RiotClient, state: State, data_dir: Path, cache: Path | None = None,
                temp_dir: Path | None = None) -> Path:
    t0 = time.time()
    mastery = await cached_mastery(client, state, cache)
    games = await asyncio.get_running_loop().run_in_executor(
        None, own_games, data_dir, state.own_hashes(), "256MB", temp_dir)
    rows = aggregate(games, mastery)
    path = write(data_dir / "profiles", rows, state.own_accounts(), *_from_bundles(data_dir, rows),
                 games=game_rows(games))
    log.info("profile written: %d games, %d rows (%.1fs)", len(games), len(rows), time.time() - t0)
    return path
