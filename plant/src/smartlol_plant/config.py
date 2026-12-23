"""Settings, read from SMARTLOL_* environment variables."""

from __future__ import annotations

from functools import cached_property
from pathlib import Path

from pydantic_settings import BaseSettings, SettingsConfigDict

# Share of each region cluster's match budget spent per platform (EUW-centred).
DEFAULT_PLATFORM_WEIGHTS: dict[str, float] = {
    "euw1": 0.70, "eun1": 0.15, "tr1": 0.07, "me1": 0.04, "ru": 0.04,
    "na1": 0.60, "br1": 0.20, "la1": 0.10, "la2": 0.10,
    "kr": 0.85, "jp1": 0.15,
    "vn2": 0.35, "sg2": 0.30, "tw2": 0.20, "oc1": 0.15,
}

# Sampling weight per tier group (oversample Plat-Diamond, the owner's elo).
DEFAULT_TIER_WEIGHTS: dict[str, float] = {
    "GOLD": 0.15, "PLATINUM": 0.30, "EMERALD": 0.30, "DIAMOND": 0.17, "APEX": 0.08,
}


class Settings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="SMARTLOL_", env_file=".env", extra="ignore")

    data_dir: Path = Path("data")
    state_dir: Path = Path("state")
    key_file: Path = Path("../secrets/riot_api_key")

    regions: list[str] = ["europe", "americas", "asia", "sea"]
    platform_weights: dict[str, float] = DEFAULT_PLATFORM_WEIGHTS
    tier_weights: dict[str, float] = DEFAULT_TIER_WEIGHTS
    # Riot IDs of the owner's own accounts, "Name#TAG@platform".
    own_accounts: list[str] = []
    # Duo partner's accounts: crawled with the same priority, but their games are not flagged as own.
    duo_accounts: list[str] = []

    player_cooldown_hours: float = 72.0
    ladder_refresh_hours: float = 20.0
    ladder_max_pages: int = 0  # 0 = no cap per division
    own_refresh_minutes: float = 20.0  # own/duo games show up in review within ~1 h
    batch_size: int = 60  # small + frequent flushes keep the crawler well under its 1 GB limit
    batch_max_age_s: float = 120.0
    keep_patches: int = 3
    maintenance_hours: float = 6.0
    # Fraction of each Riot rate limit we allow ourselves to use.
    rate_safety: float = 0.95

    @cached_property
    def accounts_file(self) -> Path:
        """Own/duo accounts written by the desktop app (merged with the env lists)."""
        return self.data_dir / "profiles" / "accounts.json"

    @cached_property
    def db_path(self) -> Path:
        return self.state_dir / "plant.sqlite"

    @cached_property
    def data_lock_path(self) -> Path:
        """Lock between the stats jobs (read Parquet) and maintenance (deletes merged files)."""
        return self.state_dir / "data.lock"

    @cached_property
    def heartbeat_path(self) -> Path:
        return self.state_dir / "heartbeat"

    def ensure_dirs(self) -> None:
        for d in (self.data_dir, self.state_dir):
            d.mkdir(parents=True, exist_ok=True)

    def read_key(self) -> str:
        return self.key_file.read_text(encoding="utf-8").strip()
