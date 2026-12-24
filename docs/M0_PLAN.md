# M0: Foundations (data plant)

_Goal: a crawler that runs 24/7 on the QNAP NAS and fills a clean, queryable match store with as much data as the personal Riot key allows, focused on EUW Gold+. No models and no desktop client yet._

## Decisions
| Topic | Decision |
|---|---|
| Host | QNAP NAS (x86_64), Docker via Container Station. Deployed over **SSH + `docker compose`**. |
| App/config | `S:\smartlol\` = `/share/Container/smartlol/` holds code, state DB, secrets and logs. |
| Data | A new share **`SmartLoLData`** with snapshots off (settings below) = `/share/SmartLoLData/`. Not `Q:\SmartLoL`, because Q has snapshots enabled. |
| Raw JSON | Kept for **all retained patches** (current + 2 previous). |
| Queues crawled | Ranked Solo 420 and Flex 440, where rank is known. Normal Draft 400 comes only from your own accounts. |
| Language | Python 3.13 managed by `uv`. Libraries: `httpx`, `pyarrow`, `duckdb`, `zstandard`, `pydantic-settings`, `typer`. Dev tools: `ruff`, `pytest`, `respx`. |

## Share settings for `SmartLoLData`
Create it in Control Panel → Shared Folders (QTS) or Storage & Snapshots (QuTS hero).

| Setting | Value | Why |
|---|---|---|
| Name | `SmartLoLData` | |
| Snapshots | **Off**, no schedule | Data churns ~100 GB per patch and can be re-crawled. QTS takes snapshots per volume, so if this share would sit on a snapshotted volume, make it its own thin volume or "snapshot shared folder". On QuTS hero each folder is its own dataset, so just leave its schedule empty. |
| Size/quota | Thin, **600 GB** quota | Estimate is ~3 × 110 GB raw + ~60 GB Parquet ≈ 400 GB, plus headroom. |
| Recycle Bin | **Off** | Otherwise every rotated-out patch lands in the recycle bin. |
| Compression (QuTS hero) | Off, or LZ4 | Files are already zstd/Parquet-compressed. |
| Deduplication (QuTS hero) | **Off** | No gain, and it costs a lot of RAM. |
| Block size (QuTS hero) | 128K (largest the wizard offers) | The files are large and written sequentially. |
| SSD read cache (QuTS hero) | On | Speeds up DuckDB reads. |
| Fast clone, WORM | Off | Not needed. |
| ZIL sync mode (QuTS hero) | Standard | Write volume is low. Avoids losing data the state DB already counts as saved if the power cuts out. |
| Encryption | Off | Public game data. |
| Media/Qsirch/Qfiling indexing, antivirus | **Exclude** this share | Indexers would crawl the data constantly. |
| Backup (HBS3) | **Exclude** | Re-crawlable. Only `S:\smartlol\state` is worth backing up. |
| Access | Your user RW over SMB, to map it as a drive on the PC for DuckDB queries | |

## Setup (I drive, you confirm each step)
1. **Git:**
   - `git init` in `C:\Projects\SmartLoL`.
   - `.gitignore` covering secrets, `.venv` and data.
   - A private GitHub repo `SmartLoL` on account Alchimistje, created with `gh repo create --private`.
2. **Riot key:**
   - Open developer.riotgames.com in the browser pane. **You sign in** (I never type passwords).
   - I fill in Register Product → *Personal API Key* with a description: a personal draft/build coach for your own use, using match-v5, league-v4, account-v1 and champion-mastery-v4. You approve before I submit.
   - Until it's approved, we use the 24-hour development key.
3. **NAS:**
   - You enable SSH (Control Panel → Network & File Services → Telnet/SSH) and create `SmartLoLData` with the settings above.
   - I generate an SSH key on the PC. Its public key goes into `/etc/config/ssh/authorized_keys`, the location that survives a reboot on QNAP.
   - I create `S:\smartlol\{app,state,secrets,logs}`.
   - The key file goes in `S:\smartlol\secrets\riot_api_key` and is never committed.

## Repo layout
```
SmartLoL/
  docs/                      GOALS.md, M0_PLAN.md
  plant/                     Python data plant (uv project)
    pyproject.toml
    src/smartlol_plant/
      config.py              settings (env + secrets file), paths, regional weights
      riot/routing.py        platform → region map (euw1,eun1,tr1,ru,me1→europe; na1,br1,la1,la2→americas; kr,jp1→asia; oc1,sg2,tw2,vn2→sea)
      riot/ratelimit.py      per-routing-value token buckets, built from X-App-/X-Method-Rate-Limit headers
      riot/client.py         async httpx client: retries, Retry-After on 429, 5xx backoff, re-reads key file on 401/403
      staticdata/ddragon.py  versions.json, champion/item/runesReforged/summoner JSON per version (+ CommunityDragon later)
      crawl/ladder.py        daily ladder snapshot: league-exp-v4 Gold–Diamond + master/GM/challenger → puuid→tier table
      crawl/frontier.py      player queue: tier-weighted sampling, per-player cooldown, region weights
      crawl/worker.py        one worker per region cluster: match ids → match → timeline
      store/raw.py           append-only hourly batches *.jsonl.zst (no millions of small files)
      store/extract.py       JSON → Parquet rows (schemas below), buffered flush every ~2,000 matches
      store/state.py         SQLite: seen_matches, players, ladder, patches, crawl_stats
      maintenance.py         patch detection, Parquet compaction, retention GC (keep 3 patches)
      cli.py                 smartlol-plant run | static | ladder | crawl | extract | compact | gc | status
    tests/                   unit tests + fixture match/timeline JSON
    Dockerfile               python:3.13-slim + uv, non-root
  deploy/nas/
    compose.yml              service `plant`: restart unless-stopped, mem 1 GB, log rotation, healthcheck
    deploy.ps1               robocopy code to S:\smartlol\app, then ssh `docker compose up -d --build`
  client/                    (M2, empty)
