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


def test_gc_keeps_newest_patches(tmp_path):
    state = State(tmp_path / "s.sqlite")
    for patch in ["16.21", "16.22", "16.23", "16.3"]:
        (tmp_path / "raw" / patch).mkdir(parents=True)
        (tmp_path / "parquet/matches" / f"patch={patch}").mkdir(parents=True)
    state.mark_seen([("EUW1_1", "europe", "16.3", "done"), ("EUW1_2", "europe", "16.23", "done")])
    assert gc(tmp_path, state, keep=3, lock=tmp_path / "data.lock") == ["16.3"]
    assert sorted(p.name for p in (tmp_path / "raw").iterdir()) == ["16.21", "16.22", "16.23"]
    assert state.unseen(["EUW1_1", "EUW1_2"]) == ["EUW1_1"]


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
