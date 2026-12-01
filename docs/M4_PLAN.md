# M4: Post-game review

_Goal: after each game, show my win-probability curve, the moments that swung it, my item choices against the WPA-best option for each slot, a draft retrospective (predicted vs actual), and a short Haiku summary with 1–3 focus points._

## Data: `profiles/review.sqlite` (built by the plant, every 30 min with the profile)
Copy it locally, as with the bundle. It covers own and duo games with a timeline from the last 45 days, scored with the **current** bundle's in-game model.

| Table | Contents |
|---|---|
| `games(match_id, owner, start_ts, queue, duration_s, champion_id, role, team, win, kills, deaths, assists, cs, p_pre)` | One row per own/duo player in the game. `p_pre` = the draft model's win probability for that player's team. |
| `wp(match_id, minute, p_blue)` | Win probability per minute. For a red-side player, use `1 − p_blue`. |
| `swings(match_id, minute, delta_blue, kills_blue, kills_red, objectives)` | The 4 biggest minute-to-minute changes. `objectives` is e.g. `dragons:blue,towers:red`, where the colour is the team that **gained** it. Only team aggregates, no other players. |
| `items(match_id, owner, slot, item_id, minute, wpa, games, best_item_id, best_wpa, best_games)` | Slot 0 = boots, 1..6 = nth legendary. "Best" needs ≥ 50 games in `item_wpa`. `wpa` is null when the bundle has too few games for that champ/role/item. |

## Client work
- **Review view:** list the recent games, then show one game's WP curve with the swing minutes marked, the item table (mine vs best, with sample sizes), and draft predicted (`p_pre`) vs result.
- **Haiku summary:** send only these numbers plus champion and item names. Ask for 1–3 focus points that don't blame teammates. The system prompt holds the static part, so it can be prompt-cached.
- **Fallback:** without network, show the numbers without text. The Ollama fallback is draft-only, per GOALS.

## Status (2026-12-01)
- Plant side done and live: 112 games and 201 own/duo rows on the first real run, built in 72 s on the NAS.
- Spot check: a won red-side game ends at p = 0.96. The minute-10 swing (−0.21 for blue) shows grubs plus a 3–1 kill lead for my team.