```

## Crawler design
- **Rate budget:** the personal key allows 20 req/1 s and 100 req/2 min **per routing value**.
  - Match calls use the 4 regional budgets (≈72k req/day each).
  - Ladder calls use the per-platform budgets, which are separate, so the ladder never slows the match crawl.
  - The limiter reads the limits from response headers. A production key would therefore just work if we ever got one.
  - Target: 429s below 0.1%.
- **Seeding and rank:**
  - The daily ladder snapshot gives a puuid→tier map. League entries carry `puuid` now; `summonerId` is gone.
  - Each match's rank is the average of the participants we know, stored as `rank_avg` + `rank_known`. This costs no extra calls.
- **Sampling:**
  - Within each cluster, EUW gets ~70% of the Europe budget.
  - Tiers are weighted to oversample Plat–Diamond, with Gold and Master+ as support.
  - Players have a 3-day re-visit cooldown. Match IDs are deduplicated in SQLite.
- **Per match:** ids (1 call per ~20 new matches), match (1) and timeline (1) ≈ **2.05 calls**. That works out to ~33k matches/day per cluster, **~1.8M per 2-week patch**.
- **Patches:**
  - The `gameVersion` → patch (`16.23`) is detected from new matches.
  - On a new patch, `static` sync runs and the crawl uses `startTime` = patch start, so the old patch gets no more budget.
- **Own accounts:** a priority queue crawls your linked accounts' full histories, all SR draft queues. The account list comes in M2. For now it's a config list of Riot IDs.

## Storage layout (`/share/SmartLoLData`)
```
static/{ddragon_version}/        champion.json, item.json, runesReforged.json, summoner.json
raw/{patch}/{region}/matches-YYYYMMDDHH.jsonl.zst
raw/{patch}/{region}/timelines-YYYYMMDDHH.jsonl.zst
parquet/{table}/patch={patch}/region={region}/part-*.parquet
```
| Table | Grain | Key columns |
|---|---|---|
| `matches` | 1 per game | match_id, patch, platform, queue, start_ts, duration, winner_team, rank_avg, rank_known |
| `participants` | 10 per game | match_id, puuid_hash, team, role (teamPosition), champion_id, win, summoner spells, rune page + shards, final items, KDA, gold, cs, damage, vision |
| `bans` | ≤10 per game | match_id, team, pick_turn, champion_id |
| `frames` | per minute × participant | match_id, minute, participant, gold_total, gold_current, xp, level, cs, jungle_cs, x, y |
| `events` | per event | match_id, ts, type (ITEM_PURCHASED/SOLD/UNDO, SKILL_LEVEL_UP, CHAMPION_KILL, ELITE_MONSTER_KILL, BUILDING_KILL, WARD_PLACED…), participant, item_id, skill_slot, killer/victim/assists, monster/building type |

Privacy: `puuid_hash` (salted SHA-256) is stored instead of the raw PUUID in the Parquet tables. The raw PUUID only lives in the crawl state DB, and Riot IDs are never stored. The raw JSON files are scrubbed the same way before they are written (since 24 December 2026). Your own accounts are flagged by a separate local mapping.

## Testing and verification
1. **Unit tests** (`uv run pytest`):
   - Rate limiter: header parsing, bucket math, 429 with Retry-After.
   - Routing map and patch parsing.
   - `extract`: fixture match/timeline JSON → expected rows per table.
   - Retention GC on a temp directory.
2. **Local smoke test (PC, dev key):**
   - `smartlol-plant static`
   - `ladder --platform euw1 --tier DIAMOND --pages 1`
   - `crawl --region europe --max-matches 50 --data-dir <scratch>`
   - Then DuckDB: `select count(*) from 'parquet/matches/**/*.parquet'` = 50, and a pick-rate query per role.
3. **NAS deploy:** `deploy.ps1`, then `docker compose ps` shows healthy and `smartlol-plant status` reports per-region throughput, 429 count, matches per patch and disk use.
4. **24 h acceptance:**
   - ≥25k matches per cluster per day.
   - 429 rate below 0.1%.
   - The container survives a NAS reboot (unless-stopped).
   - No snapshot growth on the new share.
   - DuckDB queries work from the PC over SMB.

## Out of scope for M0
Models, the stats bundle, the desktop client, LLM, multi-account UI (M1–M2).
