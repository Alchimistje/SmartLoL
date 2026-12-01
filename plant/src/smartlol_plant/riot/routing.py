"""Platform/region routing values and rank helpers."""

from __future__ import annotations

PLATFORM_TO_REGION: dict[str, str] = {
    "euw1": "europe", "eun1": "europe", "tr1": "europe", "ru": "europe", "me1": "europe",
    "na1": "americas", "br1": "americas", "la1": "americas", "la2": "americas",
    "kr": "asia", "jp1": "asia",
    "oc1": "sea", "sg2": "sea", "tw2": "sea", "vn2": "sea",
}

# account-v1 is only served on these clusters; any of them resolves any account.
ACCOUNT_REGION = "europe"

TIERS = ["IRON", "BRONZE", "SILVER", "GOLD", "PLATINUM", "EMERALD", "DIAMOND"]
APEX_TIERS = ["MASTER", "GRANDMASTER", "CHALLENGER"]
DIVISIONS = ["IV", "III", "II", "I"]
LADDER_TIERS = ["GOLD", "PLATINUM", "EMERALD", "DIAMOND"]


def platforms_for(region: str) -> list[str]:
    return [p for p, r in PLATFORM_TO_REGION.items() if r == region]


def platform_of_match(match_id: str) -> str:
    """'EUW1_7123456789' -> 'euw1'."""
    return match_id.split("_", 1)[0].lower()


def rank_value(tier: str, division: str | None) -> int:
    """Ordinal rank: IRON IV = 0 ... DIAMOND I = 27, MASTER 28, GRANDMASTER 29, CHALLENGER 30."""
    tier = tier.upper()
    if tier in APEX_TIERS:
        return 28 + APEX_TIERS.index(tier)
    return TIERS.index(tier) * 4 + DIVISIONS.index((division or "IV").upper())


def tier_group(tier: str) -> str:
    return "APEX" if tier.upper() in APEX_TIERS else tier.upper()


def patch_of(game_version: str) -> str:
    """'16.23.712.1234' -> '16.23'."""
    major, minor = game_version.split(".")[:2]
    return f"{int(major)}.{int(minor)}"


def patch_key(patch: str) -> tuple[int, int]:
    major, minor = patch.split(".")[:2]
    return int(major), int(minor)
