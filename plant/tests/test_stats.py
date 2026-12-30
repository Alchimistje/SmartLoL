"""Stats engine on synthetic games with planted effects."""

import json
import math
import random
import sqlite3

import duckdb
import numpy as np
import pyarrow as pa
import pyarrow.parquet as pq
import pytest

from smartlol_plant.config import Settings
from smartlol_plant.stats import bundle, draft_model, loadouts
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
THIRD_ITEM, FOURTH_ITEM = 3072, 3026
GOOD_PART, BAD_PART, SECOND_ITEM = 1038, 1036, 3033  # first back: two GOOD_PART, or one of each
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
    part = {"gold": {"purchasable": True, "total": 400}, "maps": {"11": True}, "into": [str(GOOD_ITEM)]}
    boots = {"gold": {"purchasable": True, "total": 1100}, "maps": {"11": True}, "tags": ["Boots"], "depth": 2}
    potion = {"gold": {"purchasable": True, "total": 50}, "maps": {"11": True}, "tags": ["Consumable"]}
    (static / "item.json").write_text(json.dumps({"data": {
        str(GOOD_ITEM): legendary, str(BAD_ITEM): legendary, str(SECOND_ITEM): legendary,
        str(THIRD_ITEM): legendary, str(FOURTH_ITEM): legendary,
        str(GOOD_PART): part, str(BAD_PART): part, "3006": boots, "2003": potion}}))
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

    def buy(ts, item, kind="ITEM_PURCHASED"):
        row = {"match_id": mid, "patch": "16.23", "ts": ts, "type": kind, "participant_id": 1}
        rows["events"].append(row | ({"item_id": item} if kind == "ITEM_PURCHASED" else {"before_id": item}))

    buy(10_000, BAD_PART)  # a start item: not the first back
    buy(4 * 60000, GOOD_PART)
    buy(4 * 60000 + 2000, BAD_PART)
    if good:  # undone and swapped in the same visit
        buy(4 * 60000 + 3000, BAD_PART, "ITEM_UNDO")
        buy(4 * 60000 + 4000, GOOD_PART)
    buy(4 * 60000 + 5000, 2003)  # potions don't count
    buy(6 * 60000, 3006)  # a later visit
    buy(18 * 60000, SECOND_ITEM)
    buy(23 * 60000, THIRD_ITEM)
    buy(27 * 60000, FOURTH_ITEM)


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


def test_options_picked_more_against_one_opponent(synthetic):
    # No matchup preference is planted in the synthetic games: nothing may be marked.
    assert _one(synthetic, "SELECT count(*) FROM loadout_vs") == 0

    con = duckdb.connect()
    con.execute("CREATE TABLE parts (match_id INT, participant_id INT, team INT, role VARCHAR, champion_id INT)")
    con.execute("CREATE TABLE opts (match_id INT, participant_id INT, champion_id INT, role VARCHAR,"
                " kind VARCHAR, option VARCHAR)")
    parts, opts = [], []
    for g in range(1000):
        enemy = 7 if g < 200 else 8 if g < 950 else 9
        # 60% steelcaps against 7, 20% against 8; always against 9, but that is only 50 games.
        steel = g % 5 < 3 if enemy == 7 else g % 5 < 1 if enemy == 8 else True
        parts += [(g, 1, 100, "TOP", 1), (g, 6, 200, "TOP", enemy), (g, 7, 200, "JUNGLE", 5)]
        opts += [(g, 1, 1, "TOP", "boots", "3047" if steel else "3111"), (g, 1, 1, "TOP", "keystone", "8010")]
    con.executemany("INSERT INTO parts VALUES (?, ?, ?, ?, ?)", parts)
    con.executemany("INSERT INTO opts VALUES (?, ?, ?, ?, ?, ?)", opts)
    rows = [r for r in loadouts.vs_opponent(con) if r[2] == 7]
    assert [r[:6] for r in rows] == [(1, "TOP", 7, "boots", "3047", 120)]
    assert rows[0][6] == pytest.approx(0.6) and rows[0][7] == pytest.approx(200 / 800)
    assert not [r for r in loadouts.vs_opponent(con) if r[2] == 9], "too few games"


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


