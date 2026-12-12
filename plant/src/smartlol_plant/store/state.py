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


class State:
    def __init__(self, path: Path):
        path.parent.mkdir(parents=True, exist_ok=True)
        self.db = sqlite3.connect(path, isolation_level=None, check_same_thread=False)
        self.db.execute("PRAGMA journal_mode=WAL")
        self.db.execute("PRAGMA synchronous=NORMAL")
        self.db.executescript(SCHEMA)
        self._migrate()
        self.salt = self._salt()

    def _migrate(self) -> None:
        cols = {r[1] for r in self.db.execute("PRAGMA table_info(own_accounts)")}
        if "owner" not in cols:  # 'me' or 'duo'
            self.db.execute("ALTER TABLE own_accounts ADD COLUMN owner TEXT NOT NULL DEFAULT 'me'")
        if "retired" not in cols:  # 1: PUUID from another API key's app; kept for history, not crawled
            self.db.execute("ALTER TABLE own_accounts ADD COLUMN retired INTEGER NOT NULL DEFAULT 0")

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
        """rows: (puuid, platform, tier_group, rank, lp). Keeps last_crawled_ts."""
        now = time.time()
        data = [(p, pl, tg, r, lp, now, random.random()) for p, pl, tg, r, lp in rows]
        self.db.executemany(
            """INSERT INTO players (puuid, platform, tier_group, rank, lp, snapshot_ts, rnd)
               VALUES (?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT(puuid) DO UPDATE SET platform=excluded.platform,
                 tier_group=excluded.tier_group, rank=excluded.rank, lp=excluded.lp,
                 snapshot_ts=excluded.snapshot_ts""",
            data,
        )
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

    def unseen(self, match_ids: list[str]) -> list[str]:
        if not match_ids:
            return []
        q = ",".join("?" * len(match_ids))
        seen = {r[0] for r in self.db.execute(
            f"SELECT match_id FROM seen_matches WHERE match_id IN ({q})", match_ids)}
        return [m for m in match_ids if m not in seen]

    def mark_seen(self, rows: Iterable[tuple[str, str, str | None, str]]) -> None:
        """rows: (match_id, region, patch, status)."""
        now = time.time()
        self.db.executemany("INSERT OR REPLACE INTO seen_matches VALUES (?, ?, ?, ?, ?)",
                            [(m, r, p, s, now) for m, r, p, s in rows])

    def prune_seen(self, keep_patches: set[str]) -> int:
        q = ",".join("?" * len(keep_patches))
        cur = self.db.execute(f"DELETE FROM seen_matches WHERE patch IS NOT NULL AND patch NOT IN ({q})",
                              list(keep_patches))
        return cur.rowcount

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
                 owner=excluded.owner, retired=0""",
            (puuid, riot_id, platform, self.hash_puuid(puuid), owner))

    def own_puuids(self, owner: str = "me") -> set[str]:
        return {r[0] for r in self.db.execute("SELECT puuid FROM own_accounts WHERE owner=?", (owner,))}

    def own_accounts(self) -> list[tuple[str, str, str, float | None]]:
        return self.db.execute(
            "SELECT owner, riot_id, platform, last_crawled_ts FROM own_accounts ORDER BY owner DESC, riot_id"
        ).fetchall()

    def own_due(self, region_platforms: list[str], max_age_s: float) -> list[str]:
        q = ",".join("?" * len(region_platforms))
        return [r[0] for r in self.db.execute(
            f"""SELECT puuid FROM own_accounts WHERE platform IN ({q}) AND retired=0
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
