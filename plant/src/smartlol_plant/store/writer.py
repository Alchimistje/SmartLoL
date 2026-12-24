"""Batched writes: raw JSON as hourly zstd files plus Parquet partitions, committed together."""

from __future__ import annotations

import json
import time
import uuid
from collections import defaultdict
from collections.abc import Callable
from pathlib import Path

import pyarrow as pa
import pyarrow.parquet as pq
import zstandard as zstd

from .extract import SCHEMAS, TABLES
from .state import State

NAMES = ("riotIdGameName", "riotIdName", "riotIdTagline", "summonerName", "summonerId")


def scrub(doc: dict, hash_puuid: Callable[[str], str]) -> dict:
    """A match or timeline without who played: names out, PUUIDs hashed as in the Parquet tables (raw
    PUUIDs live in the state database only). The input is left alone."""
    doc = {**doc, "metadata": {**doc.get("metadata", {})}, "info": {**doc.get("info", {})}}
    if ids := doc["metadata"].get("participants"):
        doc["metadata"]["participants"] = [hash_puuid(p) for p in ids]
    if people := doc["info"].get("participants"):
        doc["info"]["participants"] = [
            {k: hash_puuid(v) if k == "puuid" and v else v for k, v in p.items() if k not in NAMES} for p in people]
    return doc


class Batch:
    """Collects fetched matches for one region and flushes them as a unit.

    Raw JSON goes to ``raw/{patch}/{region}/{kind}-YYYYMMDDHH.jsonl.zst`` as one complete zstd frame
    per match (concatenated frames are a valid zstd stream), so files stay readable even if the
    process dies mid-hour.

    Memory: a pending match is held only in compact form (compressed raw JSON + Arrow tables). Keeping
    Python dicts of timeline events for 200 matches x 4 regions used >1 GB and OOM-killed the crawler. Parquet files are
    never appended to; every flush writes new part files that compaction merges later.
    """

    def __init__(self, data_dir: Path, region: str, state: State, *, max_size: int, max_age_s: float,
                 permanent: bool = False):
        self.data_dir = data_dir
        self.region = region
        self.state = state
        # Permanent stores (own/duo history) record seen matches without a patch, so pruning skips them.
        self.permanent = permanent
        self.max_size = max_size
        self.max_age_s = max_age_s
        self._reset()

    def _reset(self) -> None:
        self.raw: dict[tuple[str, str], list[bytes]] = defaultdict(list)  # (patch, kind) -> zstd frames
        self.rows: dict[tuple[str, str], list[pa.Table]] = defaultdict(list)  # (patch, table) -> tables
        self.seen: list[tuple[str, str, str | None, str]] = []
        self.count = 0
        self.started = time.monotonic()

    def add(self, match: dict, timeline: dict | None, rows: dict[str, list[dict]], patch: str) -> None:
        hashed = self.state.hash_puuid
        self.raw[(patch, "matches")].append(self._frame(scrub(match, hashed)))
        if timeline is not None:
            self.raw[(patch, "timelines")].append(self._frame(scrub(timeline, hashed)))
        for table, table_rows in rows.items():
            if table_rows:
                self.rows[(patch, table)].append(pa.Table.from_pylist(table_rows, schema=SCHEMAS[table]))
        self.seen.append((match["metadata"]["matchId"], self.region, None if self.permanent else patch,
                          "own" if self.permanent else "done"))
        self.count += 1

    _cctx = zstd.ZstdCompressor(level=6)

    def _frame(self, obj: dict) -> bytes:
        return self._cctx.compress(json.dumps(obj, separators=(",", ":")).encode() + b"\n")

    def add_skipped(self, match_id: str, status: str, patch: str | None = None) -> None:
        self.seen.append((match_id, self.region, patch, status))

    def due(self) -> bool:
        return self.count >= self.max_size or (
            bool(self.seen) and time.monotonic() - self.started >= self.max_age_s)

    def flush(self) -> int:
        if not self.seen:
            return 0
        hour = time.strftime("%Y%m%d%H", time.gmtime())
        for (patch, kind), frames in self.raw.items():
            path = self.data_dir / "raw" / patch / self.region / f"{kind}-{hour}.jsonl.zst"
            path.parent.mkdir(parents=True, exist_ok=True)
            with open(path, "ab") as f:
                f.writelines(frames)
        stamp = f"{int(time.time())}-{uuid.uuid4().hex[:8]}"
        for (patch, table), tables in self.rows.items():
            if not tables:
                continue
            part_dir = self.data_dir / "parquet" / table / f"patch={patch}" / f"region={self.region}"
            part_dir.mkdir(parents=True, exist_ok=True)
            tbl = pa.concat_tables(tables)
            tmp = part_dir / f".part-{stamp}.parquet.tmp"
            pq.write_table(tbl, tmp, compression="zstd")
            tmp.replace(part_dir / f"part-{stamp}.parquet")
        self.state.mark_seen(self.seen)
        n = self.count
        self._reset()
        return n


__all__ = ["Batch", "TABLES"]
