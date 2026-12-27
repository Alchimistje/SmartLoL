import multiprocessing
import os
import time

import duckdb
import pyarrow as pa
import pyarrow.parquet as pq
import pytest
import zstandard as zstd

from smartlol_plant.maintenance import compact, gc
from smartlol_plant.store.datalock import DataInUseError, changing, reading
from smartlol_plant.store.extract import SCHEMAS, extract_match
from smartlol_plant.store.state import State
from smartlol_plant.store.writer import Batch


def test_extract_rows(match, timeline):
    rows = extract_match(match, timeline, hash_puuid=lambda p: "h" + p, ranks={"puuid-1": 20, "puuid-2": 22},
                         own_puuids={"puuid-3"})
    m = rows["matches"][0]
    assert (m["patch"], m["platform"], m["region"], m["winner_team"]) == ("16.23", "euw1", "europe", 100)
    assert m["rank_avg"] == 21 and m["rank_known"] == 2 and m["own"] and m["has_timeline"]
    p1 = rows["participants"][0]
    assert p1["puuid_hash"] == "hpuuid-1" and p1["rank"] == 20 and p1["cs"] == 160
    assert p1["rune_keystone"] == 8112 and p1["rune_primary"] == [8139, 8138, 8135]
    assert p1["rune_sub"] == [8304, 8347] and p1["rune_shards"] == [5008, 5008, 5011]
    assert len(rows["participants"]) == 10
    assert [b["champion_id"] for b in rows["bans"]] == [1, 2]  # -1 (no ban) dropped
    assert len(rows["frames"]) == 30
    kill = next(e for e in rows["events"] if e["type"] == "CHAMPION_KILL")
    assert kill["killer_id"] == 2 and kill["assists"] == [1, 3] and kill["participant_id"] == 2
    for table, table_rows in rows.items():  # rows must fit the declared schemas
        pa.Table.from_pylist(table_rows, schema=SCHEMAS[table])


def test_extract_without_timeline(match):
    rows = extract_match(match, None, hash_puuid=str, ranks={})
    assert rows["frames"] == [] and rows["matches"][0]["rank_avg"] is None


def test_batch_flush_writes_raw_parquet_and_state(tmp_path, match, timeline):
    state = State(tmp_path / "s.sqlite")
    batch = Batch(tmp_path / "data", "europe", state, max_size=1, max_age_s=999)
    rows = extract_match(match, timeline, hash_puuid=state.hash_puuid, ranks={})
    batch.add(match, timeline, rows, "16.23")
    batch.add_skipped("EUW1_404", "missing")
    assert batch.due()
    assert batch.flush() == 1
    assert state.unseen(["EUW1_123", "EUW1_404", "EUW1_new"]) == ["EUW1_new"]

    raw = list((tmp_path / "data/raw/16.23/europe").glob("*.jsonl.zst"))
    assert {p.name.split("-")[0] for p in raw} == {"matches", "timelines"}
    text = zstd.ZstdDecompressor().decompressobj().decompress(
        next(p for p in raw if p.name.startswith("matches")).read_bytes())
    assert b"EUW1_123" in text

    glob = str(tmp_path / "data/parquet/participants/**/*.parquet").replace("\\", "/")
    sql = f"select count(*), any_value(patch) from read_parquet('{glob}', hive_partitioning=1)"
    n, patch = duckdb.sql(sql).fetchall()[0]
    assert (n, patch) == (10, "16.23")


def test_raw_files_name_nobody(tmp_path, match, timeline):
    state = State(tmp_path / "s.sqlite")
    ids = [p["puuid"] for p in match["info"]["participants"]]
    match["metadata"]["participants"] = timeline["metadata"]["participants"] = ids
    timeline["info"]["participants"] = [{"participantId": i + 1, "puuid": p} for i, p in enumerate(ids)]
    for p in match["info"]["participants"]:
        p |= {"riotIdGameName": "Secret", "riotIdTagline": "TAG", "summonerName": "Secret", "summonerId": "Secret"}
    batch = Batch(tmp_path / "data", "europe", state, max_size=1, max_age_s=999)
    batch.add(match, timeline, extract_match(match, timeline, hash_puuid=state.hash_puuid, ranks={}), "16.23")
    batch.flush()
    files = list((tmp_path / "data/raw").rglob("*.zst"))
    assert len(files) == 2
    for f in files:
        text = zstd.ZstdDecompressor().decompressobj().decompress(f.read_bytes()).decode()
        assert "Secret" not in text and '"puuid-' not in text
        assert state.hash_puuid("puuid-1") in text  # still tells the players of a game apart
    assert match["info"]["participants"][0]["puuid"] == "puuid-1"  # the caller's copy is untouched


