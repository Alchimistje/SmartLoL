"""Shared/exclusive lock on the Parquet files, across processes and containers.

Stats jobs read the files for up to hours; compaction and gc delete files. Readers hold the lock
shared, maintenance takes it exclusively or gives up. It is a SQLite file lock (nothing is stored in
the file): works on Linux and Windows, and the OS releases it when a process dies.
"""

from __future__ import annotations

import logging
import sqlite3
from collections.abc import Iterator
from contextlib import closing, contextmanager
from pathlib import Path

log = logging.getLogger(__name__)

READ_WAIT_S = 1800.0


class DataInUseError(RuntimeError):
    """A stats job is reading the Parquet files."""


def _open(path: Path, timeout: float) -> sqlite3.Connection:
    path.parent.mkdir(parents=True, exist_ok=True)
    return sqlite3.connect(path, timeout=timeout, isolation_level=None)


def _busy(e: sqlite3.OperationalError) -> bool:
    return (e.sqlite_errorcode & 0xFF) == sqlite3.SQLITE_BUSY


@contextmanager
def reading(path: Path, wait_s: float = READ_WAIT_S) -> Iterator[None]:
    """Keep the Parquet files in place while the block runs. Waits for a running merge."""
    with closing(_open(path, wait_s)) as db:
        try:
            db.execute("BEGIN")
            db.execute("SELECT count(*) FROM sqlite_master").fetchall()  # takes the shared lock
        except sqlite3.OperationalError as e:
            if not _busy(e):
                raise
            log.warning("data lock still busy after %.0fs, reading anyway", wait_s)
        yield


@contextmanager
def changing(path: Path) -> Iterator[None]:
    """Allow deleting Parquet files while the block runs. Raises DataInUseError if a job is reading."""
    with closing(_open(path, 0)) as db:
        try:
            db.execute("BEGIN EXCLUSIVE")
        except sqlite3.OperationalError as e:
            if not _busy(e):
                raise
            raise DataInUseError("a stats job is reading the data") from None
        yield
