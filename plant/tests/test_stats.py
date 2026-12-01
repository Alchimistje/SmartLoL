"""Stats engine on synthetic games with planted effects."""

import json
import math
import random
import sqlite3

import pyarrow as pa
import pyarrow.parquet as pq
import pytest

from smartlol_plant.config import Settings
from smartlol_plant.stats import bundle
from smartlol_plant.stats.items import classify
from smartlol_plant.store.extract import SCHEMAS
from smartlol_plant.store.state import State

ROLES = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"]
POOL = {r: [100 + 10 * i + k for k in range(6)] for i, r in enumerate(ROLES)}  # TOP 100-105, JUNGLE 110-115...
STRONG = (101, "TOP")  # +0.5 log-odds
SYNERGY = ((121, "MIDDLE"), (111, "JUNGLE"))  # +0.8 together
COUNTER = ((102, "TOP"), (103, "TOP"))  # 102 beats 103 by +0.8
GOOD_KEYSTONE, BAD_KEYSTONE = 8128, 8112  # 8128 adds +0.4 for its team
N_GAMES = 8000


def _team_logit(team, enemy, keystones):
    z = 0.0
    picks = set(team)
    z += 0.5 * (STRONG in picks)
    z += 0.8 * (SYNERGY[0] in picks and SYNERGY[1] in picks)
    if COUNTER[0] in picks and COUNTER[1] in set(enemy):
        z += 0.8
    z += 0.4 * sum(k == GOOD_KEYSTONE for k in keystones)
    return z


@pytest.fixture(scope="module")
def synthetic(tmp_path_factory):
    rng = random.Random(7)
    root = tmp_path_factory.mktemp("stats")
    data, state_dir = root / "data", root / "state"
    rows = {t: [] for t in ("matches", "participants", "bans")}
    for g in range(N_GAMES):
        mid = f"EUW1_{g}"
        blue, red = [], []
        for r in ROLES:
            a, b = rng.sample(POOL[r], 2)
            blue.append((a, r))
            red.append((b, r))
        kb = [rng.choice([GOOD_KEYSTONE, BAD_KEYSTONE]) if c[1] == "TOP" else 8010 for c in blue]
        kr = [rng.choice([GOOD_KEYSTONE, BAD_KEYSTONE]) if c[1] == "TOP" else 8010 for c in red]
        z = _team_logit(blue, red, kb) - _team_logit(red, blue, kr)
        blue_win = rng.random() < 1 / (1 + math.exp(-z))
        rows["matches"].append({
            "match_id": mid, "patch": "16.23", "game_version": "16.23.1.1", "platform": "euw1", "region": "europe",
            "queue": 420, "start_ts": 0, "duration_s": 1800, "winner_team": 100 if blue_win else 200,
            "remake": False, "rank_avg": 21.0, "rank_known": 10, "has_timeline": False, "own": False})
        for i, ((champ, role), ks) in enumerate(zip(blue + red, kb + kr, strict=True)):
            team = 100 if i < 5 else 200
            rows["participants"].append({
                "match_id": mid, "patch": "16.23", "participant_id": i + 1, "puuid_hash": f"h{i}", "team": team,
                "role": role, "champion_id": champ, "champ_level": 16, "win": (team == 100) == blue_win,
                "rank": 21, "spell1": 4, "spell2": 14 if role != "JUNGLE" else 11, "rune_primary_style": 8000,
                "rune_keystone": ks, "rune_primary": [1, 2, 3], "rune_sub_style": 8100, "rune_sub": [5, 4],
                "rune_shards": [5008, 5008, 5011], "items": [0] * 7})
        rows["bans"].append({"match_id": mid, "patch": "16.23", "team": 100, "pick_turn": 1, "champion_id": 104})
    for table, table_rows in rows.items():
        d = data / "parquet" / table / "patch=16.23" / "region=europe"
        d.mkdir(parents=True)
        pq.write_table(pa.Table.from_pylist(table_rows, schema=SCHEMAS[table]), d / "part-0.parquet")
    static = data / "static" / "16.23.1"
    static.mkdir(parents=True)
    (static / "item.json").write_text(json.dumps({"data": {}}))
    champs = {f"C{c}": {"key": str(c), "id": f"C{c}", "name": f"Champ {c}", "tags": ["Fighter"]}
              for pool in POOL.values() for c in pool}
    (static / "champion.json").write_text(json.dumps({"data": champs}))
    settings = Settings(data_dir=data, state_dir=state_dir)
    settings.ensure_dirs()
    State(settings.db_path).add_patch("16.23", "16.23.1", 0)
    path = bundle.build(settings, memory_limit="1GB")
    db = sqlite3.connect(path)
    yield db
    db.close()


