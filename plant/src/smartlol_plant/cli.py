"""Command line: smartlol-plant run | static | ladder | crawl | bundle | profile | add-own | status | ..."""

from __future__ import annotations

import asyncio
import contextlib
import logging
import multiprocessing
import shutil
import signal
import sys
import time
from collections.abc import Callable
from typing import Annotated

import typer

from .config import Settings

app = typer.Typer(add_completion=False, no_args_is_help=True)


def _setup(verbose: bool = False) -> Settings:
    logging.basicConfig(level=logging.DEBUG if verbose else logging.INFO, stream=sys.stdout,
                        format="%(asctime)s %(levelname)-7s %(name)s: %(message)s")
    logging.getLogger("httpx").setLevel(logging.WARNING)
    s = Settings()
    s.ensure_dirs()
    return s


@app.command()
def run(verbose: bool = False) -> None:
    """Run the full service (static sync, ladders, crawl workers, maintenance)."""
    from .runner import Plant

    s = _setup(verbose)

    async def main() -> None:
        # docker stop/restart sends SIGTERM: cancel cleanly so Plant.run flushes pending batches.
        task = asyncio.current_task()
        with contextlib.suppress(NotImplementedError):  # no signal handlers on Windows
            asyncio.get_running_loop().add_signal_handler(signal.SIGTERM, task.cancel)
        with contextlib.suppress(asyncio.CancelledError):
            await Plant(s).run()
        logging.info("plant stopped")

    with contextlib.suppress(KeyboardInterrupt):
        asyncio.run(main())


@app.command()
def static() -> None:
    """Sync Data Dragon static data and register the current patch."""
    from .staticdata import ddragon
    from .store.state import State

    s = _setup()
    patch = asyncio.run(ddragon.sync(s.data_dir, State(s.db_path)))
    typer.echo(f"current patch {patch}")


@app.command()
def ladder(platform: str = "euw1", tier: Annotated[list[str] | None, typer.Option()] = None,
           pages: int = 0) -> None:
    """Snapshot ranked ladder players for one platform."""
    from .crawl.ladder import snapshot
    from .riot.client import RiotClient
    from .riot.ratelimit import RateLimiter
    from .store.state import State

    s = _setup()

    async def go() -> int:
        client = RiotClient(s.read_key, RateLimiter(s.rate_safety))
        try:
            return await snapshot(client, State(s.db_path), platform,
                                  tiers=[t.upper() for t in tier] if tier else None, max_pages=pages)
        finally:
            await client.aclose()

    typer.echo(f"{asyncio.run(go())} players stored")


@app.command()
def crawl(region: str = "europe", max_matches: int = 50) -> None:
    """Crawl one region until max_matches new matches are stored, then flush and exit."""
    from .crawl.worker import RegionWorker
    from .riot.client import RiotClient
    from .riot.ratelimit import RateLimiter
    from .store.state import State

    s = _setup()

    async def go() -> int:
        client = RiotClient(s.read_key, RateLimiter(s.rate_safety))
        state = State(s.db_path)
        worker = RegionWorker(s, client, state, region)
        worker.refresh_own()
        total = 0
        try:
            while total < max_matches:
                puuid, own = worker.pick()
                remaining = max_matches - total
                if own:
                    total += await worker.crawl_player(puuid, own=True)
                    state.mark_own_crawled(puuid)
                    continue
                ids = await client.match_ids(region, puuid, start_time=_start(state), type_="ranked")
                for mid in [m for m in state.unseen(ids) if m not in worker.pending][: min(20, remaining)]:
                    total += await worker.fetch_one(mid)
                state.mark_player_crawled(puuid)
                logging.info("%d/%d matches", total, max_matches)
        finally:
            worker.flush()
            state.bump(dict(client.counters + worker.counters))
            await client.aclose()
        return total

    def _start(state) -> int:
        from .staticdata.ddragon import current_patch

        return current_patch(state)[1]

    typer.echo(f"stored {asyncio.run(go())} matches")


@app.command()
def bundle(patch: str | None = None, every_hours: float = 0, no_eval: bool = False,
           memory_limit: str = "3GB", profile_minutes: float = 0) -> None:
    """Build the stats bundle for a patch (default: current). --every-hours N keeps rebuilding;
    --profile-minutes M also rebuilds the own/duo profile and review exports every M minutes."""
    _setup()
    log = logging.getLogger("bundle")
    next_bundle = 0.0
    while True:
        # Profile first: it takes a minute, and a crashed bundle build (OOM kill) must not keep the
        # own/duo games from updating.
        if profile_minutes:
            try:
                _job(_profiles_job)
            except Exception:
                log.exception("profile/review export failed")
        if time.time() >= next_bundle:
            try:
                _job(_bundle_job, patch, not no_eval, memory_limit)
                next_bundle = time.time() + every_hours * 3600
            except Exception:
                log.exception("bundle build failed")
                if not every_hours:
                    raise typer.Exit(1) from None
                next_bundle = time.time() + 900
        if not every_hours:
            return
        wait = next_bundle - time.time()
        if profile_minutes:
            wait = min(wait, profile_minutes * 60)
        time.sleep(max(wait, 1))