def test_own_games_are_fetched_into_the_own_store(tmp_path):
    state = State(tmp_path / "s.sqlite")
    state.mark_seen([("EUW1_1", "europe", "16.23", "done"), ("EUW1_2", "europe", None, "own"),
                     ("EUW1_3", "europe", None, "missing")])
    ids = ["EUW1_1", "EUW1_2", "EUW1_3", "EUW1_4", "EUW1_4"]
    assert state.unseen(ids) == ["EUW1_4"]
    assert state.unseen(ids, own=True) == ["EUW1_1", "EUW1_4"]  # the general store forgets old patches


def test_removed_accounts_stop_counting(tmp_path):
    state = State(tmp_path / "s.sqlite")
    state.upsert_own("me-old", "Me#EUW", "euw1")
    state.retire_own("me-old")
    state.upsert_own("me", "Me#EUW", "euw1")
    state.upsert_own("renamed", "OldName#EUW", "euw1")
    state.upsert_own("ex-old", "Ex#EUW", "euw1", owner="duo")
    state.retire_own("ex-old")
    state.upsert_own("ex", "Ex#EUW", "euw1", owner="duo")
    # Settings hold Me (found) and OldName (Riot no longer knows it); Ex is gone.
    assert state.remove_own_except({"me"}, {"me#euw", "oldname#euw"}) == ["Ex#EUW"]
    assert state.own_puuids("me") == {"me", "me-old", "renamed"} and state.own_puuids("duo") == set()
    assert set(state.own_hashes().values()) == {"me"}
    assert state.remove_own_except({"me"}, {"me#euw", "oldname#euw"}) == []
    state.upsert_own("ex", "Ex#EUW", "euw1", owner="duo")  # added again
    assert state.own_puuids("duo") == {"ex"}


def _plant(tmp_path, monkeypatch, handler):
    import httpx

    from smartlol_plant.config import Settings
    from smartlol_plant.riot.client import RiotClient
    from smartlol_plant.runner import Plant

    key = tmp_path / "key"
    key.write_text("k")
    plant = Plant(Settings(data_dir=tmp_path / "data", state_dir=tmp_path / "state", key_file=key, _env_file=None,
                           own_accounts=[], duo_accounts=[]))
    http = httpx.AsyncClient(transport=httpx.MockTransport(handler))
    plant.client = RiotClient(lambda: "k", max_retries=0, http=http)
    f = plant.s.accounts_file
    f.parent.mkdir(parents=True)
    f.write_text('{"me": ["Me#EUW@euw1"], "duo": ["Duo#EUW@euw1"]}')
    return plant


def test_account_lookup_is_tried_again_after_an_outage(tmp_path, monkeypatch):
    import asyncio

    import httpx

    down = True

    def handler(request):
        if down:
            return httpx.Response(503)
        name = request.url.path.split("/")[-2]
        return httpx.Response(200, json={"puuid": f"p-{name}", "gameName": name, "tagLine": "EUW"})

    plant = _plant(tmp_path, monkeypatch, handler)
    plant.state.upsert_own("p-Gone", "Gone#EUW", "euw1", owner="duo")
    asyncio.run(plant._resolve_own_accounts())  # does not raise: the plant keeps running
    assert plant._resolve_pending and plant.state.own_puuids("me") == set()
    assert plant.state.own_puuids("duo") == {"p-Gone"}  # an outage removes nobody
    down = False
    asyncio.run(plant._stats_loop())
    assert not plant._resolve_pending
    assert plant.state.own_puuids("me") == {"p-Me"} and plant.state.own_puuids("duo") == {"p-Duo"}