def test_build_path_follows_the_first_item(synthetic):
    def get(first, kind):
        return {o: (n, share, wpa) for o, n, share, wpa in synthetic.execute(
            "SELECT option, games, share, wpa FROM build_path WHERE champion_id=100 AND role='TOP' "
            "AND first_item=? AND kind=?", (first, kind))}

    good, mixed = f"{GOOD_PART}x2", f"{BAD_PART}+{GOOD_PART}"  # same price: lowest id first
    back = get(0, "back")
    assert set(back) == {good, mixed}
    assert back[good][2] > back[mixed][2]
    assert sum(s for _, s, _ in back.values()) == pytest.approx(1.0)
    # in the sample the first back decides the first item, so each branch has one of the two
    assert set(get(GOOD_ITEM, "back")) == {good} and set(get(BAD_ITEM, "back")) == {mixed}
    assert set(get(GOOD_ITEM, "item2")) == {str(SECOND_ITEM)} == set(get(BAD_ITEM, "item2"))
    assert set(get(GOOD_ITEM, "boots")) == {"3006"}
    assert get(0, "item2") == {}, "without a first item, item_wpa has the later slots"
    late = get(GOOD_ITEM, "late")
    assert set(late) == {str(FOURTH_ITEM)} == set(get(BAD_ITEM, "late")), "the 4th item on, not the 3rd"
    assert late[str(FOURTH_ITEM)][1] == pytest.approx(1.0)
    keys = get(GOOD_ITEM, "keystone")
    assert set(keys) == {str(GOOD_KEYSTONE), str(BAD_KEYSTONE)}
    assert sum(s for _, s, _ in keys.values()) == pytest.approx(1.0)


def test_when_parts_and_boots_are_bought(synthetic):
    got = {(f, o): (n, s) for f, o, n, s in synthetic.execute(
        "SELECT first_item, option, games, share FROM build_path "
        "WHERE champion_id=100 AND role='TOP' AND kind='boots_at'")}
    # the sample buys boots at 6:00, the 1st item at 12:05
    for first in (0, GOOD_ITEM, BAD_ITEM):
        assert got[first, "before1"][1] == got[first, "before2"][1] == 1 and got[first, "never"][1] == 0
    assert got[0, "before1"][0] == got[GOOD_ITEM, "before1"][0] + got[BAD_ITEM, "before1"][0]


def test_parts_bought_ahead_and_against_an_opponent():
    import duckdb

    from smartlol_plant.stats import timing

    con = duckdb.connect()
    con.execute("""
        CREATE TABLE parts (match_id INT, participant_id INT, team INT, role VARCHAR, champion_id INT);
        CREATE TABLE buys_scored (match_id INT, participant_id INT, champion_id INT, role VARCHAR, item_id INT,
                                  slot INT, minute DOUBLE);
        CREATE TABLE ev (match_id INT, participant_id INT, ts INT, type VARCHAR, item_id INT, before_id INT)""")
    # 50 is made from 5 (from 6) and 7, 40 from 7: champion 1 buys 40 at 10:00 and 50 at 20:00.
    recipes = {50: {5, 6, 7}, 40: {7}, 5: {6}}
    prices = {5: 900, 6: 400, 7: 400, 50: 3000, 40: 3000}
    parts, done, ev = [], [], []
    for g in range(1000):
        enemy = 8 if g < 200 else 9
        parts += [(g, 1, 100, "TOP", 1), (g, 6, 200, "TOP", enemy)]
        done += [(g, 1, 1, "TOP", 40, 1, 10.0), (g, 1, 1, "TOP", 50, 2, 20.0)]
        buys = [(2, 7), (12, 7)]  # the first 7 went into 40, the second is on time
        if g % 10 < 7:
            buys += [(4, 6), (5, 5)]  # 70% have the 5 for 50 early, made from a 6
        elif g % 10 < 9:
            buys += [(9.5, 5)]  # with the item before it: not early
        else:
            buys += [(3, 5)]
            ev.append((g, 1, int(3.1 * 60000), "ITEM_UNDO", None, 5))
        ev += [(g, 1, int(m * 60000), "ITEM_PURCHASED", i, None) for m, i in buys]
    con.executemany("INSERT INTO parts VALUES (?, ?, ?, ?, ?)", parts)
    con.executemany("INSERT INTO buys_scored VALUES (?, ?, ?, ?, ?, ?, ?)", done)
    con.executemany("INSERT INTO ev VALUES (?, ?, ?, ?, ?, ?)", ev)
    paths, against = timing.rows(con, recipes, prices)
    assert [r[:7] for r in paths if r[3].startswith("early")] == [(1, "TOP", 0, "early2", "5>50", 700, 0.7)]
    assert against == [], "the same against everyone"
    # against 8 everybody has a 6 by minute 4
    con.execute("INSERT INTO ev SELECT DISTINCT match_id, 1, 240000, 'ITEM_PURCHASED', 6, NULL FROM parts "
                "WHERE match_id < 200")
    _, against = timing.rows(con, recipes, prices)
    assert [r[:6] for r in against] == [(1, "TOP", 8, "part", "6", 200)]
    assert against[0][6] == 1 and against[0][7] == pytest.approx(0.7)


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


