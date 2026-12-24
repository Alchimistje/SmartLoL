# M2 plan: desktop client skeleton

_Status: skeleton (2026-12-01). No real recommendations yet; the stats layer is a mock behind a trait until M1 ships the bundle schema and ONNX models._

## Goal
A small, fast companion window for the second monitor that knows, through official local APIs only, what is happening in the League client: who I am, who my duo/party is, the champ-select state and, while a game runs, the live scoreboard. It shows placeholder panels where M1/M3 recommendations will go.

## Stack
- **Tauri 2** (Rust core) + **Svelte 5 / TypeScript** via Vite, in `client/`.
- Plugins: `tauri-plugin-global-shortcut` (bindable toggle hotkey), `tauri-plugin-window-state` (position/size across restarts).
- Rust: `tokio`, `reqwest` + `tokio-tungstenite` over native TLS (Windows SChannel, no extra TLS stack), `serde`.
- Budget: < 150 MB RAM, ~0 % CPU idle. Nothing polls while idle except a lockfile check every 3 s when the League client is closed.

## Rust modules (`client/src-tauri/src/`)
| Module | Role |
|---|---|
| `lcu/lockfile.rs` | Parse `name:pid:port:password:protocol`. Locate it at `C:\Riot Games\League of Legends\lockfile`, else read the `LeagueClientUx.exe` command line through WMI (`Win32_Process.CommandLine`, an OS API, not memory reading) for `--app-port`, `--remoting-auth-token` and `--install-directory`. |
| `lcu/client.rs` | HTTPS REST to `127.0.0.1:<port>` with basic auth `riot:<token>`. The LCU cert is self-signed, so cert checks are skipped **only** for this loopback client. |
| `lcu/ws.rs` | WAMP 1.0 websocket. Subscribes (`[5, "OnJsonApiEvent_<path>"]`) to gameflow phase, champ-select session, lobby and current summoner. Initial state is fetched over REST after connect. On close it falls back to the lockfile watch and reconnects when the client comes back. |
| `lcu/model.rs` | Typed subsets of the LCU JSON and the **sanitized** views sent to the UI. |
| `live.rs` | Polls `https://127.0.0.1:2999/liveclientdata/allgamedata` every 2 s, only while the gameflow phase is `InProgress`. |
| `stats.rs` | `StatsProvider` trait; `BundleStats` (real) and `MockStats` (until a bundle is synced). Every number carries a sample size. |
| `bundle.rs` | Reads the M1 bundle (`schema_version` ≥ 1; v2 adds tables we don't use yet) and `profile.sqlite` into HashMaps on open. |
| `sync.rs` / `loader.rs` | Copies `latest.json` + bundle and the profile from the share into the app data dir (SQLite fails over SMB), on startup, every 30 min and on settings change; reads again only what changed. Opens the last local copies first, so there is advice before the NAS answers; retries every 1–5 min while the share is unreachable, and never syncs during champ select or a game. |
| `draft.rs` | Team logit (side + strengths + pair_scale·(synergy/counter)), pick Δwp vs an average filler (top 8, ≥ 30 games, blind-pick risk while the lane opponent is unknown, profile comfort), bans by pick_rate × threat, loadout = best WPA per kind (≥ 20 games). ~0.3 ms per update on the real bundle. |
| `ddragon.rs` | Item/spell/rune names per `ddragon_version`, cached in the app data dir. |
| `settings.rs` | JSON in the app config dir: hotkey, preferred monitor, stats bundle path (default `\\10.11.4.1\SmartLoLData\bundles\`). |
| `window.rs` | Show/hide without activation (`ShowWindow(SW_SHOWNOACTIVATE)`), monitor list, move-to-monitor. |

## Privacy and policy rules, enforced in Rust before data reaches the UI
- Since 24 December 2026 the in-game view does carry the names the game shows, for the scoreboard only (see "Other players" in GOALS.md). Champ select is still as described here.
- Other players: the UI receives only cell id, team, champion, hover, ban, role and spells. **No names, no PUUIDs, no summoner ids** for anyone but me and my party/duo. Live-game players are reduced to champion, team, level, KDA, CS and items; names are used only to mark "me"/"duo" and then dropped.
- Nothing is persisted about other players. Only settings are written to disk.
- Read-only: no LCU writes in M2 (no pick/lock/accept). The later rune/item-set import (goal 2) is a user-clicked action, never automatic.
- No timers, no hidden info, nothing drawn over the game: a normal window the user places on monitor 2.

## UI views (`client/src/`)
- **Idle**: connection state, logged-in account, party members, gameflow phase.
- **Champ select**: both teams (picks, hovers, bans), my role, duo highlighted, placeholder pick/ban suggestion and loadout panels (mock data with sample sizes).
- **In game**: scoreboard summary (champion/level/KDA/CS/items, me and duo highlighted), placeholder next-item and focus panels.
- **Settings**: hotkey capture, monitor picker, bundle path.
- Runs in a plain browser too (`npm run dev`) with fixture data, for UI work without League.

## Window behaviour
Compact (360×640), always on top, with a taskbar entry (so it can always be found). A global hotkey (default `Ctrl+Shift+L`) toggles it; showing uses no-activate so the game keeps focus. Window-state plugin restores position/size, so the window comes back on the monitor it was left on.

## Tests
`cargo test`: lockfile and command-line parsing, champ-select and live-client deserialization from synthetic fixtures (`src-tauri/tests/fixtures/`, fake names only), sanitization (no foreign names leak), WAMP event parsing. `npm run build` + `svelte-check` for the UI.

## M3 client (in-game model, docs/M3_PLAN.md)
- `ingame.rs`: parses `ingame_model.model` (LightGBM tree JSON) into an arena, `p_blue = sigmoid(sum of leaves)`, `x[f] <= t` goes left, NaN takes `m`. Matches `smartlol_plant.stats.ingame.predict_json` to 2e-16 on the real model (test `ingame_model_parity_with_python`, needs the share + plant venv or `SMARTLOL_PLANT_PY`).
- Features from Live Client `allgamedata` in model order (blue minus red). Buildings from `_T1_`/`_T2_` names, monsters signed by the killer's team, baron/elder/inhib windows 180/150/300 s, `spent_gold` from Data Dragon `gold.total`, `draft_z` from the draft team logit.
- Event feed = model input only: no countdowns, timers or respawn clocks are shown.
- UI: my team's win %, trend line (one point per ~6 s of game time, reset on a new game), next items from `item_wpa` at my next legendary slot (top 3 + best boots while none owned) with WPA ±se and n, highlighted while dead. Falls back to the pre-game core path with a v1 bundle.
- Focus prompts: 3+ deaths without a takedown, two deaths within 3 min, dead, and CS/min from minute 10 when below 85 % of the bundle's `cs_min_p50` for my champion/role (schema v3 columns, optional; not for supports).

## M4 client (post-game review, docs/M4_PLAN.md)
- `review.rs`: `review.sqlite` is copied from the profiles share next to `profile.sqlite` (same size/mtime stamp sync, offline = last copy) and loaded into memory (112 games: ~9 ms). Only `me`/`duo` rows are read.
- Review view (header button "Review"): recent games (result, champions, K/D/A, draft prediction), then per game: draft predicted vs result vs model at the end, WP curve for my team with the 4 swing minutes marked and listed (kills and objectives from my side), items vs the best WPA option per slot with sample sizes (null WPA = "too few games").
- `summary.rs`: optional Haiku (`claude-haiku-5-5`, effort low) focus points, 1–3 lines, on a button click only. Static system prompt with `cache_control` (over Haiku 5.5's 512-token minimum). Sends only numbers + champion/item names (no Riot IDs, no match id). Cached per match in `review_summaries.json`. Key from `ANTHROPIC_API_KEY` or `<app config dir>/anthropic_api_key.txt`; without key or network the view shows numbers only with the reason.

## M5 client (pool, alerts, scout, docs/M5_PLAN.md)
- `profile.sqlite` v2 (`meta.schema_version` ≥ 1 accepted): `pool` and `alerts` are optional tables, so a v1 profile (or one missing either table) loads with empty lists.
- **Pool view** (Idle, "Champion pool"): You/Duo tabs. Per role: the champions I play (`kind='played'`, up to 3, in pick order), then each `learn` row apart as "Worth learning" (usually one, rank 4; a role with fewer than 2 played champions can have learn rows at ranks 1–3 or only a learn row). Each line has the gain in win-probability points and the lane opponents it covers (`pool.covers` JSON ids → names).
- **Patch-alert banner**: alerts for the newest `new_patch` only (`16.9` < `16.10`), me first. Strength lines show `delta_wp` in points, `best_<kind>` lines show the old → new option. Shown above the views (not in game) until dismissed; Dismiss stores `dismissed_alert_patch` in settings, so it comes back on the next patch.
- **Pre-game scout** (champ select, "Enemy comp"): only revealed (locked) enemy champions, never hovers. Per champion: role inferred by `assign_roles`, damage class from `champions.tags` (Mage → AP; Marksman/Assassin/Fighter → AD; Tank → tank; Support → utility), and the typical first-legendary minute as the games-weighted `item_wpa.avg_minute` for slot 1. Comp damage mix = counts. No names, Riot IDs or other-player data; aggregates per champion only.
- Tested with fixture profiles (`add_profile_v2` in `tests/bundle_test.rs`) and the browser mock: the real profile is still v1 and alerts stay empty until the 16.24 bundle exists.

## Later
`ort` inference, multi-account profiles in SQLite, Haiku explanations, rune/item-set import.
