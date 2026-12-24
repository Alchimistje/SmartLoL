# SmartLoL: Goals

_Status: agreed 2026-12-01. This is the reference every milestone is planned against._

## Context
SmartLoL is a personal League of Legends AI coach that combines:
- **Coachless**: builds ranked by WPA (Win Probability Added = win rate − predicted win probability before the decision), with build paths that adapt to the game,
- **iTero premium**: draft help covering synergy, counters and mastery, updated at every pick/ban,
- **WaveClear**: in-game mental/focus coaching plus a post-game debrief.

This document defines what SmartLoL is, what it will and will not do, and how it is built.

## Decisions
| Topic | Decision |
|---|---|
| Audience | Personal tool, runs only on your PC. Not public, no monetization. |
| Riot key | **Personal API key.** Production keys need a public product (site, ToS, privacy policy), so this tool won't get one. Don't pool friends' keys: that breaks Riot policy. |
| Data volume | As much as possible. The rate limit applies per region, so we crawl **Europe, Americas, Asia and SEA in parallel** at ~100 requests/2 min each. That works out to about 1–2M ranked SR games per patch. Plus your own games. |
| Data focus | EUW, Gold+ (you're Plat/Emerald). All regions add volume; EUW Plat–Diamond gets the highest weight. |
| Queues | Every Summoner's Rift 5v5 draft queue: Solo/Duo, Flex, Normal Draft, Clash/5-stack. |
| Duo/team | Draft and build advice for your duo (found through the LCU party API, mastery included) and build advice for every teammate based on their champion. |
| In-game scope | Live build/rune adaptation and mental/focus coaching. Deep coaching happens post-game. No macro calls, no timers, no hidden info. |
| AI | Hybrid. Our own models compute the numbers (win probability, WPA, synergy/counter). **Claude Haiku 5.5** (`claude-haiku-5-5`) explains them. During draft only, a local Ollama model is the fallback. Nothing uses the GPU in-game. |
| Delivery in-game | Window on the second screen, toggled by a bindable global hotkey. It remembers position/size and never steals focus from the game. |
| Multiple accounts | You can link several of your own accounts (Riot ID, any region). Their games, mastery and recent form are **stacked into one profile**, which drives comfort, pool and post-game stats. The same goes for your duo's accounts. Each linked account can be switched on or off and weighted, e.g. lower weight for an alt you play in lower elo. |
| Other players | **Never part of a calculation:** another player's rank, recent performance or mains must not change any advice, win chance or build (changed 24 December 2026; before that nothing about them was shown at all). Showing player info where it's convenient is fine. Only you and your duo count in the numbers. Champ select stays anonymous, because Riot forbids revealing players there. |
| Stack | Pick the most stable, lightweight and fast option (see Architecture). |

## Riot policy guardrails (Oct 2026 update + memory-access block)
- Allowed: the official APIs only. That means the LCU (champ select, lobby, rune/item-set import), the Live Client Data API (`127.0.0.1:2999`) and the Riot Web API (match-v5, timeline, league, mastery). No memory reading.
- Forbidden: exposing hidden info, automating actions (no auto-pick or auto-lock), drawing conclusions for the player mid-game about plays, enemy ult/summoner timers, MMR/ELO calculators, de-anonymizing players in ranked champ select.
- Build/rune suggestions during the game are accepted practice (Porofessor and Blitz do this). Macro calls stay out.

## Product goals (v1)
1. **Draft coach.** Recommendations update on every champ-select event (hover, pick, ban, trade):
   - Pick suggestions ranked by Δ win probability, built from champion/role strength, synergy with picked allies, counters vs revealed enemies, **mastery/comfort** (your games, mastery and recent form on the champ, scaled by how hard that champion is to learn), and **blind-pick risk** (how counterable the champ is if picked early).
   - Ban suggestions: the threats to your comp and your lane, weighted by pick rate.
   - Flex-pick awareness and role-swap hints for the duo.
   - Team-comp read: damage profile AP/AD/true, engage, peel, scaling curve, win condition.
   - Haiku gives a short "why" for the top 3. Ask follow-up questions in a chat box.
2. **Full loadout, ranked by WPA** for the chosen champ in this matchup and comp:
   - Runes (primary/secondary/shards), summoner spells, starting items, skill order, first back and core build path.
   - **One-click import** of the rune page, summoner spells and item set into the client through the LCU (allowed; not auto-locked).
3. **Dynamic build path in-game.** The next 1–2 items are re-ranked by contextual WPA from the live scoreboard: gold, your items, enemy items, KDA/levels and the enemy comp's healing, shields, tankiness and AP/AD mix. Shown in the hotkey window, highlighted when you're dead or in base.
4. **Mental/focus coach in-game.** Tilt signals: death streaks, deaths in a short window, CS/min vs a benchmark for your rank and champion. Short reset prompts between deaths. Never says what play to make.
5. **Post-game review.** Win-probability timeline of your match with the biggest swing moments, your item timings and choices vs the WPA-optimal ones, draft retrospective (predicted vs actual), and a Haiku summary with 1–3 focus points for next game.
6. **Extras in v1:**
   - Champion pool builder: a 2–3 champ pool per role that covers each other's bad matchups.
   - Pre-game scout, champions and comps only: enemy power spikes, matchup tips, their win condition.
   - Patch-change alerts: your champions or items whose WPA moved, from patch diffs.

7. **Multi-account profile.**
   - Add accounts by Riot ID (account-v1 → PUUID). The account you're logged into is detected through the LCU.
   - The profile merges match history (deduplicated by match ID), mastery points/levels (summed, with the highest level kept) and per-champion games, win rate and recent form.
   - A per-account toggle and weight, plus a "rank context" for each account so stats from alt elos are normalized.
   - Your duo gets a profile the same way.
   - Profiles are stored locally in SQLite and refreshed after each game and on demand.

### Baseline features (assumed)
Summoner spells, rune shards, skill order, starting items, first-back targets, Data Dragon/CommunityDragon static data with auto patch detection, rune/item-set import, role detection, and a confidence indicator (sample size) next to every number. Low-sample combos are shrunk toward priors (Bayesian smoothing) instead of showing noisy 100% win rates.

### Later roadmap (not v1)
Jungle clear/path suggestions (from timeline positions), Clash scrim planner across five friends' pools, a local replay/VOD bookmark list at swing moments, a progress dashboard (focus points over time), and ARAM builds.

## Non-goals
Public release, ads, enemy player stalking, MMR estimates, auto-pick/auto-lock/auto-accept, macro/objective calls, timers, overlays drawn on top of the game.

## Architecture (lightweight and fast)
- **Desktop client: Tauri 2 (Rust core) + Svelte UI.** About 10 MB installed and under 150 MB RAM.
  - Rust handles the LCU websocket (lockfile auth), Live Client polling (every ~2 s, only while a game is running), the global hotkey and window-state persistence, and SQLite caches.
  - Model inference runs through ONNX Runtime (`ort` crate) on CPU in a few ms, so no Python process runs during a game.
- **Data plant: Python in Docker on the always-on QNAP NAS (x86_64).** Data lives on the `SmartLoLData` share, which has no snapshots. See [M0_PLAN.md](M0_PLAN.md).
  - Async rate-limit-aware crawler, one worker per region cluster, seeding from league-v4 ladders Gold→Challenger.
  - Stores match-v5 + timeline as Parquet, queried with DuckDB. Retention: current patch + 2 previous, with raw JSON kept for all of them.
  - Training: LightGBM/logistic models exported to ONNX, and a per-patch **stats bundle** (SQLite) that the client hot-loads.
  - Training runs on the NAS, or on the PC when it's idle (decided in M1).
- **Models:**
  1. Pre-game win model: draft + rank → P(win), with pairwise synergy/counter terms. Draft-only prediction is inherently weak (AUC ~0.55–0.60), so recommendations lean on Δ, not on absolute numbers.
  2. In-game win model: per-minute timeline frame → P(win).
  3. WPA tables (item/rune/spell/skill order × champ × role × context bucket), computed against model 2 or model 1.
  4. Comfort curve: win rate vs games played per champion.
- **LLM layer:** Haiku 5.5 through the Anthropic API, with prompt caching on the static champion/item context. Local Ollama fallback in draft only. Haiku gets the computed numbers and must not make up stats.

## Success criteria
- A draft update produces new recommendations in under 300 ms (LLM text can stream in afterwards).
- In-game client CPU use under 1% and no measurable FPS impact. The hotkey toggle never takes focus away from the game.
- Models are retrained within 48 h of a new patch. Every number on screen shows its sample size.
- The in-game win model has a Brier score better than baseline and is calibrated within ±3%.

## Milestones
- **M0** Foundations: repo layout, static data/patch sync, crawler with rate limiter, Parquet store.
- **M1** Stats engine: role/champ strength, synergy/counter matrices, pre-game model.
- **M2** Multi-account profiles, draft coach in the client (LCU), loadout + import, Haiku explanations.
- **M3** In-game model + WPA tables, hotkey window with dynamic build and focus coach.
- **M4** Post-game review.
- **M5** Pool builder, scout, patch alerts.

## Interpretations and notes
- The pre-game scout covers **champions and comps only**, never enemy players. The owner's and duo's own mastery/history are still used.
- Before you install a Riot key, register it as a personal-key product on the developer portal. Keep the key in the OS keychain, not in the repo.