def test_a_flush_while_fetching_does_not_store_a_game_twice(tmp_path, match):
    import asyncio

    from smartlol_plant.config import Settings
    from smartlol_plant.crawl.worker import RegionWorker

    state = State(tmp_path / "s.sqlite")

    class FakeClient:
        fetched = 0

        async def match_ids(self, region, puuid, **kw):
            return ["EUW1_123", "EUW1_9"] if kw.get("queue") == 420 else []

        async def match(self, region, match_id):
            FakeClient.fetched += 1
            worker.flush()  # the stats loop, while we wait for Riot
            return match if match_id == "EUW1_123" else {"info": {"gameVersion": "", "participants": []}}

        async def timeline(self, region, match_id):
            return None

    worker = RegionWorker(Settings(data_dir=tmp_path / "data", state_dir=tmp_path, _env_file=None), FakeClient(), state,
                          "europe")
    assert asyncio.run(worker.crawl_player("puuid-1", own=True)) == 1  # the aborted game has nothing to store
    asyncio.run(worker.crawl_player("puuid-2", own=True))  # my duo, same games
    assert FakeClient.fetched == 2
    worker.flush()
    assert state.unseen(["EUW1_123", "EUW1_9"], own=True) == []


def test_permanent_batch_survives_gc(tmp_path, match):
    state = State(tmp_path / "s.sqlite")
    data = tmp_path / "data"
    own = Batch(data / "own", "europe", state, max_size=1, max_age_s=999, permanent=True)
    match["info"]["gameVersion"] = "14.1.1"  # an old patch
    own.add(match, None, extract_match(match, None, hash_puuid=str, ranks={}), "14.1")
    own.flush()
    for p in ["16.21", "16.22", "16.23"]:
        (data / "raw" / p).mkdir(parents=True)
    assert gc(data, state, keep=3, lock=tmp_path / "data.lock") == []
    assert list((data / "own/parquet/matches").glob("patch=14.1/*/*.parquet"))
    assert state.unseen(["EUW1_123"]) == []


def test_own_and_duo_accounts(tmp_path):
    state = State(tmp_path / "s.sqlite")
    state.upsert_own("p-me", "Me#EUW", "euw1")
    state.upsert_own("p-duo", "Duo#EUW", "euw1", owner="duo")
    assert state.own_puuids("me") == {"p-me"}
    assert state.own_puuids("duo") == {"p-duo"}
    assert set(state.own_due(["euw1"], 3600)) == {"p-me", "p-duo"}
    state.mark_own_crawled("p-me")
    assert state.own_due(["euw1"], 3600) == ["p-duo"]


def test_puuid_hash_is_stable_and_salted(tmp_path):
    s1 = State(tmp_path / "a.sqlite")
    assert s1.hash_puuid("x") == s1.hash_puuid("x")
    assert s1.hash_puuid("x") != State(tmp_path / "b.sqlite").hash_puuid("x")


def _small_files(root):
    part = root / "parquet/bans/patch=16.23/region=europe"
    part.mkdir(parents=True)
    old = time.time() - 7200
    for i in range(3):
        f = part / f"part-{i}.parquet"
        pq.write_table(pa.Table.from_pylist(
            [{"match_id": f"m{i}", "patch": "16.23", "team": 100, "pick_turn": 1, "champion_id": i}],
            schema=SCHEMAS["bans"]), f)
        os.utime(f, (old, old))
    return part


def test_compact_merges_old_small_files(tmp_path):
    part = _small_files(tmp_path)
    assert compact(tmp_path, tmp_path / "data.lock") == 2
    files = list(part.glob("part-*.parquet"))
    assert len(files) == 1 and pq.read_table(files[0]).num_rows == 3


def test_compact_keeps_new_columns_and_finishes_a_killed_merge(tmp_path, monkeypatch):
    from smartlol_plant import maintenance

    part = _small_files(tmp_path)
    old = time.time() - 7200
    f = part / "part-0.parquet"  # from before pick_turn was stored
    pq.write_table(pq.read_table(f).drop(["pick_turn"]), f)
    os.utime(f, (old, old))

    def killed(self, *a, **k):
        raise KeyboardInterrupt

    with monkeypatch.context() as m:  # killed right after the merged file is in place
        m.setattr(maintenance.Path, "unlink", killed)
        with pytest.raises(KeyboardInterrupt):
            compact(tmp_path, tmp_path / "data.lock")
    assert len(list(part.glob("part-*.parquet"))) == 4  # every game twice
    stale = part / ".part-1.parquet.tmp"
    stale.write_bytes(b"half")
    os.utime(stale, (old, old))
    compact(tmp_path, tmp_path / "data.lock")
    files = list(part.iterdir())
    assert len(files) == 1, files
    assert sorted(pq.read_table(files[0])["pick_turn"].to_pylist(), key=str) == [1, 1, None]


