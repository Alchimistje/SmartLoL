from smartlol_plant.crawl.accounts import parse_riot_id
from smartlol_plant.riot.routing import (
    PLATFORM_TO_REGION,
    patch_key,
    patch_of,
    platform_of_match,
    platforms_for,
    rank_value,
)


def test_regions_cover_all_platforms():
    assert set(PLATFORM_TO_REGION.values()) == {"europe", "americas", "asia", "sea"}
    assert "euw1" in platforms_for("europe")
    assert platforms_for("asia") == ["kr", "jp1"]


def test_patch_parsing_and_order():
    assert patch_of("16.23.712.1234") == "16.23"
    assert patch_of("16.3.1") == "16.3"
    assert sorted(["16.3", "16.23", "15.24"], key=patch_key) == ["15.24", "16.3", "16.23"]


def test_rank_value():
    assert rank_value("IRON", "IV") == 0
    assert rank_value("GOLD", "IV") == 12
    assert rank_value("DIAMOND", "I") == 27
    assert rank_value("CHALLENGER", None) == 30


def test_match_platform_and_riot_id():
    assert platform_of_match("EUW1_7123456789") == "euw1"
    assert parse_riot_id("Some Name#EUW") == ("Some Name", "EUW", "euw1")
    assert parse_riot_id("x#1@kr") == ("x", "1", "kr")


def test_file_accounts(tmp_path):
    from smartlol_plant.crawl.accounts import file_accounts

    p = tmp_path / "accounts.json"
    assert file_accounts(p) == ([], [])
    p.write_text('{"me": ["Me#EUW@euw1", " "], "duo": ["Duo#1"]}', encoding="utf-8")
    assert file_accounts(p) == (["Me#EUW@euw1"], ["Duo#1"])
    p.write_text("not json", encoding="utf-8")
    assert file_accounts(p) == ([], [])
