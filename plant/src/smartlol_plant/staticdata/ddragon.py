"""Data Dragon static data (champions, items, runes, summoner spells) and patch detection."""

from __future__ import annotations

import json
import logging
import time
from pathlib import Path

import httpx

from ..riot.routing import patch_key, patch_of
from ..store.state import State

log = logging.getLogger(__name__)

DDRAGON = "https://ddragon.leagueoflegends.com"
FILES = ["champion.json", "item.json", "runesReforged.json", "summoner.json"]
BOOTSTRAP_DAYS = 7


async def sync(data_dir: Path, state: State, http: httpx.AsyncClient | None = None) -> str:
    """Download static data for the latest version and register its patch. Returns the patch."""
    own = http is None
    http = http or httpx.AsyncClient(timeout=30)
    try:
        versions = (await http.get(f"{DDRAGON}/api/versions.json")).raise_for_status().json()
        version = versions[0]
        patch = patch_of(version)
        out = data_dir / "static" / version
        out.mkdir(parents=True, exist_ok=True)
        for name in FILES:
            target = out / name
            if target.exists():
                continue
            resp = (await http.get(f"{DDRAGON}/cdn/{version}/data/en_US/{name}")).raise_for_status()
            tmp = target.with_suffix(".tmp")
            tmp.write_bytes(resp.content)
            tmp.replace(target)
        (data_dir / "static" / "latest.json").write_text(json.dumps({"version": version, "patch": patch}))

        first_seen = time.time()
        if not state.patches():
            # First run mid-patch: pretend the patch started a week ago so we get its games too.
            first_seen -= BOOTSTRAP_DAYS * 86400
        if state.add_patch(patch, version, first_seen):
            log.info("new patch %s (ddragon %s)", patch, version)
        return patch
    finally:
        if own:
            await http.aclose()


def current_patch(state: State) -> tuple[str, int]:
    """(patch, crawl start time in epoch seconds) for the newest known patch."""
    rows = state.patches()
    if not rows:
        raise RuntimeError("no patch known yet: run `smartlol-plant static` first")
    patch, _, first_seen = max(rows, key=lambda r: patch_key(r[0]))
    return patch, int(first_seen - 86400)
