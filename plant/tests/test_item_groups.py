import asyncio
import json

import httpx

from smartlol_plant.staticdata import ddragon

SR = {"maps": {"11": True}, "tags": []}
BOOTS = {"maps": {"11": True}, "tags": ["Boots"]}
ITEMS = {"3033": SR, "3036": SR, "3009": BOOTS, "3006": BOOTS, "3089": SR,
         "4015": {"maps": {"11": False}, "tags": []}}
CDTB = {
    "Items/3033": {"itemID": 3033, "mItemGroups": ["Default", "LW", "own"]},
    "Items/3036": {"itemID": 3036, "mItemGroups": ["Default", "LW"]},
    "Items/4015": {"itemID": 4015, "mItemGroups": ["LW"]},
    "Items/3089": {"itemID": 3089, "mItemGroups": ["Default"]},
    "Items/3006": {"itemID": 3006, "mItemGroups": ["Boots"]},
    "Items/3009": {"itemID": 3009, "mItemGroups": ["Boots"]},
    "Default": {"mItemGroupID": "Default"},
    "LW": {"mMaxGroupOwnable": 1},
    "Boots": {"mMaxGroupOwnable": 1},
    "own": {"mMaxGroupOwnable": 1},
}


def test_groups_of_items_that_exclude_each_other():
    assert ddragon.item_groups(CDTB, ITEMS) == [[3033, 3036]]


def test_groups_are_fetched_once_and_may_be_missing(tmp_path):
    (tmp_path / "item.json").write_text(json.dumps({"data": ITEMS}))
    calls = []

    def answer(ok):
        def handler(req):
            calls.append(str(req.url))
            return httpx.Response(200, json=CDTB) if ok else httpx.Response(404)
        return handler

    async def run(ok):
        async with httpx.AsyncClient(transport=httpx.MockTransport(answer(ok))) as http:
            await ddragon._sync_item_groups(http, tmp_path, "16.24")

    target = tmp_path / ddragon.ITEM_GROUPS
    asyncio.run(run(False))
    assert not target.exists()
    asyncio.run(run(True))
    asyncio.run(run(True))
    assert json.loads(target.read_text()) == [[3033, 3036]]
    assert len(calls) == 2
