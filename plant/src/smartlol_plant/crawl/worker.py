"""Per-region crawl worker: pick a player, fetch their new matches + timelines, store them."""

from __future__ import annotations

import logging
import random
from collections import Counter

from ..config import Settings
from ..riot.client import ForeignIdError, RiotClient
from ..riot.routing import patch_of, platforms_for
from ..staticdata.ddragon import current_patch
from ..store.extract import extract_match
from ..store.state import State
from ..store.writer import Batch

log = logging.getLogger(__name__)

OWN_QUEUES = [420, 440, 400, 700]  # solo, flex, normal draft, clash
MAX_NEW_PER_PLAYER = 20  # spread the sample over many players
MIN_TIMELINE_DURATION_S = 300  # remakes get no timeline


class NoPlayersError(RuntimeError):
    pass


class RegionWorker:
    def __init__(self, settings: Settings, client: RiotClient, state: State, region: str):
        self.s = settings
        self.client = client
        self.state = state
        self.region = region
        self.platforms = [p for p in platforms_for(region) if settings.platform_weights.get(p, 0) > 0]
        self.batch = Batch(settings.data_dir, region, state,
                           max_size=settings.batch_size, max_age_s=settings.batch_max_age_s)
        # Own/duo history spans old patches: keep it in a separate store that retention never touches.
        self.own_batch = Batch(settings.data_dir / "own", region, state, permanent=True,
                               max_size=settings.batch_size, max_age_s=settings.batch_max_age_s)
        self.pending: set[str] = set()
        self.counters: Counter[str] = Counter()
        self.own_puuids: set[str] = set()
        # Set when an own PUUID turned out to belong to another API key's app: re-resolve the accounts.
        self.own_stale = False

    def refresh_own(self) -> None:
        self.own_puuids = self.state.own_puuids("me")

    # --- selection ------------------------------------------------------------------------------

    def pick(self) -> tuple[str, bool]:
        own = self.state.own_due(self.platforms, self.s.own_refresh_minutes * 60) if self.platforms else []
        if own:
            return own[0], True
        cooldown = self.s.player_cooldown_hours * 3600
        plats = self.platforms[:]
        weights = [self.s.platform_weights[p] for p in plats]
        groups = list(self.s.tier_weights)
        gweights = [self.s.tier_weights[g] for g in groups]
        for _ in range(12):
            platform = random.choices(plats, weights)[0]
            group = random.choices(groups, gweights)[0]
            puuid = self.state.pick_player(platform, group, cooldown)
            if puuid:
                return puuid, False
        # Weighted picks failed (ladder still filling?): try every combination once.
        for platform in plats:
            for group in groups:
                puuid = self.state.pick_player(platform, group, cooldown)
                if puuid:
                    return puuid, False
        raise NoPlayersError(f"no crawlable players in {self.region} yet")

    # --- crawling -------------------------------------------------------------------------------

    async def step(self) -> int:
        puuid, own = self.pick()
        try:
            n = await self.crawl_player(puuid, own=own)
        except ForeignIdError:
            # Encrypted PUUIDs are per app: these came from an earlier API key.
            if own:
                self.state.retire_own(puuid)
                self.own_stale = True
                log.info("%s: own account PUUID is from another API key; re-resolving", self.region)
            else:
                self.state.reset_players()
                log.info("%s: ladder players are from another API key; cleared, ladders refetch", self.region)
            return 0
        if own:
            self.state.mark_own_crawled(puuid)
        else:
            self.state.mark_player_crawled(puuid)
        if self.batch.due() or self.own_batch.due():
            self.flush()
        return n

    async def crawl_player(self, puuid: str, *, own: bool = False) -> int:
        if own:
            self.refresh_own()
            ids: list[str] = []
            for q in OWN_QUEUES:
                ids += await self.client.match_ids(self.region, puuid, queue=q, count=100)
        else:
            _, start = current_patch(self.state)
            ids = await self.client.match_ids(self.region, puuid, start_time=start, type_="ranked", count=100)
        new = [m for m in self.state.unseen(ids, own=own) if m not in self.pending]
        if not own:
            new = new[:MAX_NEW_PER_PLAYER]
        fetched = 0
        for match_id in new:
            if await self.fetch_one(match_id, own=own):
                fetched += 1
            if own and self.own_batch.due():
                self.flush()  # long first-time histories: save progress as we go
        return fetched

    async def fetch_one(self, match_id: str, *, own: bool = False) -> bool:
        batch = self.own_batch if own else self.batch
        self.pending.add(match_id)
        match = await self.client.match(self.region, match_id)
        info = (match or {}).get("info") or {}
        if not info.get("gameVersion") or not info.get("participants"):
            # Not on Riot's side any more, or a game that never started: nothing to store.
            batch.add_skipped(match_id, "aborted" if match else "missing")
            self.pending.add(match_id)
            return False
        patch = patch_of(info["gameVersion"])
        timeline = None
        if (info.get("gameDuration") or 0) >= MIN_TIMELINE_DURATION_S:
            timeline = await self.client.timeline(self.region, match_id)
        puuids = [p["puuid"] for p in info["participants"] if p.get("puuid")]
        rows = extract_match(match, timeline, hash_puuid=self.state.hash_puuid,
                             ranks=self.state.ranks_of(puuids), own_puuids=self.own_puuids)
        batch.add(match, timeline, rows, patch)
        # Again: a flush while we were waiting for Riot has cleared it, and until the next flush this
        # is the only sign that we have the game.
        self.pending.add(match_id)
        self.counters[f"{'own_' if own else ''}matches:{self.region}"] += 1
        if timeline is not None:
            self.counters[f"timelines:{self.region}"] += 1
        return True

    def flush(self) -> int:
        n = self.batch.flush() + self.own_batch.flush()
        self.pending.clear()
        if n:
            log.info("%s: flushed %d matches", self.region, n)
        return n
