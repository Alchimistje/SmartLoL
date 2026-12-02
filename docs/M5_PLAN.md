# M5: Pool builder, patch alerts, scout

## Data (in `profiles/profile.sqlite`, schema v2, rebuilt every 30 min by the bundler)
| Table | Contents |
|---|---|
| `pool(owner, role, rank, champion_id, kind, gain_wp, blind_wp, covers)` | Per owner (me/duo) and role, a 3-champion pool in pick order. `kind` is `played` (≥ 3 own games in the role) or `learn` (one of the 3 strongest champs in the role, scored with the new-champion comfort penalty). `gain_wp` is the win-probability points the champion adds to the pool's matchup coverage. `blind_wp` is its average over lane opponents. `covers` is a JSON list of the most-picked lane opponents it answers better than the rest of the pool. |
| `alerts(owner, champion_id, role, kind, old, new, delta_wp, games, old_patch, new_patch)` | Champions I or my duo play (≥ 5 games in the role) whose strength moved by ≥ 0.06 log-odds (`kind='strength'`, `delta_wp` in points), or whose best keystone/spells/boots/core1/skill_max changed (`kind='best_<kind>'`, old/new option keys). Empty until a second patch's bundle exists, which is 16.24. |

Pool objective: `Σ_enemy pick_rate · max_{c ∈ pool} (strength(c) − strength(e) + counter(c vs e) + comfort(c))`, grown greedily. Counter terms come from the bundle and are already shrunk toward 0 for small samples. Until the draft data is larger, pools lean on strength and comfort.

## Client work
- **Pool view** (settings or idle screen): per role, my 3 champions, played vs learn, the gain and the opponents each one covers. The same for my duo.
- **Patch alerts:** on the first launch after a new bundle patch, a small banner lists my changed champions: "Kai'Sa BOTTOM +1.8 pts; best core1 Kraken Slayer → Statikk Shiv". Show it once per patch and keep a dismiss flag in settings.
- **Pre-game scout, champions and comps only:** in champ select, once enemy picks are revealed, show each enemy champion's typical first-item minute (`item_wpa.avg_minute` for slot 1) and the enemy comp's damage mix from the `champions` tags. No player names or histories (privacy rule).

## Status (2026-12-02)
- Plant side done: `stats/pool.py` and `stats/alerts.py`, with tests (rock-paper-scissors pool coverage, alert thresholds, duo filtering).
- Patch alerts get their first real data with 16.24.
