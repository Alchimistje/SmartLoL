# M3: In-game model, item WPA, hotkey window

_Goal: during a game, the second-screen window shows a live win probability, re-ranks the next 1–2 items by contextual WPA, and gives neutral focus prompts. Everything comes from the official Live Client Data API (`https://127.0.0.1:2999/liveclientdata/allgamedata`, polled every 2 s while in game)._

## Decisions
- **Model format: LightGBM tree JSON, not ONNX.** About 300 shallow trees (15 leaves each) as plain JSON in the bundle. The Rust client walks them directly in microseconds, so it needs no `ort` runtime: smaller install, nothing native to load. The plant's `ingame.predict_json` is the reference evaluator, and a test checks that it matches LightGBM exactly.
- **Only features the Live Client API can also produce.** This rules out gold diff (only your own gold is visible live), so the model uses **spent gold** (= item value) instead. Timeline: `total_gold − current_gold`. Live: the sum of Data Dragon `gold.total` over each player's items.
- **Item WPA at purchase time** replaces M1's pre-game baseline for items: `wpa = mean(win − p_ingame(minute of purchase))`, with out-of-fold predictions (2 folds) so no game scores against a model trained on itself. This removes M1's late-item bias. `slot` 0 = boots, 1..6 = nth completed legendary.
- **No timers or hidden info.** Objective counts and "buff active" flags come from events the client itself shows in the public event feed. They are model inputs only and are **never displayed** as countdowns.

## Bundle additions (schema v2)
| Table | Contents |
|---|---|
| `ingame_model(key, value)` | `model`: JSON `{"features":[...], "trees":[node]}`. A node is either `{"v": leaf}` or `{"f": feature_idx, "t": threshold, "d": "<=", "m": default_left, "l": node, "r": node}`. `metrics`: holdout logloss, brier, brier_const, auc, auc_min10/20/30, calibration_max_gap, games, frames. `features`: the feature list. |
| `item_wpa(champion_id, role, item_id, slot, games, wins, wpa, wpa_se, avg_minute)` | Rows with fewer than 20 games are dropped. |

Prediction: `p_blue = 1 / (1 + exp(−Σ tree leaf values))`. Go left when `x[f] <= t`; when x is NaN, take the default direction `m`. For a red-side player, use `1 − p_blue`.

## Features (blue minus red unless noted)
| Feature | Live Client source |
|---|---|
| `minute` | `gameData.gameTime / 60` (as a fraction is fine; training used whole minutes) |
| `draft_z` | The draft model's log-odds for blue at lock-in (M1 bundle formula) |
| `kills` | Kill count per team (`scores.kills` summed) |
| `spent_gold` | Σ item `gold.total` (Data Dragon) over each team's inventories |
| `levels` | Σ `level` |
| `cs` | Σ `scores.creepScore` |
| `towers`, `inhibs` | Count of `TurretKilled` / `InhibKilled` events, by the team whose structure fell. The event name says which (`Turret_T1_…` = blue's) |
| `inhibs_down` | Inhibitors killed in the last 300 s (same sign convention) |
| `dragons`, `elder`, `barons`, `heralds`, `grubs` | `DragonKill` (with `DragonType` Elder → `elder`), `BaronKill`, `HeraldKill`, `HordeKill`. The killer's team comes from `KillerName` → that player's team |
| `baron_active`, `elder_active` | Baron killed in the last 180 s / elder killed in the last 150 s (+1 blue, −1 red) |
| `blue_dragons`, `red_dragons` | Non-elder dragon counts per team (not a diff; soul race) |

## Client work (M2 session, Rust)
1. Parse `ingame_model` once per bundle load. Evaluate it on every Live Client poll and show the win probability with a small trend line.
2. Next items: for my champion/role, find my next legendary slot (count my completed legendaries). Rank `item_wpa` rows for that slot by `wpa` and show the top 2–3 with games and ±se. Highlight them while I'm dead (`isDead`). The API has no position, so "in base" can't be detected.
3. Later: re-rank by enemy-comp context (antiheal vs healing, armor vs AD-heavy). Needs a context column in `item_wpa`, which is planned for after the first real-data check.
4. Focus coach: death streaks, deaths within 3 min of each other, and CS/min vs `champ_role` benchmarks. Short neutral prompts, never play calls.

## Status (2026-12-01)
- Plant side done: `stats/ingame.py`, bundle v2, tests with planted effects (game state beats draft by AUC > +0.1, item WPA signs recovered, tree JSON identical to LightGBM).
- Real-data metrics: see the bundler log / `ingame_model.metrics` after the next build.
