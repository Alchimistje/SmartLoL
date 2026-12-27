"""Ladder snapshots: Gold+ ranked solo players per platform -> players table (puuid -> rank)."""

from __future__ import annotations

import logging

from ..riot.client import RiotClient
from ..riot.routing import APEX_TIERS, DIVISIONS, LADDER_TIERS, rank_value, tier_group
from ..store.state import State

log = logging.getLogger(__name__)


async def snapshot(client: RiotClient, state: State, platform: str, *,
                   tiers: list[str] | None = None, max_pages: int = 0) -> int:
    # Top-down, so the crawl can start on high-elo players while lower tiers are still loading.
    tiers = tiers or [*reversed(APEX_TIERS), *reversed(LADDER_TIERS)]
    total = 0
    for tier in tiers:
        if tier in APEX_TIERS:
            league = await client.apex_league(platform, tier)
            entries = (league or {}).get("entries", [])
            total += state.upsert_players(
                (e["puuid"], platform, "APEX", rank_value(tier, None), e.get("leaguePoints"))
                for e in entries if e.get("puuid"))
            continue
        for division in DIVISIONS:
            page = 1
            while not max_pages or page <= max_pages:
                entries = await client.league_entries(platform, tier, division, page) or []
                if not entries:
                    break
                total += state.upsert_players(
                    (e["puuid"], platform, tier_group(tier), rank_value(tier, division), e.get("leaguePoints"))
                    for e in entries if e.get("puuid"))
                page += 1
        log.info("ladder %s %s done (%d players so far)", platform, tier, total)
    return total


async def refresh(client: RiotClient, state: State, platform: str, max_pages: int = 0) -> int:
    kept = state.ranks_kept
    n = await snapshot(client, state, platform, max_pages=max_pages)
    state.finish_ladder(platform, n)
    log.info("ladder %s snapshot finished: %d players", platform, n)
    if state.ranks_kept > kept:  # approximate: ladders load side by side
        log.info("ladder %s: kept about %d earlier ranks (season reset)", platform, state.ranks_kept - kept)
    return n
