"""Stats engine on synthetic games with planted effects."""

import json
import math
import random
import sqlite3

import numpy as np
import pyarrow as pa
import pyarrow.parquet as pq
import pytest

from smartlol_plant.config import Settings
from smartlol_plant.stats import bundle, draft_model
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
BUILT: dict = {}
N_TIMELINE = 1500  # first games also get frames + events
GOOD_ITEM, BAD_ITEM = 3031, 3032  # blue TOP buys GOOD as first legendary in more won games
MAGES = {123, 124, 125, 143, 144, 145}  # AP mids + supports
NO_AP_EFFECT = -0.6  # planted comp effect: a team without any mage loses this many log-odds
BEHIND_CHAMP = (105, "TOP")  # always 1200 gold behind its lane opponent, without losing more: high econ
LATE_CHAMP = 115  # JUNGLE: its wins are long games, its losses short ones
KILLER_CHAMP = (100, "TOP")  # as blue TOP: solo-kills its lane opponent at 0:30 (first blood)


def _team_logit(team, enemy, keystones):
    z = 0.0
    picks = set(team)
    z += 0.5 * (STRONG in picks)
    z += 0.8 * (SYNERGY[0] in picks and SYNERGY[1] in picks)
    if COUNTER[0] in picks and COUNTER[1] in set(enemy):
        z += 0.8
    z += 0.4 * sum(k == GOOD_KEYSTONE for k in keystones)
    z += NO_AP_EFFECT * (not any(c in MAGES for c, _ in team))
    return z


@pytest.fixture(scope="module")
def synthetic(tmp_path_factory):
    rng = random.Random(7)
    root = tmp_path_factory.mktemp("stats")
    data, state_dir = root / "data", root / "state"
    rows = {t: [] for t in ("matches", "participants", "bans", "frames", "events")}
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
        winners, losers = (blue, red) if blue_win else (red, blue)
        duration = 2400 if (LATE_CHAMP, "JUNGLE") in winners else 1300 if (LATE_CHAMP, "JUNGLE") in losers else 1800
        rows["matches"].append({
            "match_id": mid, "patch": "16.23", "game_version": "16.23.1.1", "platform": "euw1", "region": "europe",
            "queue": 420, "start_ts": 0, "duration_s": duration, "winner_team": 100 if blue_win else 200,
            "remake": False, "rank_avg": 21.0, "rank_known": 10, "has_timeline": g < N_TIMELINE,
            "own": False})
        for i, ((champ, role), ks) in enumerate(zip(blue + red, kb + kr, strict=True)):
            team = 100 if i < 5 else 200
            rows["participants"].append({
                "match_id": mid, "patch": "16.23", "participant_id": i + 1, "puuid_hash": f"h{i}", "team": team,
                "role": role, "champion_id": champ, "champ_level": 16, "win": (team == 100) == blue_win,
                "rank": 21, "spell1": 4, "spell2": 14 if role != "JUNGLE" else 11, "rune_primary_style": 8000,
                "rune_keystone": ks, "rune_primary": [1, 2, 3], "rune_sub_style": 8100, "rune_sub": [5, 4],
                "rune_shards": [5008, 5008, 5011], "items": [0] * 7})
        rows["bans"].append({"match_id": mid, "patch": "16.23", "team": 100, "pick_turn": 1, "champion_id": 104})
        if g < N_TIMELINE:
            _timeline(rng, mid, blue_win, rows, blue + red)
    for table, table_rows in rows.items():
        d = data / "parquet" / table / "patch=16.23" / "region=europe"
        d.mkdir(parents=True)
        pq.write_table(pa.Table.from_pylist(table_rows, schema=SCHEMAS[table]), d / "part-0.parquet")
    static = data / "static" / "16.23.1"
    static.mkdir(parents=True)
    legendary = {"gold": {"purchasable": True, "total": 3000}, "maps": {"11": True}, "tags": ["Damage"]}
    (static / "item.json").write_text(json.dumps({"data": {str(GOOD_ITEM): legendary, str(BAD_ITEM): legendary}}))
    champs = {f"C{c}": {"key": str(c), "id": f"C{c}", "name": f"Champ {c}",
                        "tags": ["Mage"] if c in MAGES else ["Fighter"],
                        "stats": {"attackrange": 550 if c in MAGES else 175}}
              for pool in POOL.values() for c in pool}
    (static / "champion.json").write_text(json.dumps({"data": champs}))
    settings = Settings(data_dir=data, state_dir=state_dir)
    settings.ensure_dirs()
    State(settings.db_path).add_patch("16.23", "16.23.1", 0)
    path = bundle.build(settings, memory_limit="1GB")
    BUILT["settings"] = settings
    db = sqlite3.connect(path)
    yield db
    db.close()


