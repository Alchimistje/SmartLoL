"""The owner's own and duo accounts ("Name#TAG@platform"), crawled with priority."""

from __future__ import annotations

import json
import logging
from pathlib import Path

import httpx

from ..riot.client import RiotClient
from ..riot.routing import ACCOUNT_REGION, PLATFORM_TO_REGION
from ..store.state import State

log = logging.getLogger(__name__)


def parse_riot_id(spec: str) -> tuple[str, str, str]:
    """'Name#TAG@euw1' -> ('Name', 'TAG', 'euw1'). Platform defaults to euw1."""
    riot_id, _, platform = spec.partition("@")
    name, sep, tag = riot_id.partition("#")
    name, tag = name.strip(), tag.strip()
    if not sep or not name or not tag:
        raise ValueError(f"expected Name#TAG[@platform], got {spec!r}")
    platform = (platform.strip() or "euw1").lower()
    if platform not in PLATFORM_TO_REGION:
        raise ValueError(f"unknown platform {platform!r}")
    return name, tag, platform


async def resolve_own(client: RiotClient, state: State, specs: list[str], owner: str = "me") -> set[str]:
    """Register the accounts; returns their PUUIDs. An account Riot doesn't know (typo, renamed) is
    skipped; when Riot can't be reached this raises, so the caller can try again later."""
    found: set[str] = set()
    for spec in specs:
        try:
            name, tag, platform = parse_riot_id(spec)
        except ValueError as e:  # typed in the desktop app: skip, don't stop the others
            log.warning("skipping %s account: %s", owner, e)
            continue
        try:
            acc = await client.account_by_riot_id(ACCOUNT_REGION, name, tag)
        except httpx.HTTPStatusError as e:
            if e.response.status_code >= 500:
                raise
            acc = None  # Riot refuses this name: the same as not found
        if not acc:
            log.warning("%s account %s#%s not found", owner, name, tag)
            continue
        state.upsert_own(acc["puuid"], f"{acc.get('gameName', name)}#{acc.get('tagLine', tag)}", platform, owner)
        found.add(acc["puuid"])
    log.info("registered %d %s account(s)", len(found), owner)
    return found


def riot_ids(specs: list[str]) -> set[str]:
    """'Name#TAG@euw1' -> 'name#tag'."""
    return {s.partition("@")[0].strip().lower() for s in specs}


def file_accounts(path: Path) -> tuple[list[str], list[str]]:
    """Accounts the desktop app wrote to the share: ``{"me": [...], "duo": [...]}`` of 'Name#TAG@platform'."""
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return [], []
    if not isinstance(data, dict):
        return [], []

    def specs(key: str) -> list[str]:
        v = data.get(key)
        return [str(x).strip() for x in v if str(x).strip()] if isinstance(v, list) else []

    return specs("me"), specs("duo")
