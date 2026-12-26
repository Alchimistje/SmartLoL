"""Load one patch of crawled data into DuckDB with filters and per-game weights."""

from __future__ import annotations

import time
import uuid
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass, field
from pathlib import Path

import duckdb

ROLES = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"]
EUROPE_OTHER = ("eun1", "tr1", "ru", "me1")


@dataclass
class Weights:
    """How much each game counts. Defaults centre on Plat-Emerald EUW."""

    rank_center: float = 21.0  # rank ordinal: PLATINUM I = 19, EMERALD II = 22
    rank_sigma: float = 5.0
    euw: float = 1.0
    europe_other: float = 0.7
    other: float = 0.5
    min_rank: float = 12.0  # GOLD IV
    queues: tuple[int, ...] = (420, 440)
    extra: dict = field(default_factory=dict)


# Participant columns that older Parquet files may lack (read as NULL then).
OPTIONAL_PART_COLS = ("damage_to_champions", "damage_taken", "physical_damage_to_champions",
                      "magic_damage_to_champions", "true_damage_to_champions", "time_ccing_others",
                      "damage_self_mitigated", "kills", "deaths", "assists", "vision_score")

def _parquet(root: Path, table: str, patch: str) -> str:
    path = (root / "parquet" / table / f"patch={patch}").as_posix()
    return f"read_parquet('{path}/**/*.parquet', hive_partitioning=false, union_by_name=true)"


STALE_TEMP_S = 24 * 3600


def _clear_stale(temp_dir: Path) -> None:
    """Remove what killed jobs left in the spill folder (45 GB once): DuckDB only cleans up after itself
    when it closes. Files of a job that still runs are younger than this."""
    for f in [*temp_dir.glob("duckdb_temp_*"), *temp_dir.glob("work-*.duckdb*")]:
        try:
            if f.stat().st_mtime < time.time() - STALE_TEMP_S:
                f.unlink()
        except OSError:  # already gone, or still open
            pass


def connect(memory_limit: str = "3GB", temp_dir: Path | None = None,
            work_file: Path | None = None) -> duckdb.DuckDBPyConnection:
    con = duckdb.connect(work_file or ":memory:")
    con.execute(f"SET memory_limit='{memory_limit}'")
    if temp_dir is not None:
        temp_dir.mkdir(parents=True, exist_ok=True)
        _clear_stale(temp_dir)
        con.execute(f"SET temp_directory='{temp_dir.as_posix()}'")
    return con


@contextmanager
def workspace(memory_limit: str, temp_dir: Path) -> Iterator[duckdb.DuckDBPyConnection]:
    """A connection whose tables live in a file that is removed afterwards.

    For the bundle build: DuckDB keeps in-memory tables uncompressed, so at 1.3M games it moved 60 GB in
    and out of its spill folder and then found no memory left to free. Tables in a file are compressed
    (about a tenth) and leave memory without being written again. TEMP tables would not be in the file."""
    temp_dir.mkdir(parents=True, exist_ok=True)
    work = temp_dir / f"work-{uuid.uuid4().hex}.duckdb"
    con = connect(memory_limit, temp_dir, work)
    try:
        # Written once, read many times: insertion order only costs memory.
        con.execute("SET preserve_insertion_order=false")
        yield con
    finally:
        con.close()
        for f in temp_dir.glob(work.name + "*"):
            f.unlink(missing_ok=True)


def load(con: duckdb.DuckDBPyConnection, data_dir: Path, patch: str, w: Weights) -> dict[str, int]:
    """Create tables ``games``, ``parts`` and views ``bans_raw``, ``events_raw`` for one patch."""
    con.execute(f"CREATE OR REPLACE VIEW matches_raw AS SELECT * FROM {_parquet(data_dir, 'matches', patch)}")
    con.execute(f"CREATE OR REPLACE VIEW parts_raw AS SELECT * FROM {_parquet(data_dir, 'participants', patch)}")
    con.execute(f"CREATE OR REPLACE VIEW bans_raw AS SELECT * FROM {_parquet(data_dir, 'bans', patch)}")
    events = data_dir / "parquet" / "events" / f"patch={patch}"
    if events.exists():
        con.execute(f"CREATE OR REPLACE VIEW events_raw AS SELECT * FROM {_parquet(data_dir, 'events', patch)}")
    else:
        con.execute("CREATE OR REPLACE VIEW events_raw AS SELECT NULL::VARCHAR match_id, NULL::INT ts, "
                    "NULL::VARCHAR type, NULL::TINYINT participant_id, NULL::INT item_id, NULL::INT before_id, "
                    "NULL::TINYINT skill_slot, NULL::VARCHAR level_up_type, NULL::TINYINT killer_id, "
                    "NULL::TINYINT victim_id, NULL::TINYINT[] assists WHERE false")

    queues = ",".join(str(q) for q in w.queues)
    # Games with a winner, valid rank, and exactly the five standard roles on each team.
    con.execute(f"""
        CREATE OR REPLACE TABLE games AS
        WITH m AS (
            SELECT DISTINCT ON (match_id) * FROM matches_raw
            WHERE queue IN ({queues}) AND NOT remake AND winner_team IN (100, 200)
              AND rank_known >= 1 AND rank_avg >= {w.min_rank}
        ),
        ok AS (
            SELECT match_id FROM parts_raw
            WHERE role IN ('TOP','JUNGLE','MIDDLE','BOTTOM','UTILITY')
            GROUP BY match_id HAVING count(DISTINCT (team, role)) = 10 AND count(*) = 10
        )
        SELECT m.match_id, m.platform, m.rank_avg, m.duration_s,
               (m.winner_team = 100)::INT AS blue_win,
               (CASE WHEN m.platform = 'euw1' THEN {w.euw}
                     WHEN m.platform IN {EUROPE_OTHER} THEN {w.europe_other}
                     ELSE {w.other} END)
               * exp(-0.5 * pow((m.rank_avg - {w.rank_center}) / {w.rank_sigma}, 2)) AS w,
               (hash(m.match_id) % 100) < 15 AS holdout
        FROM m JOIN ok USING (match_id)
    """)
    have = {r[0] for r in con.execute("DESCRIBE parts_raw").fetchall()}
    opt = ", ".join(f"p.{c}" if c in have else f"NULL::INT AS {c}" for c in OPTIONAL_PART_COLS)
    con.execute(f"""
        CREATE OR REPLACE TABLE parts AS
        SELECT DISTINCT ON (p.match_id, p.participant_id)
               p.match_id, p.participant_id, p.team, p.role, p.champion_id, p.win::INT AS y,
               p.spell1, p.spell2, p.rune_primary_style, p.rune_keystone, p.rune_primary,
               p.rune_sub_style, p.rune_sub, p.rune_shards, p.items, p.champ_level, p.cs,
               g.w, g.holdout, g.duration_s, {opt}
        FROM parts_raw p JOIN games g USING (match_id)
    """)
    n_games, wsum = con.execute("SELECT count(*), coalesce(sum(w), 0) FROM games").fetchone()
    return {"games": int(n_games), "weighted_games": float(wsum)}