def _read_until_killed(lock, ready):
    with reading(lock):
        ready.set()
        time.sleep(60)


def test_cleanup_waits_for_a_reader_in_another_process(tmp_path):
    part, lock = _small_files(tmp_path), tmp_path / "data.lock"
    state = State(tmp_path / "s.sqlite")
    for patch in ["16.21", "16.22"]:
        (tmp_path / "raw" / patch).mkdir(parents=True)
    ctx = multiprocessing.get_context("spawn")
    ready = ctx.Event()
    p = ctx.Process(target=_read_until_killed, args=(lock, ready), daemon=True)
    p.start()
    try:
        assert ready.wait(30)
        with pytest.raises(DataInUseError):
            compact(tmp_path, lock)
        with pytest.raises(DataInUseError):
            gc(tmp_path, state, keep=1, lock=lock)
        assert len(list(part.glob("*"))) == 3 and (tmp_path / "raw/16.21").exists()
        with reading(lock, wait_s=0):  # readers don't block each other
            pass
    finally:
        p.kill()  # like an OOM kill: the lock must not stay behind
        p.join()
    assert compact(tmp_path, lock) == 2


def test_reader_waits_for_a_running_merge(tmp_path, caplog):
    lock = tmp_path / "data.lock"
    with changing(lock), reading(lock, wait_s=0.2):
        assert "reading anyway" in caplog.text
    caplog.clear()
    with reading(lock, wait_s=0):
        assert not caplog.text


def _fail():
    raise SystemExit(3)


def test_job_reports_a_failed_process():
    from smartlol_plant.cli import _job

    _job(time.sleep, 0)
    with pytest.raises(RuntimeError, match="exit code 3"):
        _job(_fail)


def test_scheduled_jobs_run_side_by_side():
    from smartlol_plant.cli import Job

    slow, quick, bad = Job("a", time.sleep, (30,), 3600), Job("b", time.sleep, (0,), 60), Job("c", _fail, (), 3600)
    try:
        for _ in range(300):
            for j in (slow, quick, bad):
                j.poll()
            if quick.due and bad.due:
                break
            time.sleep(0.1)
        assert slow.process is not None  # still running, and the others did not wait for it
        assert 50 < quick.due - time.time() <= 60
        assert 800 < bad.due - time.time() <= 900  # a failure is tried again sooner
    finally:
        slow.process.kill()


def test_a_restart_keeps_the_build_rhythm(tmp_path):
    import json
    import sqlite3

    from smartlol_plant.cli import _next_build
    from smartlol_plant.config import Settings
    from smartlol_plant.stats.bundle import SCHEMA_VERSION

    s = Settings(data_dir=tmp_path / "data", state_dir=tmp_path / "state", _env_file=None)
    out = s.data_dir / "bundles"
    out.mkdir(parents=True)
    assert _next_build(s, None, 100) == 0  # nothing yet: build now
    state = State(s.db_path)
    state.add_patch("16.23", "16.23.1", 1)
    db = sqlite3.connect(out / "16.23.sqlite")
    db.execute("CREATE TABLE meta (key TEXT, value TEXT)")
    db.execute("INSERT INTO meta VALUES ('schema_version', ?)", (str(SCHEMA_VERSION),))
    db.commit()
    (out / "latest.json").write_text(json.dumps({"patch": "16.23", "file": "16.23.sqlite", "built_ts": 1000}))
    assert _next_build(s, None, 100) == 1100
    db.execute("UPDATE meta SET value='1'")
    db.commit()
    db.close()
    assert _next_build(s, None, 100) == 0  # built by an older version
    state.add_patch("16.24", "16.24.1", 2)
    assert _next_build(s, None, 100) == 0  # a new patch


