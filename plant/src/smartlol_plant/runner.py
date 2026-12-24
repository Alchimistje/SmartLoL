"""Long-running service: static sync, ladder snapshots, region workers, maintenance."""

from __future__ import annotations

import asyncio
import json
import logging
import time
from collections import Counter
from collections.abc import Awaitable, Callable

import httpx

from .config import Settings
from .crawl import ladder
from .crawl.worker import NoPlayersError, RegionWorker
from .maintenance import compact, gc_files, known_patches
from .riot.client import KeyInvalidError, RiotClient
from .riot.ratelimit import RateLimiter
from .riot.routing import platforms_for
from .staticdata import ddragon
from .store.datalock import DataInUseError
from .store.state import State

log = logging.getLogger(__name__)

KEY_PAUSE_S = 300
MAINTENANCE_RETRY_S = 300


async def _guard(name: str, client: RiotClient, body: Callable[[], Awaitable[float]]) -> None:
    """Run ``body`` forever; it returns how long to sleep. Survives errors and expired keys."""
    while True:
        try:
            delay = await body()
        except KeyInvalidError:
            log.error("%s: Riot API key rejected; put a valid key in the key file. Retrying in %ds",
                      name, KEY_PAUSE_S)
            delay = KEY_PAUSE_S
            client.reload_key()
        except asyncio.CancelledError:
            raise
        except Exception:
            log.exception("%s: unexpected error", name)
            delay = 60
        if delay:
            await asyncio.sleep(delay)


class Plant:
    def __init__(self, settings: Settings):
        self.s = settings
        settings.ensure_dirs()
        self.state = State(settings.db_path)
        self.client = RiotClient(settings.read_key, RateLimiter(settings.rate_safety))
        self._accounts_mtime: float | None = None
        self._resolve_pending = False  # the last lookup of the own accounts failed: try again
        self.workers = {r: RegionWorker(settings, self.client, self.state, r) for r in settings.regions}

    async def run(self) -> None:
        await ddragon.sync(self.s.data_dir, self.state)
        await self._resolve_own_accounts()
        tasks = [
            asyncio.create_task(_guard("static", self.client, self._static_loop)),
            asyncio.create_task(_guard("maintenance", self.client, self._maintenance_loop)),
            asyncio.create_task(_guard("stats", self.client, self._stats_loop)),
        ]
        for region, worker in self.workers.items():
            for platform in worker.platforms:
                tasks.append(asyncio.create_task(
                    _guard(f"ladder:{platform}", self.client, self._ladder_body(platform))))
            tasks.append(asyncio.create_task(_guard(f"crawl:{region}", self.client, self._crawl_body(worker))))
        log.info("plant running: regions=%s", ",".join(self.workers))
        try:
            await asyncio.gather(*tasks)
        finally:
            for w in self.workers.values():
                w.flush()
            self._flush_stats()
            await self.client.aclose()

    def _accounts_file_mtime(self) -> float | None:
        try:
            return self.s.accounts_file.stat().st_mtime
        except OSError:
            return None

    async def _resolve_own_accounts(self) -> None:
        """Look up the accounts from the settings. Never raises: the stats loop tries again after a failure."""
        from .crawl.accounts import file_accounts, resolve_own, riot_ids

        mtime = self._accounts_file_mtime()
        me, duo = file_accounts(self.s.accounts_file)
        mine, theirs = list(dict.fromkeys(self.s.own_accounts + me)), list(dict.fromkeys(self.s.duo_accounts + duo))
        self._resolve_pending = True
        try:
            found = await resolve_own(self.client, self.state, mine, "me")
            found |= await resolve_own(self.client, self.state, theirs, "duo")
        except KeyInvalidError:
            log.error("could not resolve own accounts: API key rejected")
            return
        except httpx.HTTPError as e:
            log.warning("could not resolve own accounts, trying again: %s", e)
            return
        self._resolve_pending = False
        self._accounts_mtime = mtime
        if me:  # an empty or unreadable file says nothing about who was removed
            for rid in self.state.remove_own_except(found, riot_ids(mine + theirs)):
                log.info("account %s is no longer in the settings: not tracked any more", rid)

    async def _static_loop(self) -> float:
        await ddragon.sync(self.s.data_dir, self.state)
        return 3600

    def _ladder_body(self, platform: str) -> Callable[[], Awaitable[float]]:
        async def body() -> float:
            if self.state.ladder_age_hours(platform) >= self.s.ladder_refresh_hours:
                await ladder.refresh(self.client, self.state, platform, self.s.ladder_max_pages)
            return 300  # cheap check; a key change can make the ladder due early

        return body

    def _crawl_body(self, worker: RegionWorker) -> Callable[[], Awaitable[float]]:
        async def body() -> float:
            try:
                await worker.step()
                if worker.own_stale:
                    worker.own_stale = False
                    await self._resolve_own_accounts()
                return 0
            except NoPlayersError:
                worker.flush()
                return 60

        return body

    async def _maintenance_loop(self) -> float:
        await asyncio.sleep(600)  # let the crawl warm up first
        loop = asyncio.get_running_loop()
        lock = self.s.data_lock_path
        waiting = False
        while True:
            try:
                await loop.run_in_executor(None, compact, self.s.data_dir, lock)
                await loop.run_in_executor(None, compact, self.s.data_dir / "own", lock)
                dropped = await loop.run_in_executor(
                    None, gc_files, self.s.data_dir, known_patches(self.s.data_dir, self.state),
                    self.s.keep_patches, lock)
                for patch in dropped:
                    while self.state.prune_seen(patch):
                        await asyncio.sleep(0)  # let the crawl go on in between
            except DataInUseError as e:  # merged partitions are done; carry on in the next gap
                if not waiting:
                    log.info("maintenance: waiting, %s", e)
                waiting = True
                await asyncio.sleep(MAINTENANCE_RETRY_S)
            else:
                log.info("maintenance: done")
                return self.s.maintenance_hours * 3600

    async def _stats_loop(self) -> float:
        # Edited in the desktop app's settings, or not looked up yet.
        if self._resolve_pending or self._accounts_file_mtime() != self._accounts_mtime:
            await self._resolve_own_accounts()
        self._flush_stats()
        for w in self.workers.values():
            if w.batch.due() or w.own_batch.due():
                w.flush()
        self.s.heartbeat_path.write_text(str(time.time()))
        self._write_status()
        return 60

    def _write_status(self) -> None:
        """``profiles/plant_status.json``: lets the desktop client warn about an expired key or a dead plant."""
        crawled = [r[3] for r in self.state.own_accounts() if r[3]]
        status = {
            "updated_ts": time.time(),
            "key_ok": self.client.key_rejected_since is None,
            "key_rejected_since": self.client.key_rejected_since,
            "own_crawled_ts": max(crawled) if crawled else None,
            "own_refresh_minutes": self.s.own_refresh_minutes,
        }
        out = self.s.data_dir / "profiles" / "plant_status.json"
        out.parent.mkdir(parents=True, exist_ok=True)
        tmp = out.with_suffix(".json.part")
        tmp.write_text(json.dumps(status), encoding="utf-8")
        tmp.replace(out)

    def _flush_stats(self) -> None:
        counts: Counter[str] = Counter(self.client.counters)
        self.client.counters.clear()
        for w in self.workers.values():
            counts.update(w.counters)
            w.counters.clear()
        self.state.bump(dict(counts))


__all__ = ["Plant", "platforms_for"]
