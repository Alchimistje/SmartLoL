"""Own/duo profile export: dedupe across stores, role + ANY rows, mastery stacking, comfort."""

import asyncio
import copy
import sqlite3

import respx

from smartlol_plant.riot.client import RiotClient
from smartlol_plant.riot.ratelimit import RateLimiter
from smartlol_plant.stats import profile
from smartlol_plant.store.extract import extract_match
from smartlol_plant.store.state import State
from smartlol_plant.store.writer import Batch


def _store(batch, match, state):
    batch.add(match, None, extract_match(match, None, hash_puuid=state.hash_puuid, ranks={}), "16.23")


def test_comfort_curve():
    assert profile.comfort(0, 0) == -profile.COMFORT_MAX
    assert profile.comfort(50, 0) > -0.01
    assert profile.comfort(0, 150_000) == profile.comfort(100, 0)  # mastery counts as games


@respx.mock
def test_profile_build(tmp_path, match):
    data = tmp_path / "data"
    state = State(tmp_path / "s.sqlite")
    state.upsert_own("puuid-1", "Me#EUW", "euw1")  # TOP champ 101, team 100 (wins)
    state.upsert_own("puuid-9", "Me2#EUW", "euw1")  # BOTTOM champ 109, team 200 (loses)
    state.upsert_own("puuid-2", "Duo#EUW", "euw1", owner="duo")  # JUNGLE champ 102

    own = Batch(data / "own", "europe", state, max_size=99, max_age_s=999, permanent=True)
    main = Batch(data, "europe", state, max_size=99, max_age_s=999)
    _store(own, match, state)
    _store(main, copy.deepcopy(match), state)  # same game in both stores -> counted once
    second = copy.deepcopy(match)
    second["metadata"]["matchId"] = "EUW1_124"
    _store(main, second, state)
    aram = copy.deepcopy(match)
    aram["metadata"]["matchId"], aram["info"]["queueId"] = "EUW1_125", 450  # not SR: ignored
    _store(main, aram, state)
    own.flush()
    main.flush()

    respx.get(url__regex=r".*/champion-masteries/by-puuid/puuid-1").respond(
        200, json=[{"championId": 101, "championPoints": 30000, "championLevel": 7},
                   {"championId": 55, "championPoints": 90000, "championLevel": 9}])
    respx.get(url__regex=r".*/champion-masteries/by-puuid/puuid-9").respond(
        200, json=[{"championId": 101, "championPoints": 5000, "championLevel": 10}])
    respx.get(url__regex=r".*/champion-masteries/by-puuid/puuid-2").respond(200, json=[])

    async def go():
        client = RiotClient(lambda: "k", RateLimiter())
        try:
            return await profile.build(client, state, data)
        finally:
            await client.aclose()

    path = asyncio.run(go())
    db = sqlite3.connect(path)
    rows = {(o, c, r): (g, w, pts, lvl, cf) for o, c, r, g, w, pts, lvl, cf in db.execute(
        "SELECT owner, champion_id, role, games, wins, mastery_points, mastery_level, comfort FROM champ")}
    db.close()

    assert rows[("me", 101, "TOP")][:2] == (2, 2)  # 2 distinct SR games, both won
    assert rows[("me", 109, "BOTTOM")][:2] == (2, 0)
    assert rows[("me", 101, "ANY")][2:4] == (35000, 10)  # points summed, highest level kept
    assert rows[("me", 55, "ANY")][0] == 0 and rows[("me", 55, "ANY")][4] > -0.02  # mastery-only champ
    assert rows[("duo", 102, "JUNGLE")][:2] == (2, 2)
    assert not any(o == "duo" and c == 101 for o, c, _ in rows)  # no cross-owner leakage
    assert len({c for o, c, _ in rows}) == 4  # only own/duo champions (101, 109, 55, 102)
