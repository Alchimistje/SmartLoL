"""Own/duo profile export: dedupe across stores, role + ANY rows, mastery stacking, comfort."""

import asyncio
import copy
import sqlite3

import httpx
import respx

from smartlol_plant.riot.client import RiotClient
from smartlol_plant.riot.ratelimit import RateLimiter
from smartlol_plant.stats import profile
from smartlol_plant.store.extract import extract_match
from smartlol_plant.store.state import State
from smartlol_plant.store.writer import Batch


def _store(batch, match, state, timeline=None):
    batch.add(match, timeline, extract_match(match, timeline, hash_puuid=state.hash_puuid, ranks={}), "16.23")


def test_comfort_curve():
    assert profile.comfort(0, 0) == -profile.COMFORT_MAX
    assert profile.comfort(50, 0) > -0.01
    assert profile.comfort(0, 150_000) == profile.comfort(100, 0)  # mastery counts as games


@respx.mock
def test_profile_build(tmp_path, match, timeline):
    data = tmp_path / "data"
    state = State(tmp_path / "s.sqlite")
    state.upsert_own("puuid-1", "Me#EUW", "euw1")  # TOP champ 101, team 100 (wins)
    state.upsert_own("puuid-9", "Me2#EUW", "euw1")  # BOTTOM champ 109, team 200 (loses)
    state.upsert_own("puuid-2", "Duo#EUW", "euw1", owner="duo")  # JUNGLE champ 102

    own = Batch(data / "own", "europe", state, max_size=99, max_age_s=999, permanent=True)
    main = Batch(data, "europe", state, max_size=99, max_age_s=999)
    _store(own, match, state, timeline)
    _store(main, copy.deepcopy(match), state, copy.deepcopy(timeline))  # same game in both stores -> counted once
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
    games = db.execute("SELECT match_id, owner, champion_id, team, win FROM games ORDER BY match_id, owner").fetchall()
    lane = db.execute("SELECT match_id, owner, opponent_id, gd15, lane_kills, lane_deaths FROM games "
                      "ORDER BY match_id, owner").fetchall()
    db.close()

    assert rows[("me", 101, "TOP")][:2] == (2, 2)  # 2 distinct SR games, both won
    assert rows[("me", 109, "BOTTOM")][:2] == (2, 0)
    assert rows[("me", 101, "ANY")][2:4] == (35000, 10)  # points summed, highest level kept
    assert rows[("me", 55, "ANY")][0] == 0 and rows[("me", 55, "ANY")][4] > -0.02  # mastery-only champ
    assert rows[("duo", 102, "JUNGLE")][:2] == (2, 2)
    assert not any(o == "duo" and c == 101 for o, c, _ in rows)  # no cross-owner leakage
    assert len({c for o, c, _ in rows}) == 4  # only own/duo champions (101, 109, 55, 102)
    # per-game rows for duo stats: one per (match, owner), SR only, own/duo only
    assert [(m, o) for m, o, *_ in games] == [("EUW1_123", "duo"), ("EUW1_123", "me"),
                                             ("EUW1_124", "duo"), ("EUW1_124", "me")]
    assert {c for _, _, c, _, _ in games} <= {101, 109, 102}
    # lane opponent's champion only; kills from the timeline (duo JUNGLE 102 killed red JUNGLE 107 twice)
    assert ("EUW1_123", "duo", 107, None, 2, 0) in lane
    assert ("EUW1_124", "duo", 107, None, None, None) in lane  # no timeline
    assert {o for _, _, o, *_ in lane} <= {107, 104, 106, 109, 101}


def test_pool_covers_bad_matchups():
    """A beats B, C beats A, B beats C (rock-paper-scissors) + a weak D. Best pool of 2 must
    include a champion that answers whatever the first pick loses to."""
    from smartlol_plant.stats import pool

    b = sqlite3.connect(":memory:")
    b.execute("CREATE TABLE champ_role (champion_id, role, strength, pick_rate, games)")
    b.execute("CREATE TABLE counter (champion_id, role, enemy_id, enemy_role, delta)")
    b.executemany("INSERT INTO champ_role VALUES (?, 'TOP', ?, ?, 1000)",
                  [(1, 0.05, 0.3), (2, 0.0, 0.3), (3, 0.0, 0.3), (4, -0.3, 0.1)])
    beats = {(1, 2), (3, 1), (2, 3)}
    b.executemany("INSERT INTO counter VALUES (?, 'TOP', ?, 'TOP', ?)",
                  [(a, e, 0.4 if (a, e) in beats else -0.4 if (e, a) in beats else 0.0)
                   for a in range(1, 5) for e in range(1, 5) if a != e])
    rows = [("me", c, "TOP", 20, 10, 5, 3, 0, 50000, 7, 0.0) for c in (1, 2, 3, 4)]
    out = pool.build(b, rows)
    picks = [r[3] for r in out if r[0] == "me" and r[1] == "TOP"]
    assert picks[0] == 1  # strongest blind pick first
    assert picks[1] == 2  # 1 loses to enemy 3; champion 2 beats 3
    assert 4 not in picks[:2]
    assert all(r[4] == "played" for r in out)


