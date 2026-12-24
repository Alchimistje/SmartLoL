# M1: Stats engine and stats bundle

_Goal: turn the crawled Parquet data into a per-patch **stats bundle** (one SQLite file) the desktop client reads. It holds champion strength, synergy and counters, a draft win model, and WPA-ranked loadouts. Built on the NAS by the data plant._

## Decisions
- **Runs on the NAS** as part of the plant: `smartlol-plant bundle`, scheduled every 6 h.
  - The data is local there, the PC doesn't need to be on, and the Ryzen V1500B handles ~1–2M games/patch in DuckDB within minutes.
  - The stats job gets a 4 GB memory cap (the container 5 GB: the profile and review exports run next to a build); the crawler stays at 1 GB.
- **Draft model = additive log-odds** instead of an ONNX black box.
  - Structure: `logit P(blue wins) = b0 + Σ strength(champ, role) − Σ strength(enemy) + Σ synergy(pairs) − Σ enemy synergy + Σ counter(pairs) + β·rank`.
  - It's transparent (every recommendation splits into "why" terms for Haiku), runs in microseconds in Rust, and fits a bundle as plain tables.
  - A LightGBM baseline is trained only as a check. ONNX is saved for the in-game model (M3), where non-linearity matters.
- **Fitting:**
  - Strengths come from a weighted, L2-regularised logistic regression on sparse champ-role features.
  - Synergy and counter terms are a second stage: the residual log-odds of each pair vs. the base model, shrunk toward 0 by sample size (empirical Bayes, k≈games needed for half-trust).
- **Weighting:** each game is weighted by region (EUW 1.0, other Europe 0.7, other regions 0.5) and by rank closeness to Plat–Emerald (Gaussian on the rank ordinal, centre 21, σ 5).
  - Weights are config values, so they can be tuned later.
  - Filters: queues 420/440, no remakes, at least 1 known rank, `rank_avg` ≥ Gold IV.
- **WPA (Coachless definition):** `WPA(option) = mean(win − p_pre)` over the games with that option.
  - `p_pre` is the draft model's pre-game win probability for that player's team.
  - The result is shrunk toward 0 and reported with its standard error and game count.
  - Item WPA against in-game win probability comes in M3. M1 uses the pre-game baseline for all loadout choices.

## Bundle schema: `bundles/{patch}.sqlite` (+ `bundles/latest.json`)
| Table | Key | Columns |
|---|---|---|
| `meta` | key | patch, ddragon_version, built_ts, games, weighted_games, model metrics (logloss/AUC/Brier on holdout vs. baseline), weights config |
| `champions` | champion_id | key, name, tags (from Data Dragon) |
| `champ_role` | champion_id, role | games, wins, pick_rate, ban_rate, win_rate, strength (log-odds), blind_risk |
| `synergy` | champion_id, role, ally_id, ally_role | games, wins, delta (shrunk log-odds) |
| `counter` | champion_id, role, enemy_id, enemy_role | games, wins, delta (shrunk log-odds; lane = same role) |
| `model` | key | intercept, rank_coef, shrink_k |
| `loadout` | champion_id, role, kind, option | games, wins, pick_rate, win_rate, wpa, wpa_se |

`loadout.kind` takes these values:
- `keystone`: the keystone rune.
- `runes`: the full page, as a canonical key: `style:keystone,p1,p2,p3|sub:s1,s2|shards`.
- `spells`: the summoner spell pair, sorted.
- `start`: starting items, i.e. purchases in the first 60 s minus undos, sorted.
- `skill_max`: the order in which Q/W/E reach rank 5, e.g. `QEW`.
- `boots`
- `core1`, `core2`, `core3`: the first three completed legendary items, in order.
- `core_path`: those three together.

Rows with fewer than 20 games are dropped.

**Client contract:** a draft score is computed from these tables alone. Every table carries `games` so the UI can show its confidence.

## Client notes
- **Open a local copy, not the share.** SQLite can't open the bundle directly over SMB from Windows (`unable to open database file`), so the client must copy `bundles/{patch}.sqlite` locally first. Check `latest.json` to see whether a newer bundle exists.
- **Draft score for one team:**
  `side·(±1) + Σ strength(ally) − Σ strength(enemy) + pair_scale·(Σ synergy over unordered ally pairs − same for the enemy + Σ counter(ally vs enemy))`.
  - `synergy` rows are stored in both directions, so the client looks up one direction per pair.
  - `counter` is antisymmetric.
- **Profile file:** `profiles/profile.sqlite` (same copy-local rule) is rebuilt every 30 min by the plant.
  - It holds only own and duo data: `champ(owner 'me'|'duo', champion_id, role, games, wins, recent_games, recent_wins, last_ts, mastery_points, mastery_level, comfort)`. There's also a `role='ANY'` row per champion, which includes mastery-only champions.
  - `comfort` is a log-odds term to add to that player's pick: −0.15 for a never-played champion, decaying as `exp(−experience/15)`. Experience is the larger of games and mastery points/1500.
- **Known bias in M1 WPA (fixed in M3):** `core2`, `core3`, `core_path` and `skill_max` only exist in games that lasted long enough. Those games skew toward wins, so their WPA drifts slightly positive (≈ +0.006 to +0.01 on average). Only compare options *within* one kind, not across kinds. M3 replaces the pre-game baseline with in-game win probability at purchase time.

## Status (2026-12-01)
- First real bundle built on the NAS from 1,792 games, in 2 s.
- Spot checks look sane: Kai'Sa → Kraken Slayer first, Lethal Tempo, Q>E>W, Flash+Barrier. Pick rates sum to 2 per role.
- The holdout is still too small (266 games) for the model metrics to mean much yet.

## Code
`plant/src/smartlol_plant/stats/`:
- `dataset.py`: DuckDB → filtered, weighted game and participant frames.
- `items.py`: classifies items from Data Dragon.
- `draft_model.py`: base logistic fit, pair stage, holdout evaluation, and `p_pre` per game.
- `loadouts.py`: extracts runes, spells, start items, skill order, boots and core items, and computes WPA.
- `bundle.py`: writes the SQLite file atomically and updates `latest.json`.

The CLI command is `smartlol-plant bundle [--patch X]`. It's also scheduled in the runner, as a separate process so the crawler's memory isn't affected.

## Verification
1. Unit tests on synthetic games with a planted effect: a champion with a +10% edge, a synergy pair and a counter pair must be recovered with the right sign. Shrinkage must pull 3-game pairs to ~0.
2. Holdout metrics on real data: the draft model beats the "always 50%" and "champ-strength only" baselines on log-loss. Expect a small AUC (~0.55); the gain over baselines matters, not the absolute number.
3. Sanity queries: pick/ban rates sum correctly, WPA averages ~0 per champion-role, and well-known items top the core list for common champions.
4. The bundle builds on the NAS within the time and memory budget, and `latest.json` points to it.
