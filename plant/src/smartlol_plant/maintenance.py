"""Parquet compaction and patch retention."""

from __future__ import annotations

import json
import logging
import shutil
import time
import uuid
from pathlib import Path

import pyarrow as pa
import pyarrow.dataset as ds
import pyarrow.parquet as pq

from .riot.routing import patch_key
from .store.datalock import changing
from .store.extract import SCHEMAS
from .store.state import State

log = logging.getLogger(__name__)

SMALL_FILE = 64 * 1024**2
TARGET_FILE = 384 * 1024**2
BATCH_ROWS = 200_000


def compact(data_dir: Path, lock: Path, min_age_s: float = 3600) -> int:
    """Merge small part files per partition into larger ones. Returns files merged away.

    Locks per merge, so a stats job never waits long; raises DataInUseError once one is reading.
    """
    merged = 0
    root = data_dir / "parquet"
    if not root.exists():
        return 0
    cutoff = time.time() - min_age_s
    for part_dir in sorted(p for p in root.glob("*/patch=*/region=*") if p.is_dir()):
        # Left behind by a merge or flush that was killed; a recent .tmp is one being written now.
        notes = list(part_dir.glob(".merge-*.json"))
        stale = [t for t in part_dir.glob(".part-*.tmp") if t.stat().st_mtime < cutoff]
        if notes or stale:
            with changing(lock):
                _finish(part_dir, notes, stale)
        files = sorted(f for f in part_dir.glob("part-*.parquet")
                       if f.stat().st_size < SMALL_FILE and f.stat().st_mtime < cutoff)
        group: list[Path] = []
        size = 0
        for f in files + [None]:  # sentinel flushes the last group
            if f is not None:
                group.append(f)
                size += f.stat().st_size
            if group and (f is None or size >= TARGET_FILE):
                if len(group) > 1:
                    with changing(lock):
                        merged += _merge(part_dir, group)
                group, size = [], 0
    return merged


def _finish(part_dir: Path, notes: list[Path], stale: list[Path]) -> None:
    """With the merged file in place, its sources still have to go (every game in them would count
    twice); without it, only the leftovers do."""
    for note in notes:
        info = json.loads(note.read_text(encoding="utf-8"))
        if (part_dir / info["merged"]).exists():
            for name in info["files"]:
                (part_dir / name).unlink(missing_ok=True)
        note.unlink()
    for tmp in stale:
        tmp.unlink(missing_ok=True)


def _merge(part_dir: Path, files: list[Path]) -> int:
    stamp = f"{int(time.time())}-{uuid.uuid4().hex[:8]}"
    merged = f"part-{stamp}-c.parquet"
    tmp = part_dir / f".{merged}.tmp"
    # The current columns, not those of the oldest file: that would drop columns added since. In
    # batches, because one events file can take most of the crawler's memory when read whole.
    schema = SCHEMAS[part_dir.parent.parent.name]
    with pq.ParquetWriter(tmp, schema, compression="zstd") as writer:
        for f in files:
            scan = ds.dataset(str(f), schema=schema, format="parquet").scanner(
                batch_size=BATCH_ROWS, batch_readahead=1, fragment_readahead=1)
            table: list[pa.RecordBatch] = []
            rows = 0
            for batch in scan.to_batches():
                table.append(batch)
                rows += batch.num_rows
                if rows >= BATCH_ROWS:
                    writer.write_table(pa.Table.from_batches(table, schema))
                    table, rows = [], 0
            if table:
                writer.write_table(pa.Table.from_batches(table, schema))
    note = part_dir / f".merge-{stamp}.json"
    note.write_text(json.dumps({"merged": merged, "files": [f.name for f in files]}), encoding="utf-8")
    tmp.replace(part_dir / merged)
    for f in files:
        f.unlink()
    note.unlink()
    log.info("compacted %d files in %s", len(files), part_dir)
    return len(files) - 1


def known_patches(data_dir: Path, state: State) -> set[str]:
    patches = {p for p, _, _ in state.patches()}
    raw = data_dir / "raw"
    if raw.exists():
        patches |= {p.name for p in raw.iterdir() if p.is_dir()}
    for d in (data_dir / "parquet").glob("*/patch=*"):
        patches.add(d.name.removeprefix("patch="))
    return patches


def gc(data_dir: Path, state: State, keep: int, lock: Path) -> list[str]:
    """Delete raw + Parquet data of all but the newest ``keep`` patches, and forget their matches."""
    drop = gc_files(data_dir, known_patches(data_dir, state), keep, lock)
    for patch in drop:
        while state.prune_seen(patch):
            pass
    return drop


def gc_files(data_dir: Path, patches: set[str], keep: int, lock: Path) -> list[str]:
    """The files only, without the crawl state: safe to run next to the crawler."""
    drop = sorted(patches, key=patch_key, reverse=True)[keep:]
    for patch in drop:
        if not (data_dir / "raw" / patch).exists() and not any((data_dir / "parquet").glob(f"*/patch={patch}")):
            continue  # done before
        with changing(lock):
            shutil.rmtree(data_dir / "raw" / patch, ignore_errors=True)
            for d in (data_dir / "parquet").glob(f"*/patch={patch}"):
                shutil.rmtree(d, ignore_errors=True)
        log.info("gc: removed patch %s", patch)
    return drop
