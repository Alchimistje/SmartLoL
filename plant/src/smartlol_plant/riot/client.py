"""Async Riot API client with rate limiting, retries and key reloading."""

from __future__ import annotations

import asyncio
import logging
import time
from collections import Counter
from collections.abc import Callable
from typing import Any

import httpx

from .ratelimit import RateLimiter

log = logging.getLogger(__name__)


class KeyInvalidError(RuntimeError):
    """The API key was rejected (expired development key, revoked, or wrong)."""


class ForeignIdError(RuntimeError):
    """Riot could not decrypt a PUUID: it was issued to another API key's app (each app gets its own)."""


class RiotClient:
    def __init__(
        self,
        read_key: Callable[[], str],
        limiter: RateLimiter | None = None,
        http: httpx.AsyncClient | None = None,
        max_retries: int = 5,
    ):
        self._read_key = read_key
        self._key = read_key()
        self.limiter = limiter or RateLimiter()
        self._http = http or httpx.AsyncClient(timeout=httpx.Timeout(30.0, connect=10.0))
        self._max_retries = max_retries
        self.counters: Counter[str] = Counter()
        # Wall time the key was first rejected; None while the key works (exported in plant_status.json).
        self.key_rejected_since: float | None = None

    async def aclose(self) -> None:
        await self._http.aclose()

    async def get(self, routing: str, path: str, method: str, params: dict[str, Any] | None = None) -> Any:
        """GET https://{routing}.api.riotgames.com{path}. Returns parsed JSON, or None on 404."""
        url = f"https://{routing}.api.riotgames.com{path}"
        attempt = 0
        while True:
            await self.limiter.acquire(routing, method)
            self.counters[f"req:{routing}"] += 1
            try:
                resp = await self._http.get(url, params=params, headers={"X-Riot-Token": self._key})
            except (httpx.TransportError, httpx.TimeoutException) as exc:
                attempt += 1
                if attempt > self._max_retries:
                    raise
                log.warning("network error on %s (%s: %s), retry %d", url, type(exc).__name__, exc, attempt)
                await asyncio.sleep(min(60, 2**attempt))
                continue

            self.limiter.update(routing, method, resp.headers)
            status = resp.status_code
            if status == 200:
                self.key_rejected_since = None
                return resp.json()
            if status == 404:
                return None
            if status == 429:
                self.counters[f"429:{routing}"] += 1
                retry_after = float(resp.headers.get("Retry-After", "10"))
                limit_type = resp.headers.get("X-Rate-Limit-Type")
                log.warning("429 on %s (%s), waiting %.0fs", routing, limit_type, retry_after)
                self.limiter.on_429(routing, method, retry_after, limit_type)
                continue
            if status in (401, 403):
                new_key = self._read_key()
                if new_key != self._key:
                    log.info("API key file changed, reloading")
                    self._key = new_key
                    continue
                if self.key_rejected_since is None:
                    self.key_rejected_since = time.time()
                raise KeyInvalidError(f"{status} from Riot API: key rejected or expired")
            if status == 400 and "decrypting" in resp.text:
                raise ForeignIdError(path)
            if status >= 500:
                attempt += 1
                if attempt > self._max_retries:
                    resp.raise_for_status()
                await asyncio.sleep(min(60, 2**attempt))
                continue
            resp.raise_for_status()

    def reload_key(self) -> bool:
        new_key = self._read_key()
        changed = new_key != self._key
        self._key = new_key
        return changed

    # --- endpoints -------------------------------------------------------------------------

    async def league_entries(self, platform: str, tier: str, division: str, page: int,
                             queue: str = "RANKED_SOLO_5x5") -> list[dict] | None:
        return await self.get(platform, f"/lol/league/v4/entries/{queue}/{tier}/{division}",
                              "league-entries", {"page": page})

    async def apex_league(self, platform: str, tier: str, queue: str = "RANKED_SOLO_5x5") -> dict | None:
        name = {"MASTER": "masterleagues", "GRANDMASTER": "grandmasterleagues",
                "CHALLENGER": "challengerleagues"}[tier]
        return await self.get(platform, f"/lol/league/v4/{name}/by-queue/{queue}", f"league-{name}")

    async def match_ids(self, region: str, puuid: str, *, start_time: int | None = None,
                        queue: int | None = None, type_: str | None = None,
                        start: int = 0, count: int = 100) -> list[str]:
        params: dict[str, Any] = {"start": start, "count": count}
        if start_time is not None:
            params["startTime"] = start_time
        if queue is not None:
            params["queue"] = queue
        if type_ is not None:
            params["type"] = type_
        return await self.get(region, f"/lol/match/v5/matches/by-puuid/{puuid}/ids",
                              "match-ids", params) or []

    async def match(self, region: str, match_id: str) -> dict | None:
        return await self.get(region, f"/lol/match/v5/matches/{match_id}", "match")

    async def timeline(self, region: str, match_id: str) -> dict | None:
        return await self.get(region, f"/lol/match/v5/matches/{match_id}/timeline", "timeline")

    async def champion_masteries(self, platform: str, puuid: str) -> list[dict]:
        return await self.get(platform, f"/lol/champion-mastery/v4/champion-masteries/by-puuid/{puuid}",
                              "champion-masteries") or []

    async def account_by_riot_id(self, region: str, game_name: str, tag_line: str) -> dict | None:
        return await self.get(region, f"/riot/account/v1/accounts/by-riot-id/{game_name}/{tag_line}",
                              "account-by-riot-id")