def test_lane_phase(synthetic):
    rows = {(c, r, e, p): (n, k, d) for c, r, e, p, n, k, d in synthetic.execute("SELECT * FROM lane_phase")}
    fights = {(c, r, e): n for c, r, e, n in
              synthetic.execute("SELECT champion_id, role, enemy_id, games FROM lane_fight")}
    assert {k[3] for k in rows} == {0, 1, 2}
    assert all(fights[k[:3]] == v[0] for k, v in rows.items())  # every game counts in every phase
    # the planted solo kill falls in one phase, where the killer is clearly ahead
    lead = [rows[(*KILLER_CHAMP, 0, p)][1] - rows[(*KILLER_CHAMP, 0, p)][2] for p in range(3)]
    assert max(lead) > 0.3 and sorted(lead)[1] < 0.2, lead
    # one laner's kills are the other's deaths
    c, r = KILLER_CHAMP
    for (c2, r2, e, p), (_, k, d) in rows.items():
        if r2 == r and e == c:
            assert (rows[(c, r, c2, p)][1], rows[(c, r, c2, p)][2]) == (d, k)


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


def test_review_counts_a_game_once(synthetic, tmp_path):
    """Two accounts of one owner in a game, and the game in both stores: one row, and kills not doubled."""
    import shutil

    from smartlol_plant.stats import review

    src = BUILT["settings"].data_dir
    data = tmp_path / "data"
    shutil.copytree(src, data)
    state = State(tmp_path / "s.sqlite")
    state.upsert_own("p1", "Me#EUW", "euw1")
    state.upsert_own("p2", "Me2#EUW", "euw1")
    state.db.execute("UPDATE own_accounts SET puuid_hash = CASE puuid WHEN 'p1' THEN 'h0' ELSE 'h1' END")

    def export():
        db = sqlite3.connect(review.build(state, data, now=0))
        got = [[tuple(round(x, 9) if isinstance(x, float) else x for x in r)  # sums differ in the last digit
                for r in db.execute(f"SELECT * FROM {t} ORDER BY 1, 2, 3")] for t in ("games", "swings", "items")]
        db.close()
        return got

    before = export()
    assert len(before[0]) == N_TIMELINE and len(before[2]) > N_TIMELINE
    shutil.copytree(src / "parquet", data / "own" / "parquet")
    assert export() == before


def test_undone_purchases_were_never_bought():
    import duckdb

    from smartlol_plant.stats import loadouts

    con = duckdb.connect()
    con.execute("""
        CREATE TABLE games AS SELECT 'm' AS match_id;
        CREATE TABLE parts AS SELECT 'm' AS match_id, 1 AS participant_id, 10 AS champion_id, 'TOP' AS role,
            NULL::INT AS rune_keystone, NULL::INT AS rune_primary_style, NULL::INT[] AS rune_primary,
            NULL::INT AS rune_sub_style, NULL::INT[] AS rune_sub, NULL::INT[] AS rune_shards,
            NULL::INT AS spell1, NULL::INT AS spell2, 18 AS champ_level;
        CREATE TABLE events_raw (match_id VARCHAR, participant_id INT, ts INT, type VARCHAR, item_id INT,
                                 before_id INT, skill_slot INT, level_up_type VARCHAR)""")
    # A (100) bought and undone, B (200) instead; later A for real, C (300) bought, undone and bought again.
    for ts, kind, item in [(1, "P", 100), (2, "U", 100), (3, "P", 200), (50, "P", 100), (90, "P", 300),
                           (91, "U", 300), (92, "P", 300), (60, "P", 9), (61, "U", 9), (70, "P", 8)]:
        con.execute("INSERT INTO events_raw VALUES ('m', 1, ?, ?, ?, ?, NULL, NULL)",
                    [ts * 1000 * 60, "ITEM_PURCHASED" if kind == "P" else "ITEM_UNDO",
                     item if kind == "P" else None, item if kind == "U" else None])
    loadouts.build_options(con, {"legendary": {100, 200, 300}, "boots": {8, 9}})
    got = dict(con.execute("SELECT kind, option FROM opts").fetchall())
    assert got["core_path"] == "200>100>300"
    assert got["boots"] == "8"