def _timeline(rng, mid, blue_win, rows, picks):
    """Gold lead drifts toward the winner; kills follow; blue TOP buys GOOD/BAD at minute 12.

    BEHIND_CHAMP is 1200 gold under its lane opponent from minute 5 on, whatever the result."""
    sign = 1 if blue_win else -1
    if picks[0] == KILLER_CHAMP:
        rows["events"].append({"match_id": mid, "patch": "16.23", "ts": 30000, "type": "CHAMPION_KILL",
                               "victim_id": 6, "killer_id": 1, "assists": []})
    lead = 0.0
    for minute in range(0, 31):
        lead += sign * 60 + rng.gauss(0, 350)
        for pid in range(1, 11):
            share = lead / 5 if pid <= 5 else -lead / 5
            spent = 400 * minute + share - (1200 if picks[pid - 1] == BEHIND_CHAMP and minute >= 5 else 0)
            rows["frames"].append({
                "match_id": mid, "patch": "16.23", "minute": minute, "ts": minute * 60000, "participant_id": pid,
                "total_gold": int(500 + spent), "current_gold": 500, "xp": 0, "level": min(18, 1 + minute // 2),
                "cs": 7 * minute, "jungle_cs": 0, "x": 0, "y": 0})
        if minute and rng.random() < 0.5:
            victim = rng.choice(range(6, 11)) if rng.random() < 0.5 + 0.15 * sign else rng.choice(range(1, 6))
            rows["events"].append({"match_id": mid, "patch": "16.23", "ts": minute * 60000 - 1000,
                                   "type": "CHAMPION_KILL", "victim_id": victim,
                                   "killer_id": (1 if victim > 5 else 6) + (minute + victim) % 5})
    good = rng.random() < (0.7 if blue_win else 0.3)
    rows["events"].append({"match_id": mid, "patch": "16.23", "ts": 12 * 60000 + 5000, "type": "ITEM_PURCHASED",
                           "participant_id": 1, "item_id": GOOD_ITEM if good else BAD_ITEM})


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


def test_pair_spread_is_measured_from_the_data():
    rng = np.random.default_rng(3)
    n = 4000
    games = rng.integers(50, 2000, n)
    i = games * 0.25
    noise = rng.normal(0, np.sqrt(i))
    real = draft_model._true_var(rng.normal(0, 0.08, n) * i + noise, i, i, start=0.03**2)
    assert real**0.5 == pytest.approx(0.08, rel=0.1)
    assert draft_model._true_var(noise, i, i, start=0.03**2) ** 0.5 < 0.02  # chance alone: about nothing
    # Weighting every game by 3 must not change the answer.
    s = rng.normal(0, 0.08, n) * i + noise
    assert draft_model._true_var(3 * s, 3 * i, 9 * i, 0.03**2) == pytest.approx(
        draft_model._true_var(s, i, i, 0.03**2))


def test_cs_benchmark(synthetic):
    # synthetic participants have no CS -> null benchmark, but the columns exist
    assert _one(synthetic, "SELECT count(*) FROM pragma_table_info('champ_role') WHERE name LIKE 'cs_min_%'") == 2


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


def test_ingame_model_and_item_wpa(synthetic):
    metrics = json.loads(_one(synthetic, "SELECT value FROM ingame_model WHERE key='metrics'"))
    draft = json.loads(_one(synthetic, "SELECT value FROM meta WHERE key='metrics'"))
    assert metrics["auc"] > draft["full_auc"] + 0.1  # the game state says much more than the draft
    assert metrics["auc_min20"] > metrics["auc_min10"]  # and more as the game goes on
    assert metrics["brier"] < metrics["brier_const"]
    model = json.loads(_one(synthetic, "SELECT value FROM ingame_model WHERE key='model'"))
    assert model["features"][0] == "minute" and len(model["trees"]) > 10
    good = _one(synthetic, "SELECT wpa FROM item_wpa WHERE champion_id=100 AND item_id=? AND slot=1", GOOD_ITEM)
    bad = _one(synthetic, "SELECT wpa FROM item_wpa WHERE champion_id=100 AND item_id=? AND slot=1", BAD_ITEM)
    assert good > 0 > bad
    p, n = synthetic.execute("SELECT avg_p, games FROM item_wpa WHERE champion_id=100 AND item_id=? AND slot=1",
                             (GOOD_ITEM,)).fetchone()
    assert 0 < p < 1
    states = dict(synthetic.execute(
        "SELECT state, games FROM item_wpa_state WHERE champion_id=100 AND item_id=? AND slot=1", (GOOD_ITEM,)))
    assert states and set(states) <= {"behind", "even", "ahead"} and sum(states.values()) <= n


def test_item_wpa_by_enemy_comp(synthetic):
    # every synthetic champion is a Fighter -> every enemy team is AD-heavy, never AP-heavy
    q = "SELECT wpa FROM item_wpa_ctx WHERE champion_id=100 AND item_id=? AND slot=1 AND ctx='ad_heavy'"
    assert _one(synthetic, q, GOOD_ITEM) > 0 > _one(synthetic, q, BAD_ITEM)
    assert _one(synthetic, "SELECT count(*) FROM item_wpa_ctx WHERE ctx != 'ad_heavy'") == 0
    ctx = json.loads(_one(synthetic, "SELECT value FROM meta WHERE key='enemy_ctx'"))
    assert ctx["ad_heavy"] == 3 and 16 in ctx["healers"]


def test_comp_model_finds_planted_effect(synthetic):
    coef, se = synthetic.execute("SELECT coef, se FROM comp_model WHERE feature='no_ap'").fetchone()
    assert coef < -0.1 and coef + 2 * se < 0, (coef, se)
    dmg, ranged = synthetic.execute(
        "SELECT dmg_class, ranged FROM champ_profile WHERE champion_id=124 AND role='MIDDLE'").fetchone()
    assert (dmg, ranged) == ("AP", 1)
    assert _one(synthetic, "SELECT count(*) FROM champ_profile") >= 25


def test_econ_finds_resilient_champion(synthetic):
    rows = {(c, r): (econ, behind, n) for c, r, n, behind, _, _, _, econ, _ in
            synthetic.execute("SELECT * FROM champ_econ")}
    econ, behind, n = rows[BEHIND_CHAMP]
    assert behind > 0.6 * n, "mostly behind at 12"
    others = [v[0] for k, v in rows.items() if k[1] == "TOP" and k != BEHIND_CHAMP]
    assert econ > 5 and econ > max(others), (econ, others)


def test_lane_forecast(synthetic):
    gd = dict(((c, r), g) for c, r, g in synthetic.execute("SELECT champion_id, role, gd15 FROM lane_champ"))
    assert gd[BEHIND_CHAMP] < -900
    assert all(abs(v) < 400 for k, v in gd.items() if k[1] == "MIDDLE")
    vs = synthetic.execute("SELECT gd15, games FROM lane_matchup WHERE champion_id=? AND role='TOP'",
                           (BEHIND_CHAMP[0],)).fetchall()
    assert vs and all(g < -500 for g, _ in vs)


def test_lane_curve(synthetic):
    curve = dict(((e, m), gd) for e, m, gd in synthetic.execute(
        "SELECT enemy_id, minute, gd FROM lane_curve WHERE champion_id=? AND role=?", BEHIND_CHAMP))
    assert sorted({m for _, m in curve}) == list(range(2, 21, 2))
    assert abs(curve[(0, 2)]) < 300 and curve[(0, 10)] < -900, "1200 behind from minute 5"
    assert any(e for e, _ in curve), "matchup rows too"


def test_lane_fight(synthetic):
    rows = {(c, r, e): (n, kf, df, sk, sd, fb, fbd) for c, r, e, n, kf, df, sk, sd, fb, fbd in
            synthetic.execute("SELECT * FROM lane_fight")}
    n, kf, df, sk, sd, fb, fbd = rows[(*KILLER_CHAMP, 0)]
    # blue half of its games: planted solo kill + first blood; red half: nothing planted
    assert 0.4 < kf < 0.7 and 0.4 < fb < 0.7 and 0.4 < sk < 0.9, (kf, fb, sk)
    other = rows[(101, "TOP", 0)]
    assert kf > other[1] + 0.2 and fb > other[5] + 0.2, (other, kf, fb)
    # its lane opponents gave first blood and died first about as often
    victims = [v for (c, r, e), v in rows.items() if r == "TOP" and e == KILLER_CHAMP[0]]
    assert victims and all(v[2] > 0.3 and v[6] > 0.3 for v in victims)


def test_curve_finds_late_champion(synthetic):
    dev = dict((b, d) for b, d in synthetic.execute(
        "SELECT bucket, dev FROM champ_curve WHERE champion_id=? AND role='JUNGLE'", (LATE_CHAMP,)))
    assert dev[3] > 1.0 and dev[0] < -1.0, dev


def test_damage_class():
    from smartlol_plant.stats.comp import damage_class
    assert damage_class(["Mage", "Support"]) == "AP"
    assert damage_class(["Tank", "Fighter"]) == "AD"
    assert damage_class(["Fighter", "Mage"]) == "AP"
    assert damage_class(["Tank", "Support"]) == "tank"
    assert damage_class([]) == "AD"


def test_form_benchmarks(synthetic):
    db = synthetic
    assert _one(db, "SELECT count(DISTINCT metric) FROM champ_bench") >= 5
    # every frame has 7 cs per minute
    assert abs(_one(db, "SELECT avg(avg) FROM champ_bench WHERE metric='cs10'") - 70) < 0.5
    # the planted lane loser is ~1200 behind (shrunk a little towards the role)
    gd = _one(db, "SELECT avg FROM champ_bench WHERE metric='gd15' AND champion_id=? AND role=?", *BEHIND_CHAMP)
    others = _one(db, "SELECT avg(avg) FROM champ_bench WHERE metric='gd15' AND role='TOP' AND champion_id<>?",
                  BEHIND_CHAMP[0])
    assert gd < -900 and gd < others - 900
    # only blue TOP (participant 1) buys an item, at 12:05
    assert abs(_one(db, "SELECT avg(avg) FROM champ_bench WHERE metric='item1_min'") - 12.083) < 0.01
    d14 = _one(db, "SELECT avg(avg) FROM champ_bench WHERE metric='deaths14'")
    assert 0 < d14 < 1.5


def test_review_export(synthetic):
    from smartlol_plant.stats import review

    settings = BUILT["settings"]
    state = State(settings.db_path)
    state.upsert_own("p-me", "Me#EUW", "euw1")
    state.db.execute("UPDATE own_accounts SET puuid_hash='h0'")  # participant 1 (blue TOP) in every game
    path = review.build(state, settings.data_dir, now=0)
    db = sqlite3.connect(path)
    assert _one(db, "SELECT count(*) FROM games") == N_TIMELINE
    assert _one(db, "SELECT count(DISTINCT match_id) FROM wp") == N_TIMELINE
    # p_blue at the last minute separates winners from losers
    won = _one(db, "SELECT avg(w.p_blue) FROM wp w JOIN games g USING (match_id) WHERE w.minute=30 AND g.win=1")
    lost = _one(db, "SELECT avg(w.p_blue) FROM wp w JOIN games g USING (match_id) WHERE w.minute=30 AND g.win=0")
    assert won > 0.7 > 0.3 > lost
    n_swings = _one(db, "SELECT count(*) FROM swings")  # the biggest four, plus each side's first clear drop
    assert N_TIMELINE * review.SWINGS_PER_GAME <= n_swings <= N_TIMELINE * (review.SWINGS_PER_GAME + 2)
    assert _one(db, "SELECT count(*) FROM items WHERE slot=1 AND best_item_id=?", GOOD_ITEM) == N_TIMELINE
    # my own form rows only (one owner), lane metrics included
    assert _one(db, "SELECT count(DISTINCT owner) FROM form") == 1
    assert _one(db, "SELECT count(*) FROM form WHERE metric='cs10'") == N_TIMELINE
    assert abs(_one(db, "SELECT avg(value) FROM form WHERE metric='item1_min'") - 12.083) < 0.01
    db.close()


def test_tree_json_matches_lightgbm():
    import lightgbm as lgb
    import numpy as np

    from smartlol_plant.stats import ingame

    rng = np.random.default_rng(1)
    x = rng.normal(size=(3000, len(ingame.FEATURES)))
    y = (x[:, 2] + 0.5 * x[:, 3] + rng.normal(size=3000) > 0).astype(float)
    booster = lgb.train({**ingame.PARAMS, "min_data_in_leaf": 20}, lgb.Dataset(x, y), num_boost_round=30)
    model = json.loads(ingame.model_json(booster.dump_model()))
    for row in x[:50]:
        assert ingame.predict_json(model, list(row)) == pytest.approx(booster.predict(row[None, :])[0], abs=1e-9)


def test_item_classification():
    items = {
        "3031": {"gold": {"purchasable": True, "total": 3500}, "maps": {"11": True}, "tags": ["Damage"]},
        "1038": {"gold": {"purchasable": True, "total": 1300}, "maps": {"11": True}, "into": ["3031"]},
        "3006": {"gold": {"purchasable": True, "total": 1100}, "maps": {"11": True}, "tags": ["Boots"], "depth": 2},
        "1001": {"gold": {"purchasable": True, "total": 300}, "maps": {"11": True}, "tags": ["Boots"]},
        "2003": {"gold": {"purchasable": True, "total": 50}, "maps": {"11": True}, "tags": ["Consumable"]},
    }
    assert classify(items) == {"legendary": {3031}, "boots": {3006}}