def _job(target: Callable[..., None], *args: object) -> None:
    """Run a stats job in its own process. All its memory goes back to the system afterwards (the
    long-lived process kept about 1 GB between builds), and an OOM kill only ends the job."""
    p = multiprocessing.get_context("spawn").Process(target=target, args=args, daemon=True)
    p.start()
    p.join()
    if p.exitcode:
        raise RuntimeError(f"{target.__name__} ended with exit code {p.exitcode}")


def _bundle_job(patch: str | None, holdout_eval: bool, memory_limit: str) -> None:
    from .stats.bundle import build
    from .store.datalock import reading

    s = _setup()
    with reading(s.data_lock_path):
        path = build(s, patch, holdout_eval=holdout_eval, memory_limit=memory_limit)
    typer.echo(f"bundle written: {path}")


def _profiles_job() -> None:
    _profiles(_setup())


def _profiles(s: Settings) -> None:
    from .store.datalock import reading

    with reading(s.data_lock_path):
        _export_profiles(s)


def _export_profiles(s: Settings) -> None:
    from .riot.client import RiotClient
    from .stats import profile as prof
    from .stats import review as rev
    from .store.state import State

    state = State(s.db_path)

    async def go():
        client = RiotClient(s.read_key)
        try:
            return await prof.build(client, state, s.data_dir, cache=s.state_dir / "mastery_cache.json")
        finally:
            await client.aclose()

    asyncio.run(go())
    # 1 GB: the review runs alone in the bundler (4 GB) and outgrew 512 MB on some runs.
    rev.build(state, s.data_dir, memory_limit="1GB", temp_dir=s.state_dir / "duckdb_tmp_review")


@app.command()
def profile() -> None:
    """Build profiles/profile.sqlite and profiles/review.sqlite (own/duo only)."""
    s = _setup()
    _profiles(s)
    typer.echo(f"profile and review written to {s.data_dir / 'profiles'}")


@app.command()
def review() -> None:
    """Build profiles/review.sqlite (win-probability timelines of recent own/duo games)."""
    from .stats import review as rev
    from .store.datalock import reading
    from .store.state import State

    s = _setup()
    with reading(s.data_lock_path):
        typer.echo(f"review written: {rev.build(State(s.db_path), s.data_dir)}")


@app.command("add-own")
def add_own(riot_ids: list[str]) -> None:
    """Register own accounts, e.g. add-own "Name#TAG@euw1"."""
    from .crawl.accounts import resolve_own
    from .riot.client import RiotClient
    from .store.state import State

    s = _setup()

    async def go() -> int:
        client = RiotClient(s.read_key)
        try:
            return await resolve_own(client, State(s.db_path), riot_ids)
        finally:
            await client.aclose()

    typer.echo(f"{asyncio.run(go())} account(s) registered")


@app.command("compact")
def compact_cmd(min_age_s: float = 3600) -> None:
    """Merge small Parquet part files."""
    from .maintenance import compact

    s = _setup()
    typer.echo(f"merged away {compact(s.data_dir, s.data_lock_path, min_age_s)} files")


@app.command("gc")
def gc_cmd() -> None:
    """Delete data of patches beyond the retention window."""
    from .maintenance import gc
    from .store.state import State

    s = _setup()
    typer.echo(f"removed patches: {gc(s.data_dir, State(s.db_path), s.keep_patches, s.data_lock_path) or 'none'}")


@app.command()
def status() -> None:
    """Show crawl progress, counters, ladder coverage and disk use."""
    from .store.state import State

    s = _setup()
    st = State(s.db_path)
    typer.echo("== patches")
    for patch, version, first in sorted(st.patches(), reverse=True):
        typer.echo(f"  {patch}  ddragon {version}  since {time.strftime('%Y-%m-%d', time.gmtime(first))}")
    typer.echo("== matches (patch, region, status, count)")
    for row in st.match_counts():
        typer.echo("  " + "  ".join(map(str, row)))
    typer.echo("== counters (today and yesterday, UTC)")
    for row in st.counters(2):
        typer.echo("  " + "  ".join(map(str, row)))
    typer.echo("== own/duo accounts (owner, riot id, platform, last crawled)")
    for owner, riot_id, platform, last in st.own_accounts():
        when = time.strftime("%Y-%m-%d %H:%M", time.gmtime(last)) if last else "never"
        typer.echo(f"  {owner}  {riot_id}  {platform}  {when}")
    typer.echo("== ladder players (platform, tier group, count)")
    for row in st.player_counts():
        typer.echo("  " + "  ".join(map(str, row)))
    if s.heartbeat_path.exists():
        age = time.time() - float(s.heartbeat_path.read_text())
        typer.echo(f"== heartbeat {age:.0f}s ago")
    usage = shutil.disk_usage(s.data_dir)
    size = sum(f.stat().st_size for f in s.data_dir.rglob("*") if f.is_file())
    typer.echo(f"== data {size / 1024**3:.2f} GB used by plant, {usage.free / 1024**3:.0f} GB free")


@app.command()
def health(max_age_s: float = 600) -> None:
    """Exit 0 if the service heartbeat is fresh (Docker healthcheck)."""
    s = Settings()
    try:
        age = time.time() - float(s.heartbeat_path.read_text())
    except (OSError, ValueError):
        raise typer.Exit(1) from None
    raise typer.Exit(0 if age < max_age_s else 1)


if __name__ == "__main__":
    app()
