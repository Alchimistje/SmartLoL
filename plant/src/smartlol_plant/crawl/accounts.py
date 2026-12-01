"""The owner's own accounts ("Name#TAG@platform"), crawled with priority and flagged as own."""

from __future__ import annotations

import logging

from ..riot.client import RiotClient
from ..riot.routing import ACCOUNT_REGION, PLATFORM_TO_REGION
from ..store.state import State

log = logging.getLogger(__name__)


def parse_riot_id(spec: str) -> tuple[str, str, str]:
    """'Name#TAG@euw1' -> ('Name', 'TAG', 'euw1'). Platform defaults to euw1."""
    riot_id, _, platform = spec.partition("@")
    name, sep, tag = riot_id.partition("#")
    if not sep or not name or not tag:
        raise ValueError(f"expected Name#TAG[@platform], got {spec!r}")
    platform = (platform or "euw1").lower()
    if platform not in PLATFORM_TO_REGION:
        raise ValueError(f"unknown platform {platform!r}")
    return name, tag, platform


async def resolve_own(client: RiotClient, state: State, specs: list[str]) -> int:
    n = 0
    for spec in specs:
        name, tag, platform = parse_riot_id(spec)
        acc = await client.account_by_riot_id(ACCOUNT_REGION, name, tag)
        if not acc:
            log.warning("own account %s#%s not found", name, tag)
            continue
        state.upsert_own(acc["puuid"], f"{name}#{tag}", platform)
        n += 1
    return n
