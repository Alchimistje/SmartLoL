"""Batched writes: raw JSON as hourly zstd files plus Parquet partitions, committed together."""

from __future__ import annotations

import json
import time
import uuid
from collections import defaultdict
from pathlib import Path

import pyarrow as pa
import pyarrow.parquet as pq
import zstandard as zstd

from .extract import SCHEMAS, TABLES
from .state import State


class Batch:
    """Collects fetched matches for one region and flushes them as a unit.

    Raw JSON goes to ``raw/{patch}/{region}/{kind}-YYYYMMDDHH.jsonl.zst``: each flush appends one
    complete zstd frame, so files stay readable even if the process dies mid-hour. Parquet files are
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
        self.raw: dict[tuple[str, str], list[str]] = defaultdict(list)  # (patch, kind) -> json lines
        self.rows: dict[tuple[str, str], list[dict]] = defaultdict(list)  # (patch, table) -> rows
        self.seen: list[tuple[str, str, str | None, str]] = []
        self.count = 0
        self.started = time.monotonic()

    def add(self, match: dict, timeline: dict | None, rows: dict[str, list[dict]], patch: str) -> None:
        self.raw[(patch, "matches")].append(json.dumps(match, separators=(",", ":")))
        if timeline is not None:
            self.raw[(patch, "timelines")].append(json.dumps(timeline, separators=(",", ":")))
        for table, table_rows in rows.items():
            self.rows[(patch, table)].extend(table_rows)
        self.seen.append((match["metadata"]["matchId"], self.region, None if self.permanent else patch,
                          "own" if self.permanent else "done"))
        self.count += 1

    def add_skipped(self, match_id: str, status: str, patch: str | None = None) -> None:
        self.seen.append((match_id, self.region, patch, status))

    def due(self) -> bool:
        return self.count >= self.max_size or (
            bool(self.seen) and time.monotonic() - self.started >= self.max_age_s)

    def flush(self) -> int:
        if not self.seen:
            return 0
        hour = time.strftime("%Y%m%d%H", time.gmtime())
        cctx = zstd.ZstdCompressor(level=6)
        for (patch, kind), lines in self.raw.items():
            path = self.data_dir / "raw" / patch / self.region / f"{kind}-{hour}.jsonl.zst"
            path.parent.mkdir(parents=True, exist_ok=True)
            with open(path, "ab") as f:
                f.write(cctx.compress(("\n".join(lines) + "\n").encode()))
        stamp = f"{int(time.time())}-{uuid.uuid4().hex[:8]}"
        for (patch, table), rows in self.rows.items():
            if not rows:
                continue
            part_dir = self.data_dir / "parquet" / table / f"patch={patch}" / f"region={self.region}"
            part_dir.mkdir(parents=True, exist_ok=True)
            tbl = pa.Table.from_pylist(rows, schema=SCHEMAS[table])
            tmp = part_dir / f".part-{stamp}.parquet.tmp"
            pq.write_table(tbl, tmp, compression="zstd")
            tmp.replace(part_dir / f"part-{stamp}.parquet")
        self.state.mark_seen(self.seen)
        n = self.count
        self._reset()
        return n


__all__ = ["Batch", "TABLES"]