def test_a_start_set_leaves_the_free_trinket_out():
    import duckdb

    from smartlol_plant.stats import loadouts

    con = duckdb.connect()
    con.execute("""
        CREATE TABLE games AS SELECT 'm' AS match_id;
        CREATE TABLE parts AS SELECT 'm' AS match_id, p::INT AS participant_id, 10 AS champion_id, 'MIDDLE' AS role,
            NULL::INT AS rune_keystone, NULL::INT AS rune_primary_style, NULL::INT[] AS rune_primary,
            NULL::INT AS rune_sub_style, NULL::INT[] AS rune_sub, NULL::INT[] AS rune_shards,
            NULL::INT AS spell1, NULL::INT AS spell2, 18 AS champ_level FROM range(1, 5) t(p);
        CREATE TABLE events_raw (match_id VARCHAR, participant_id INT, ts INT, type VARCHAR, item_id INT,
                                 before_id INT, skill_slot INT, level_up_type VARCHAR)""")
    # The same start with one trinket, two and none; the fourth player only took a trinket.
    starts = [[1056, 2003, 2003, 3340], [3340, 1056, 2003, 3340, 2003], [1056, 2003, 2003], [3340]]
    for pid, bought in enumerate(starts, 1):
        for ts, item in enumerate(bought):
            con.execute("INSERT INTO events_raw VALUES ('m', ?, ?, 'ITEM_PURCHASED', ?, NULL, NULL, NULL)",
                        [pid, 5000 + ts, item])
    loadouts.build_options(con, {"legendary": set(), "boots": set(), "trinkets": {3340}})
    got = con.execute("SELECT participant_id, option FROM opts WHERE kind = 'start' ORDER BY 1").fetchall()
    assert got == [(1, "1056+2003x2"), (2, "1056+2003x2"), (3, "1056+2003x2")]


def test_a_new_patch_waits_for_enough_games(tmp_path):
    from smartlol_plant.stats import bundle

    settings = BUILT["settings"]
    out = settings.data_dir / "bundles"
    kept = (out / "latest.json").read_text()
    try:
        bundle._publish(out, {"patch": "16.22", "file": "16.22.sqlite", "built_ts": 9, "games": 9})
        assert bundle.latest_info(out)["patch"] == "16.23", "never back to an older patch"
        (out / "latest.json").write_text('{"patch": "16.9", "file": "16.9.sqlite", "built_ts": 1, "games": 1}')
        with pytest.raises(bundle.NotEnoughGamesError, match="stay on 16.9"):
            bundle.build(settings, holdout_eval=False)
        assert bundle.latest_info(out)["patch"] == "16.9"
    finally:
        (out / "latest.json").write_text(kept)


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
        "3340": {"gold": {"purchasable": True, "total": 0}, "maps": {"11": True}, "tags": ["Trinket"]},
    }
    assert classify(items) == {"legendary": {3031}, "boots": {3006}, "gear": {3031, 1038, 3006, 1001},
                               "trinkets": {3340}}


def test_leftover_spill_files_are_removed(tmp_path):
    """A killed build can't clean up its spill files; the next one does, but not those of a running job."""
    import os
    import time

    from smartlol_plant.stats import dataset
    old, new, other = (tmp_path / n for n in ("duckdb_temp_1_storage.tmp", "duckdb_temp_2_storage.tmp", "keep.txt"))
    for f in (old, new, other):
        f.write_text("x")
    past = time.time() - dataset.STALE_TEMP_S - 60
    os.utime(old, (past, past))
    os.utime(other, (past, past))
    dataset.connect("1GB", tmp_path).close()
    assert not old.exists() and new.exists() and other.exists()