def _mini_bundle(path, strength, keystone):
    db = sqlite3.connect(path)
    db.execute("CREATE TABLE champ_role (champion_id, role, strength, games)")
    db.execute("CREATE TABLE loadout (champion_id, role, kind, option, wpa, games)")
    db.execute("INSERT INTO champ_role VALUES (101, 'TOP', ?, 5000)", (strength,))
    db.execute("INSERT INTO loadout VALUES (101, 'TOP', 'keystone', ?, 0.02, 900)", (keystone,))
    db.execute("INSERT INTO loadout VALUES (101, 'TOP', 'keystone', '9999', 0.00, 900)")
    db.commit()
    return db


def test_patch_alerts(tmp_path):
    from smartlol_plant.stats import alerts

    for p in ("16.22", "16.23", "16.9"):
        (tmp_path / f"{p}.sqlite").touch()
    assert alerts.previous_bundle(tmp_path, "16.23").stem == "16.22"
    assert alerts.previous_bundle(tmp_path, "16.9") is None
    old = _mini_bundle(tmp_path / "a.sqlite", 0.00, "8010")
    new = _mini_bundle(tmp_path / "b.sqlite", 0.10, "8128")
    rows = [("me", 101, "TOP", 30, 15, 5, 3, 0, 0, 0, 0.0), ("duo", 101, "TOP", 1, 1, 0, 0, 0, 0, 0, -0.1)]
    out = alerts.build(new, old, rows)
    assert ("me", 101, "TOP", "strength") in {r[:4] for r in out}
    assert ("me", 101, "TOP", "best_keystone", "8010", "8128", None, 5000) in out
    assert not any(r[0] == "duo" for r in out)  # duo has too few games on it


def test_mastery_outage_keeps_the_profile_going(tmp_path, monkeypatch):
    from smartlol_plant.riot.client import KeyInvalidError

    cache = tmp_path / "mastery.json"
    state = State(tmp_path / "s.sqlite")
    state.upsert_own("p", "Me#EUW", "euw1")

    class Client:
        error: Exception | None = None

        async def champion_masteries(self, platform, puuid):
            if self.error:
                raise self.error
            return [{"championId": 7, "championPoints": 1200, "championLevel": 5}]

    client = Client()
    get = lambda: asyncio.run(profile.cached_mastery(client, state, cache))  # noqa: E731
    client.error = KeyInvalidError("expired")
    assert get() == {}  # no key and no cache: a profile without mastery
    client.error = None
    assert get() == {"me": {7: (1200, 5)}}
    monkeypatch.setattr(profile, "MASTERY_MAX_AGE_S", 0)
    client.error = httpx.ConnectError("down")
    assert get() == {"me": {7: (1200, 5)}}  # the last known
    cache.write_text('{"ts": 1, "da')  # killed while writing
    client.error = None
    assert get() == {"me": {7: (1200, 5)}}


def test_mastery_skips_puuids_from_another_key(tmp_path, monkeypatch):
    """A PUUID saved under an older API key must not stop the profile export (it did from 12 Dec)."""
    from smartlol_plant.riot.client import ForeignIdError

    state = State(tmp_path / "s.sqlite")
    state.upsert_own("old-key-puuid", "Me#EUW", "euw1")
    state.upsert_own("good-puuid", "Me#EUW", "euw1")

    class FakeClient:
        async def champion_masteries(self, platform, puuid):
            if puuid == "old-key-puuid":
                raise ForeignIdError("/lol/champion-mastery/v4/champion-masteries/by-puuid/x")
            return [{"championId": 7, "championPoints": 1200, "championLevel": 5}]

    monkeypatch.setattr(profile, "MASTERY_SPACING_S", 0)
    out = asyncio.run(profile.fetch_mastery(FakeClient(), state))
    assert out["me"] == {7: (1200, 5)}
