"""Parquet compaction and patch retention."""

from __future__ import annotations

import logging
import shutil
import time
import uuid
from pathlib import Path

import pyarrow.parquet as pq

from .riot.routing import patch_key
from .store.datalock import changing
from .store.state import State

log = logging.getLogger(__name__)

SMALL_FILE = 64 * 1024**2
TARGET_FILE = 384 * 1024**2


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


def _merge(part_dir: Path, files: list[Path]) -> int:
    stamp = f"{int(time.time())}-{uuid.uuid4().hex[:8]}"
    tmp = part_dir / f".part-{stamp}-c.parquet.tmp"
    schema = pq.read_schema(files[0])
    with pq.ParquetWriter(tmp, schema, compression="zstd") as writer:
        for f in files:
            writer.write_table(pq.read_table(f, schema=schema))
    tmp.replace(part_dir / f"part-{stamp}-c.parquet")
    for f in files:
        f.unlink()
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
    """Delete raw + Parquet data of all but the newest ``keep`` patches."""
    patches = sorted(known_patches(data_dir, state), key=patch_key, reverse=True)
    keep_set, drop = set(patches[:keep]), patches[keep:]
    for patch in drop:
        with changing(lock):
            shutil.rmtree(data_dir / "raw" / patch, ignore_errors=True)
            for d in (data_dir / "parquet").glob(f"*/patch={patch}"):
                shutil.rmtree(d, ignore_errors=True)
        log.info("gc: removed patch %s", patch)
    if keep_set:
        state.prune_seen(keep_set)
    return drop
