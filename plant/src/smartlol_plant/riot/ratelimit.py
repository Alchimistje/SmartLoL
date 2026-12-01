"""Client-side rate limiting that mirrors Riot's per-routing-value limits.

Riot sends its limits in headers like ``X-App-Rate-Limit: 20:1,100:120`` (count:seconds).
We keep a sliding log of our own send times per bucket and wait until every window has room.
Buckets: one app bucket per routing value (``euw1``, ``europe``...) plus one method bucket per
(routing value, endpoint). Limits update from response headers, so a production key would
automatically get its higher limits.
"""

from __future__ import annotations

import asyncio
import math
import time
from collections import deque
from collections.abc import Callable

# Personal/development key defaults until the first response tells us otherwise.
DEFAULT_APP_LIMITS: list[tuple[int, float]] = [(20, 1.0), (100, 120.0)]


def parse_limits(header: str | None) -> list[tuple[int, float]]:
    if not header:
        return []
    out: list[tuple[int, float]] = []
    for part in header.split(","):
        count, _, secs = part.strip().partition(":")
        if count and secs:
            out.append((int(count), float(secs)))
    return out


class Bucket:
    def __init__(self, limits: list[tuple[int, float]], safety: float, clock: Callable[[], float]):
        self._clock = clock
        self._safety = safety
        self._sent: deque[float] = deque()
        self._blocked_until = 0.0
        self.limits: list[tuple[int, float]] = []
        self.set_limits(limits)

    def set_limits(self, limits: list[tuple[int, float]]) -> None:
        if limits:
            # A small margin on the window covers clock skew and network delay.
            self.limits = [(max(1, math.floor(n * self._safety)), w + 0.25) for n, w in limits]

    def block_for(self, seconds: float) -> None:
        self._blocked_until = max(self._blocked_until, self._clock() + seconds)

    def wait_time(self) -> float:
        now = self._clock()
        wait = max(0.0, self._blocked_until - now)
        if not self.limits:
            return wait
        longest = max(w for _, w in self.limits)
        while self._sent and self._sent[0] <= now - longest:
            self._sent.popleft()
        for count, window in self.limits:
            in_window = [t for t in self._sent if t > now - window]
            if len(in_window) >= count:
                wait = max(wait, in_window[-count] + window - now)
        return wait

    def record(self) -> None:
        self._sent.append(self._clock())


class RateLimiter:
    def __init__(self, safety: float = 0.95, clock: Callable[[], float] = time.monotonic):
        self._safety = safety
        self._clock = clock
        self._app: dict[str, Bucket] = {}
        self._method: dict[tuple[str, str], Bucket] = {}
        self._locks: dict[str, asyncio.Lock] = {}

    def _app_bucket(self, routing: str) -> Bucket:
        if routing not in self._app:
            self._app[routing] = Bucket(DEFAULT_APP_LIMITS, self._safety, self._clock)
        return self._app[routing]

    def _method_bucket(self, routing: str, method: str) -> Bucket:
        key = (routing, method)
        if key not in self._method:
            self._method[key] = Bucket([], self._safety, self._clock)
        return self._method[key]

    async def acquire(self, routing: str, method: str) -> None:
        lock = self._locks.setdefault(routing, asyncio.Lock())
        async with lock:
            app, meth = self._app_bucket(routing), self._method_bucket(routing, method)
            while True:
                wait = max(app.wait_time(), meth.wait_time())
                if wait <= 0:
                    break
                await asyncio.sleep(wait)
            app.record()
            meth.record()

    def update(self, routing: str, method: str, headers) -> None:
        self._app_bucket(routing).set_limits(parse_limits(headers.get("X-App-Rate-Limit")))
        self._method_bucket(routing, method).set_limits(parse_limits(headers.get("X-Method-Rate-Limit")))

    def on_429(self, routing: str, method: str, retry_after: float, limit_type: str | None) -> None:
        if limit_type == "method":
            self._method_bucket(routing, method).block_for(retry_after)
        else:  # "application", "service" or unknown: back off the whole routing value
            self._app_bucket(routing).block_for(retry_after)
