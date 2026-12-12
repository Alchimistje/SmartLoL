# M6: Auto-update, progress dashboard, icon-first UI

Scope agreed 2026-12-12. Summoner's Rift only; ARAM and the Clash planner stay out.

## 1. Auto-update from GitHub releases
The repo is private, so the update check needs a GitHub token on each PC.

- **Plugin:** `tauri-plugin-updater` (Rust side only; no JS permission needed).
  - `bundle.createUpdaterArtifacts: true`. The build then also writes `SmartLoL_<v>_x64-setup.exe.sig`.
  - `plugins.updater.pubkey` holds the public key. The private signing key lives outside the repo in `~/.tauri/smartlol.key`, and the build reads it from `TAURI_SIGNING_PRIVATE_KEY_PATH`.
  - Windows `installMode: "passive"`: a small progress window, no prompts.
- **Finding the update (Rust, `update.rs`):**
  1. Token: `SMARTLOL_GITHUB_TOKEN`, else the file `github_token.txt` in the config dir (same pattern as the Anthropic key), else `gh auth token` when the GitHub CLI is installed.
  2. `GET api.github.com/repos/Alchimistje/SmartLoL/releases/latest`, then pick the `latest.json` asset.
  3. Build the updater with that asset's API URL as the endpoint, plus the headers `Authorization: Bearer <token>` and `Accept: application/octet-stream`. These headers go on both the check and the download. The `url` in `latest.json` is the installer asset's API URL.
  4. Runs at startup and every 6 h, never while a game or champ select is running.
- **Client UI:**
  - A small banner: "SmartLoL 0.3.1 is ready — Restart to update". It installs only when you click.
  - Settings shows the version, the last check result and a "Check now" button.
  - With no token, Settings says how to add one: a fine-grained PAT with Contents: read on this repo only.
- **Release script, `deploy/release.ps1`:**
  1. Bump the three version files.
  2. `npx tauri build` with the signing key.
  3. Write `latest.json`: version, notes, `pub_date`, and `platforms.windows-x86_64` = {signature, url}.
  4. `gh release create` with the exe, the `.sig` and `latest.json`.
  5. Upload first, then patch the `url` in `latest.json` with the real asset id.

## 2. Progress dashboard
A new header view, **Progress**. Its data comes from what the client already syncs: `review.sqlite` `games` and `form`, and `profile.sqlite` `games`. No plant change is needed.
- **Chart:** win rate, CS/min vs benchmark, deaths/game and GD@15 as rolling 10-game averages over time, for me (plus duo as an option). Each point shows its game count.
- **Per week:** games, win rate, most-played champion and role.
- **Trend tiles:** for each metric, last 20 games vs the 20 before, with an arrow.
- **Focus points:** the Haiku focus points stored per game. Each one shows whether the next games improved on the metric it named, when it maps to one (CS, deaths). Otherwise it's just listed.
- Filters: role and queue (Solo/Flex/All).

## 3. Icon-first UI polish
- **Lane icons:** our own inline SVGs (top/jungle/mid/bottom/support), coloured by `currentColor`, shown everywhere a role is written today: pick list, team strip, matchup, duo, form, pool, review.
- **Less text:**
  - Labels become icons with a tooltip: role, win/loss, gold, kills, deaths, CS, time, sample size.
  - Sentences become numbers plus an icon.
  - Section headers shrink to an icon plus one word.
- **Header:** view buttons become icons with tooltips.
- Keep sample sizes visible (a success criterion), as a small `n` badge.
- Check every view in the browser preview with the fixtures, before and after.

## Order
Auto-update and the progress dashboard are independent. UI polish comes last so it also covers the new dashboard.

## Status (2026-12-12)
- Auto-update: done. The first updater build is 0.3.0. Each PC needs a GitHub token, or a signed-in `gh` CLI.
- Added: a branching build path (draft and in game, tracked against the inventory), and upgraded quest boots now count as the base boots.
- Icon-first UI, first pass done:
  - lane icons in every view;
  - icon header;
  - footnotes moved into ⓘ tooltips;
  - loadout labels moved into tooltips.
- Progress dashboard: proposed as its own session (`progress-dashboard`), not started yet.
