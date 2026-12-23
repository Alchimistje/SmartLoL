"""Classify Summoner's Rift items from Data Dragon item.json."""

from __future__ import annotations

import json
from pathlib import Path

SR_MAP = "11"


def classify(items: dict[str, dict]) -> dict[str, set[int]]:
    """Return {'legendary': ids, 'boots': ids, 'gear': ids} for purchasable Summoner's Rift items.

    ``gear`` = everything that stays in the inventory (components included): no potions, wards or trinkets."""
    legendary: set[int] = set()
    gear: set[int] = set()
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
        gear.add(int(key))
        if "Boots" in tags:
            if (it.get("depth") or 1) >= 2:
                boots.add(int(key))
            continue
        if not it.get("into") and (gold.get("total") or 0) >= 2200:
            legendary.add(int(key))
    return {"legendary": legendary, "boots": boots, "gear": gear}


def prices(static_dir: Path) -> dict[int, int]:
    """Gold price of every item that stays in the inventory."""
    data = json.loads((static_dir / "item.json").read_text(encoding="utf-8"))["data"]
    return {i: int(data[str(i)]["gold"].get("total") or 0) for i in classify(data)["gear"]}


def load(static_dir: Path) -> dict[str, set[int]]:
    data = json.loads((static_dir / "item.json").read_text(encoding="utf-8"))["data"]
    return classify(data)
