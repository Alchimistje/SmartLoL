"""SQLite crawl state: players (ladder), seen matches, patches, own accounts, counters."""

from __future__ import annotations

import hashlib
import random
import secrets
import sqlite3
import time
from collections.abc import Iterable
from pathlib import Path

SCHEMA = """
CREATE TABLE IF NOT EXISTS players (
    puuid TEXT PRIMARY KEY,
    platform TEXT NOT NULL,
    tier_group TEXT NOT NULL,
    rank INTEGER NOT NULL,
    lp INTEGER,
    snapshot_ts REAL NOT NULL,
    last_crawled_ts REAL,
    rnd REAL NOT NULL
);
CREATE INDEX IF NOT EXISTS players_pick ON players (platform, tier_group, rnd);

CREATE TABLE IF NOT EXISTS ladder_runs (
    platform TEXT PRIMARY KEY,
    finished_ts REAL NOT NULL,
    players INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS seen_matches (
    match_id TEXT PRIMARY KEY,
    region TEXT NOT NULL,
    patch TEXT,
    status TEXT NOT NULL,
    fetched_ts REAL NOT NULL
);
CREATE INDEX IF NOT EXISTS seen_patch ON seen_matches (patch);

CREATE TABLE IF NOT EXISTS patches (
    patch TEXT PRIMARY KEY,
    ddragon_version TEXT NOT NULL,
    first_seen_ts REAL NOT NULL
);

CREATE TABLE IF NOT EXISTS own_accounts (
    puuid TEXT PRIMARY KEY,
    riot_id TEXT NOT NULL,
    platform TEXT NOT NULL,
    puuid_hash TEXT NOT NULL,
    last_crawled_ts REAL
);

CREATE TABLE IF NOT EXISTS counters (
    day TEXT NOT NULL,
    name TEXT NOT NULL,
    value INTEGER NOT NULL,
    PRIMARY KEY (day, name)
);

CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"""


# Ladders are read daily: nobody loses more divisions than this by playing.
MAX_RANK_DROP = 3
RANK_KEEP_DAYS = 120


