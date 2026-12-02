import asyncio

import httpx
import pytest
import respx

from smartlol_plant.riot.client import KeyInvalidError, RiotClient
from smartlol_plant.riot.ratelimit import Bucket, RateLimiter, parse_limits


class FakeClock:
    def __init__(self):
        self.t = 1000.0

    def __call__(self):
        return self.t


def test_parse_limits():
    assert parse_limits("20:1,100:120") == [(20, 1.0), (100, 120.0)]
    assert parse_limits(None) == []


def test_bucket_waits_for_oldest_request_in_window():
    clock = FakeClock()
    b = Bucket([(3, 10.0)], safety=1.0, clock=clock)
    for _ in range(3):
        assert b.wait_time() == 0
        b.record()
        clock.t += 1
    # 3 sent at t=1000,1001,1002; now t=1003 -> first one leaves the (10.25s) window at 1010.25
    assert b.wait_time() == pytest.approx(7.25)
    clock.t = 1010.3
    assert b.wait_time() == 0


def test_safety_factor_and_block():
    clock = FakeClock()
    b = Bucket([(100, 120.0)], safety=0.95, clock=clock)
    assert b.limits == [(95, 120.25)]
    b.block_for(5)
    assert b.wait_time() == pytest.approx(5)


async def test_limiter_spaces_requests():
    limiter = RateLimiter(safety=1.0)
    limiter._app_bucket("euw1").limits = [(2, 0.2)]
    loop = asyncio.get_running_loop()
    start = loop.time()
    for _ in range(3):
        await limiter.acquire("euw1", "m")
    assert loop.time() - start >= 0.19


@respx.mock
async def test_client_retries_429_and_reloads_key():
    keys = iter(["k1", "k2"])
    route = respx.get("https://euw1.api.riotgames.com/x").mock(side_effect=[
        httpx.Response(429, headers={"Retry-After": "0", "X-Rate-Limit-Type": "application"}),
        httpx.Response(401),
        httpx.Response(200, json={"ok": True}, headers={"X-App-Rate-Limit": "20:1,100:120"}),
    ])
    client = RiotClient(lambda: next(keys))
    assert await client.get("euw1", "/x", "m") == {"ok": True}
    assert route.call_count == 3
    assert route.calls[-1].request.headers["X-Riot-Token"] == "k2"
    assert client.counters["429:euw1"] == 1
    await client.aclose()


@respx.mock
async def test_client_raises_when_key_stays_invalid():
    respx.get("https://euw1.api.riotgames.com/x").mock(return_value=httpx.Response(403))
    client = RiotClient(lambda: "same")
    with pytest.raises(KeyInvalidError):
        await client.get("euw1", "/x", "m")
    since = client.key_rejected_since
    assert since is not None
    with pytest.raises(KeyInvalidError):
        await client.get("euw1", "/x", "m")
    assert client.key_rejected_since == since  # first rejection time is kept
    await client.aclose()


@respx.mock
async def test_client_clears_key_rejection_on_success():
    respx.get("https://euw1.api.riotgames.com/x").mock(side_effect=[
        httpx.Response(403), httpx.Response(200, json=[], headers={"X-App-Rate-Limit": "20:1"})])
    client = RiotClient(lambda: "same")
    with pytest.raises(KeyInvalidError):
        await client.get("euw1", "/x", "m")
    assert await client.get("euw1", "/x", "m") == []
    assert client.key_rejected_since is None
    await client.aclose()


@respx.mock
async def test_client_404_returns_none():
    respx.get("https://europe.api.riotgames.com/lol/match/v5/matches/EUW1_1").mock(
        return_value=httpx.Response(404))
    client = RiotClient(lambda: "k")
    assert await client.match("europe", "EUW1_1") is None
    await client.aclose()
