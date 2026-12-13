"""The owner's own and duo accounts ("Name#TAG@platform"), crawled with priority."""

from __future__ import annotations

import json
from pathlib import Path

import logging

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


async def resolve_own(client: RiotClient, state: State, specs: list[str], owner: str = "me") -> int:
    n = 0
    for spec in specs:
        try:
            name, tag, platform = parse_riot_id(spec)
        except ValueError as e:  # typed in the desktop app: skip, don't stop the others
            log.warning("skipping %s account: %s", owner, e)
            continue
        acc = await client.account_by_riot_id(ACCOUNT_REGION, name, tag)
        if not acc:
            log.warning("%s account %s#%s not found", owner, name, tag)
            continue
        state.upsert_own(acc["puuid"], f"{acc.get('gameName', name)}#{acc.get('tagLine', tag)}", platform, owner)
        n += 1
    log.info("registered %d %s account(s)", n, owner)
    return n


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
