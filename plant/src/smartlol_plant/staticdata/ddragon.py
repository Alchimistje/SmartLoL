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
CDRAGON = "https://raw.communitydragon.org"
ITEM_GROUPS = "item_groups.json"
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
        await _sync_item_groups(http, out, patch)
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


def item_groups(cdtb: dict, items: dict[str, dict]) -> list[list[int]]:
    """Summoner's Rift items of which you can own only one per group (one Last Whisper item, ...),
    from the game's own item data. Data Dragon doesn't have this."""
    groups: dict[str, set[int]] = {}
    for it in cdtb.values():
        if not isinstance(it, dict) or not isinstance(it.get("itemID"), int):
            continue
        item = items.get(str(it["itemID"]))
        if not item or it["itemID"] >= 10_000 or "Boots" in (item.get("tags") or []):
            continue
        if not (item.get("maps") or {}).get("11"):
            continue
        for g in it.get("mItemGroups") or []:
            if (cdtb.get(g) or {}).get("mMaxGroupOwnable") == 1:
                groups.setdefault(g, set()).add(it["itemID"])
    return [list(g) for g in sorted({tuple(sorted(g)) for g in groups.values() if len(g) > 1})]


async def _sync_item_groups(http: httpx.AsyncClient, out: Path, patch: str) -> None:
    """Best effort: this source can be a day late on a new patch. Tried again on every sync."""
    target = out / ITEM_GROUPS
    if target.exists():
        return
    try:
        resp = (await http.get(f"{CDRAGON}/{patch}/game/items.cdtb.bin.json", timeout=120)).raise_for_status()
        items = json.loads((out / "item.json").read_text(encoding="utf-8"))["data"]
        groups = item_groups(resp.json(), items)
        if not groups:
            raise ValueError("no item groups in it")
    except (httpx.HTTPError, ValueError, KeyError, AttributeError) as e:
        log.warning("item groups of patch %s not available yet: %s", patch, e)
        return
    tmp = target.with_suffix(".tmp")
    tmp.write_text(json.dumps(groups))
    tmp.replace(target)


def current_patch(state: State) -> tuple[str, int]:
    """(patch, crawl start time in epoch seconds) for the newest known patch."""
    rows = state.patches()
    if not rows:
        raise RuntimeError("no patch known yet: run `smartlol-plant static` first")
    patch, _, first_seen = max(rows, key=lambda r: patch_key(r[0]))
    return patch, int(first_seen - 86400)