def test_gc_keeps_newest_patches(tmp_path):
    state = State(tmp_path / "s.sqlite")
    for patch in ["16.21", "16.22", "16.23", "16.3"]:
        (tmp_path / "raw" / patch).mkdir(parents=True)
        (tmp_path / "parquet/matches" / f"patch={patch}").mkdir(parents=True)
    state.mark_seen([("EUW1_1", "europe", "16.3", "done"), ("EUW1_2", "europe", "16.23", "done")])
    assert gc(tmp_path, state, keep=3, lock=tmp_path / "data.lock") == ["16.3"]
    assert sorted(p.name for p in (tmp_path / "raw").iterdir()) == ["16.21", "16.22", "16.23"]
    assert state.unseen(["EUW1_1", "EUW1_2"]) == ["EUW1_1"]


def test_a_season_reset_does_not_lower_stored_ranks(tmp_path):
    state = State(tmp_path / "s.sqlite")
    state.upsert_players([("master", "euw1", "APEX", 28, 50), ("plat", "euw1", "PLATINUM", 19, 0)])

    def row(p):
        return state.db.execute("SELECT tier_group, rank, lp FROM players WHERE puuid=?", (p,)).fetchone()

    # Climbing back through Gold: still a Master. A normal demotion and new players count as usual.
    state.upsert_players([("master", "euw1", "GOLD", 12, 0), ("plat", "euw1", "PLATINUM", 17, 30),
                          ("new", "euw1", "GOLD", 13, 0)])
    assert row("master") == ("APEX", 28, 50)
    assert row("plat") == ("PLATINUM", 17, 30)
    assert row("new") == ("GOLD", 13, 0)
    assert state.ranks_kept == 1
    assert state.ranks_of(["master", "new"]) == {"master": 28, "new": 13}
    # Nearly back: the ladder counts again, and so does any climb.
    state.upsert_players([("master", "euw1", "DIAMOND", 26, 10), ("new", "euw1", "EMERALD", 21, 5)])
    assert (row("master")[1], row("new")[1]) == (26, 21)
    # Not confirmed for months: the lower rank is the real one.
    state.db.execute("UPDATE players SET snapshot_ts = snapshot_ts - 121 * 86400 WHERE puuid='master'")
    state.upsert_players([("master", "euw1", "GOLD", 12, 0)])
    assert row("master") == ("GOLD", 12, 0)


def test_foreign_puuids_are_dropped_or_retired(tmp_path):
    state = State(tmp_path / "s.sqlite")
    state.upsert_players([("old-1", "euw1", "gold", 20, 0), ("kr-1", "kr", "gold", 20, 0)])
    state.finish_ladder("euw1", 1)
    state.reset_players()
    assert state.db.execute("SELECT count(*) FROM players").fetchone() == (0,)
    assert state.ladder_age_hours("euw1") == float("inf")  # due again
    state.upsert_players([("new-1", "euw1", "gold", 20, 0)])  # table is usable again
    assert state.db.execute("SELECT puuid FROM players").fetchall() == [("new-1",)]

    state.upsert_own("me-old", "Me#EUW", "euw1")
    state.retire_own("me-old")
    state.upsert_own("me-new", "Me#EUW", "euw1")
    assert state.own_due(["euw1"], 60) == ["me-new"]
    assert state.own_puuids() == {"me-old", "me-new"}  # old one still marks older stored games as ours
    state.upsert_own("me-old", "Me#EUW", "euw1")  # valid again (e.g. key switched back)
    assert set(state.own_due(["euw1"], 60)) == {"me-old", "me-new"}


def test_client_raises_foreign_id_on_decrypt_error():
    import asyncio

    import httpx

    from smartlol_plant.riot.client import ForeignIdError, RiotClient

    def handler(request):
        if "by-puuid" in request.url.path:
            return httpx.Response(400, json={"status": {"message": "Bad Request - Exception decrypting x"}})
        return httpx.Response(400, json={"status": {"message": "Bad Request"}})

    async def run():
        client = RiotClient(lambda: "k", http=httpx.AsyncClient(transport=httpx.MockTransport(handler)))
        with pytest.raises(ForeignIdError):
            await client.get("europe", "/lol/match/v5/matches/by-puuid/x/ids", "ids")
        with pytest.raises(httpx.HTTPStatusError):
            await client.get("europe", "/lol/other", "other")
        await client.aclose()

    asyncio.run(run())