class State:
    def __init__(self, path: Path):
        path.parent.mkdir(parents=True, exist_ok=True)
        self.db = sqlite3.connect(path, isolation_level=None, check_same_thread=False)
        self.db.execute("PRAGMA journal_mode=WAL")
        self.db.execute("PRAGMA synchronous=NORMAL")
        self.db.executescript(SCHEMA)
        self._migrate()
        self.salt = self._salt()
        self.ranks_kept = 0  # ladder rows ignored because of a reset, since the start

    def _migrate(self) -> None:
        cols = {r[1] for r in self.db.execute("PRAGMA table_info(own_accounts)")}
        if "owner" not in cols:  # 'me' or 'duo'
            self.db.execute("ALTER TABLE own_accounts ADD COLUMN owner TEXT NOT NULL DEFAULT 'me'")
        if "retired" not in cols:  # 1: PUUID from another API key's app; kept for history, not crawled
            self.db.execute("ALTER TABLE own_accounts ADD COLUMN retired INTEGER NOT NULL DEFAULT 0")
        if "removed" not in cols:  # 1: taken out of the settings; counts for nothing until it comes back
            self.db.execute("ALTER TABLE own_accounts ADD COLUMN removed INTEGER NOT NULL DEFAULT 0")

    def close(self) -> None:
        self.db.close()

    # --- meta / privacy --------------------------------------------------------------------

    def _salt(self) -> str:
        row = self.db.execute("SELECT value FROM meta WHERE key='salt'").fetchone()
        if row:
            return row[0]
        salt = secrets.token_hex(16)
        self.db.execute("INSERT INTO meta VALUES ('salt', ?)", (salt,))
        return salt

    def hash_puuid(self, puuid: str) -> str:
        return hashlib.sha256((self.salt + puuid).encode()).hexdigest()[:20]

    # --- players -----------------------------------------------------------------------------

    def upsert_players(self, rows: Iterable[tuple[str, str, str, int, int]]) -> int:
        """rows: (puuid, platform, tier_group, rank, lp). Keeps last_crawled_ts.

        A rank far below the stored one is a season reset, not a worse player (January 2027 starts
        everybody at Iron IV with their MMR unchanged). The stored rank then stays, so games keep their
        real level; ``snapshot_ts`` stays too: after RANK_KEEP_DAYS without confirmation the ladder wins."""
        now = time.time()
        data = [(p, pl, tg, r, lp, now, random.random()) for p, pl, tg, r, lp in rows]
        cur = self.db.executemany(
            f"""INSERT INTO players (puuid, platform, tier_group, rank, lp, snapshot_ts, rnd)
               VALUES (?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT(puuid) DO UPDATE SET platform=excluded.platform,
                 tier_group=excluded.tier_group, rank=excluded.rank, lp=excluded.lp,
                 snapshot_ts=excluded.snapshot_ts
               WHERE excluded.rank >= players.rank - {MAX_RANK_DROP}
                  OR players.snapshot_ts < excluded.snapshot_ts - {RANK_KEEP_DAYS * 86400}""",
            data,
        )
        self.ranks_kept += len(data) - cur.rowcount
        return len(data)

    def finish_ladder(self, platform: str, players: int) -> None:
        self.db.execute("INSERT OR REPLACE INTO ladder_runs VALUES (?, ?, ?)", (platform, time.time(), players))

    def ladder_age_hours(self, platform: str) -> float:
        row = self.db.execute("SELECT finished_ts FROM ladder_runs WHERE platform=?", (platform,)).fetchone()
        return float("inf") if row is None else (time.time() - row[0]) / 3600

    def pick_player(self, platform: str, tier_group: str, cooldown_s: float) -> str | None:
        """Random player of this platform/tier not crawled within the cooldown."""
        cutoff = time.time() - cooldown_s
        for _ in range(4):
            r = random.random()
            row = self.db.execute(
                """SELECT puuid FROM players WHERE platform=? AND tier_group=? AND rnd>=?
                   AND (last_crawled_ts IS NULL OR last_crawled_ts<?) ORDER BY rnd LIMIT 1""",
                (platform, tier_group, r, cutoff),
            ).fetchone()
            if row:
                return row[0]
        return None

    def reset_players(self) -> None:
        """A ladder PUUID could not be decrypted: the ladder was fetched with another API key's app
        (encrypted ids are per app), so every row is unusable. Dropping the table is one quick step;
        deleting millions of rows one by one blocks the crawl for hours. Every ladder becomes due."""
        self.db.execute("DROP TABLE IF EXISTS players")
        self.db.executescript(SCHEMA)
        self.db.execute("DELETE FROM ladder_runs")

    def mark_player_crawled(self, puuid: str) -> None:
        self.db.execute("UPDATE players SET last_crawled_ts=?, rnd=? WHERE puuid=?",
                        (time.time(), random.random(), puuid))

    def ranks_of(self, puuids: list[str]) -> dict[str, int]:
        if not puuids:
            return {}
        q = ",".join("?" * len(puuids))
        return dict(self.db.execute(f"SELECT puuid, rank FROM players WHERE puuid IN ({q})", puuids))

    def player_counts(self) -> list[tuple[str, str, int]]:
        return self.db.execute(
            "SELECT platform, tier_group, count(*) FROM players GROUP BY 1, 2 ORDER BY 1, 2").fetchall()

    # --- matches -----------------------------------------------------------------------------

    def unseen(self, match_ids: list[str], *, own: bool = False) -> list[str]:
        """``own``: also those that are only in the general store, which is emptied after a few patches."""
        if not match_ids:
            return []
        q = ",".join("?" * len(match_ids))
        general = " AND status <> 'done'" if own else ""
        seen = {r[0] for r in self.db.execute(
            f"SELECT match_id FROM seen_matches WHERE match_id IN ({q}){general}", match_ids)}
        return [m for m in dict.fromkeys(match_ids) if m not in seen]

    def mark_seen(self, rows: Iterable[tuple[str, str, str | None, str]]) -> None:
        """rows: (match_id, region, patch, status)."""
        now = time.time()
        self.db.executemany("INSERT OR REPLACE INTO seen_matches VALUES (?, ?, ?, ?, ?)",
                            [(m, r, p, s, now) for m, r, p, s in rows])

    def prune_seen(self, patch: str, limit: int = 5000) -> int:
        """Forget up to ``limit`` matches of a deleted patch. A patch has over a million of them: one
        big DELETE would hold up everything else in the crawler for a long time."""
        return self.db.execute(
            "DELETE FROM seen_matches WHERE rowid IN (SELECT rowid FROM seen_matches WHERE patch=? LIMIT ?)",
            (patch, limit)).rowcount

    def match_counts(self) -> list[tuple[str, str, str, int]]:
        return self.db.execute(
            """SELECT patch, region, status, count(*) FROM seen_matches
               GROUP BY 1, 2, 3 ORDER BY 1 DESC, 2, 3""").fetchall()

    # --- patches -----------------------------------------------------------------------------

    def add_patch(self, patch: str, version: str, first_seen_ts: float) -> bool:
        cur = self.db.execute("INSERT OR IGNORE INTO patches VALUES (?, ?, ?)", (patch, version, first_seen_ts))
        if cur.rowcount == 0:
            self.db.execute("UPDATE patches SET ddragon_version=? WHERE patch=?", (version, patch))
        return cur.rowcount > 0

    def patches(self) -> list[tuple[str, str, float]]:
        return self.db.execute("SELECT patch, ddragon_version, first_seen_ts FROM patches").fetchall()

    # --- own accounts --------------------------------------------------------------------------

    def upsert_own(self, puuid: str, riot_id: str, platform: str, owner: str = "me") -> None:
        self.db.execute(
            """INSERT INTO own_accounts (puuid, riot_id, platform, puuid_hash, owner) VALUES (?, ?, ?, ?, ?)
               ON CONFLICT(puuid) DO UPDATE SET riot_id=excluded.riot_id, platform=excluded.platform,
                 owner=excluded.owner, retired=0, removed=0""",
            (puuid, riot_id, platform, self.hash_puuid(puuid), owner))

    def own_puuids(self, owner: str = "me") -> set[str]:
        return {r[0] for r in self.db.execute(
            "SELECT puuid FROM own_accounts WHERE owner=? AND removed=0", (owner,))}

    def own_hashes(self) -> dict[str, str]:
        """puuid_hash -> owner, as stored with the games."""
        return dict(self.db.execute("SELECT puuid_hash, owner FROM own_accounts WHERE removed=0"))

    def own_accounts(self) -> list[tuple[str, str, str, float | None]]:
        return self.db.execute(
            """SELECT owner, riot_id, platform, last_crawled_ts FROM own_accounts WHERE removed=0
               ORDER BY owner DESC, riot_id""").fetchall()

    def remove_own_except(self, puuids: set[str], riot_ids: set[str]) -> list[str]:
        """Accounts that are no longer in the settings stop counting: everything but these PUUIDs and
        (lowercase) Riot IDs. Marked rather than deleted, so adding one again brings its games back.
        Returns the Riot IDs removed now."""
        rows = self.db.execute("SELECT puuid, riot_id, retired FROM own_accounts WHERE removed=0").fetchall()
        keep_ids = riot_ids | {rid.lower() for p, rid, _ in rows if p in puuids}
        gone = {rid.lower(): rid for p, rid, retired in rows
                if not retired and p not in puuids and rid.lower() not in keep_ids}
        # A PUUID from an older API key goes along with the account it belonged to.
        self.db.executemany("UPDATE own_accounts SET removed=1 WHERE puuid=?",
                            [(p,) for p, rid, _ in rows if rid.lower() in gone])
        return sorted(gone.values())

    def own_due(self, region_platforms: list[str], max_age_s: float) -> list[str]:
        q = ",".join("?" * len(region_platforms))
        return [r[0] for r in self.db.execute(
            f"""SELECT puuid FROM own_accounts WHERE platform IN ({q}) AND retired=0 AND removed=0
                AND (last_crawled_ts IS NULL OR last_crawled_ts<?)""",
            [*region_platforms, time.time() - max_age_s])]

    def retire_own(self, puuid: str) -> None:
        """PUUID of another API key's app: stop crawling it but keep it, so older stored games
        (which carry that PUUID) still count as ours. The current one is registered at startup."""
        self.db.execute("UPDATE own_accounts SET retired=1 WHERE puuid=?", (puuid,))

    def mark_own_crawled(self, puuid: str) -> None:
        self.db.execute("UPDATE own_accounts SET last_crawled_ts=? WHERE puuid=?", (time.time(), puuid))

    def own_known(self, puuid: str) -> bool:
        return self.db.execute("SELECT 1 FROM own_accounts WHERE puuid=?", (puuid,)).fetchone() is not None

    # --- counters ----------------------------------------------------------------------------

    def bump(self, counts: dict[str, int]) -> None:
        day = time.strftime("%Y-%m-%d", time.gmtime())
        self.db.executemany(
            """INSERT INTO counters VALUES (?, ?, ?)
               ON CONFLICT(day, name) DO UPDATE SET value=value+excluded.value""",
            [(day, k, v) for k, v in counts.items() if v])

    def counters(self, days: int = 2) -> list[tuple[str, str, int]]:
        return self.db.execute(
            "SELECT day, name, value FROM counters WHERE day >= date('now', ?) ORDER BY 1 DESC, 2",
            (f"-{days - 1} day",)).fetchall()
