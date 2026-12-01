"""Classify Summoner's Rift items from Data Dragon item.json."""

from __future__ import annotations

import json
from pathlib import Path

SR_MAP = "11"


def classify(items: dict[str, dict]) -> dict[str, set[int]]:
    """Return {'legendary': ids, 'boots': ids} for purchasable Summoner's Rift items."""
    legendary: set[int] = set()
    boots: set[int] = set()
    for key, it in items.items():
        if not key.isdigit():
            continue
        gold = it.get("gold") or {}
        tags = set(it.get("tags") or [])
        if not gold.get("purchasable") or not (it.get("maps") or {}).get(SR_MAP):
            continue
        if "Consumable" in tags or "Trinket" in tags:
            continue
        if "Boots" in tags:
            if (it.get("depth") or 1) >= 2:
                boots.add(int(key))
            continue
        if not it.get("into") and (gold.get("total") or 0) >= 2200:
            legendary.add(int(key))
    return {"legendary": legendary, "boots": boots}


def load(static_dir: Path) -> dict[str, set[int]]:
    data = json.loads((static_dir / "item.json").read_text(encoding="utf-8"))["data"]
    return classify(data)