def _one(db, sql, *args):
    return db.execute(sql, args).fetchone()[0]


def test_bundle_meta_and_metrics(synthetic):
    assert _one(synthetic, "SELECT value FROM meta WHERE key='patch'") == "16.23"
    metrics = json.loads(_one(synthetic, "SELECT value FROM meta WHERE key='metrics'"))
    # Planted effects make the draft predictive: full model must beat the constant baseline.
    assert metrics["full_logloss"] < metrics["const_logloss"]
    assert metrics["full_auc"] > 0.55 and metrics["full_logloss"] <= metrics["strength_logloss"] + 1e-4
    assert 0.0 <= metrics["pair_scale"] <= 1.0


def test_strength_recovers_planted_champion(synthetic):
    strong = _one(synthetic, "SELECT strength FROM champ_role WHERE champion_id=101 AND role='TOP'")
    others = _one(synthetic, "SELECT avg(strength) FROM champ_role WHERE role='TOP' AND champion_id NOT IN (101,102)")
    assert strong - others > 0.2


def test_synergy_and_counter_recovered_with_signs(synthetic):
    syn = _one(synthetic, "SELECT delta FROM synergy WHERE champion_id=121 AND role='MIDDLE' AND ally_id=111")
    typical = _one(synthetic, "SELECT avg(abs(delta)) FROM synergy")
    assert syn > 0.1 and syn > 3 * typical
    win = _one(synthetic, "SELECT delta FROM counter WHERE champion_id=102 AND enemy_id=103 AND enemy_role='TOP'")
    lose = _one(synthetic, "SELECT delta FROM counter WHERE champion_id=103 AND enemy_id=102 AND enemy_role='TOP'")
    assert win > 0.1 and lose < -0.1
    risk = _one(synthetic, "SELECT blind_risk FROM champ_role WHERE champion_id=103 AND role='TOP'")
    assert risk > 0.05


def test_rates_and_bans(synthetic):
    # every game has exactly one TOP per team -> TOP pick rates sum to 2
    assert _one(synthetic, "SELECT sum(pick_rate) FROM champ_role WHERE role='TOP'") == pytest.approx(2.0)
    assert _one(synthetic, "SELECT max(ban_rate) FROM champ_role WHERE champion_id=104") == pytest.approx(1.0)


def test_keystone_wpa_orders_correctly(synthetic):
    good = _one(synthetic, "SELECT wpa FROM loadout WHERE champion_id=100 AND kind='keystone' AND option=?",
                str(GOOD_KEYSTONE))
    bad = _one(synthetic, "SELECT wpa FROM loadout WHERE champion_id=100 AND kind='keystone' AND option=?",
               str(BAD_KEYSTONE))
    assert good > 0 > bad
    assert _one(synthetic, "SELECT count(*) FROM loadout WHERE kind='spells'") > 0


def test_item_classification():
    items = {
        "3031": {"gold": {"purchasable": True, "total": 3500}, "maps": {"11": True}, "tags": ["Damage"]},
        "1038": {"gold": {"purchasable": True, "total": 1300}, "maps": {"11": True}, "into": ["3031"]},
        "3006": {"gold": {"purchasable": True, "total": 1100}, "maps": {"11": True}, "tags": ["Boots"], "depth": 2},
        "1001": {"gold": {"purchasable": True, "total": 300}, "maps": {"11": True}, "tags": ["Boots"]},
        "2003": {"gold": {"purchasable": True, "total": 50}, "maps": {"11": True}, "tags": ["Consumable"]},
    }
    assert classify(items) == {"legendary": {3031}, "boots": {3006}}
