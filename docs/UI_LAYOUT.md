# Client layout rules

Reference apps studied (2026-12-02): iTero (draft suggestions + analysis screens), Blitz (build pages and
champ-select overlay), Porofessor/Mobalytics/U.GG (from reviews). What they share:

- **Portraits carry the screen.** Champions are shown as square portraits of 36–56 px with rounded corners;
  names are secondary. Teams are two strips (allies left, enemies right) with the portraits at the outer edge.
- **Builds are icon rows.** Items, spells and runes are 28–32 px icons in a row, with the win rate / score
  next to them, never as plain text.
- **Stat tiles.** Key numbers sit in tiles: small muted label above, a large value below (Blitz: tier,
  win rate, pick rate; iTero: overall score, mastery, champion WR).
- **Clear sections.** Every block has a short header with an accent, and the same inner padding.
- **Colour means something.** Green = good / ahead, red = bad / behind, accent = you. Nothing else is coloured.
- **Dark, calm background** with one accent colour (iTero teal, Blitz red, ours gold).

## Our rules

| Token | Value | Use |
|---|---|---|
| Spacing | 4 / 8 / 12 / 16 / 24 px (`--s1`…`--s5`) | Only these values. Panels: 16 px padding, 12 px apart. Rows: 8 px vertical padding, 12 px gap between columns. |
| Text | 12 / 13 / 15 / 17 / 22 / 30 px | Base 15. Meta (n=, hints) 12. Section headers 12 uppercase. Names 15 semibold. Big numbers 22–30. |
| Champion icon | 28 / 40 / 56 px | 28 in compact lists (bans, covers, patch lines), 40 in every row, 56 for the champion in focus. |
| Item / spell icon | 30 px (20 in the scoreboard) | Data Dragon squares, rounded 4 px. |
| Radius | panels 10 px, icons 6 px, buttons 6 px | |

- **Row pattern** (`.row`): icon | name over a muted sub-line | value right-aligned. Every list (suggestions,
  pool, next items, review games) uses it, so rows line up across views.
- **Numbers**: tabular figures, signed (`+1.2`), coloured green/red; sample size in 12 px muted next to it.
- **Window**: 420 × 780 default (min 360 wide). Built for a second screen in portrait-ish use.

## Draft screen (2026-12-22)

- **What you must do now comes first.** On a ban turn the bans lead the first column; once all ten are in, that list goes away.
- **Nothing twice.** Items live in Build only (Loadout keeps spells, runes and skills); champions live in the strip.
- **Unknowns stay small.** A lane gets a row once both laners are known; the others wait in one line.
- **After lock-in** my matchups replace the pick and ban lists, followed by the game plan and the duo. No large artwork: my portrait is already in the strip.
- **Lane order** is always top, jungle, mid, bot, support: both teams in the strip (enemies by predicted lane, an empty slot shows its lane), damage bars, lanes, first items, live teams.
- **Two marks on a tile:** gold box = the one explained below the grid, teal ring = what you hover in the client.
- `.row` and `.tile` are global list styles: do not reuse those class names inside a component for something else.

## Coaching aids (2026-12-23)

- **Difficulty line** (draft, under Picks and in the locked hero): the sum of my measured matchups against the revealed
  enemies, in win-chance points. Hard/great from ±1.5, slightly hard/good from ±0.8. It names the matchups that cause it.
  No team-comp rules of thumb: "three divers is a hard game for carries" did not show up in the win rates.
- **▲ on a build tile**: mostly bought by players already ahead (win chance before buying ≥ 5 points above that slot's
  average; about 2% of the options). Grey WPA = smaller than its margin of error. The tooltip splits behind / even / ahead.
- **Opponent portrait on a rune, spell pair or boots** (red ring): players pick it clearly more against my lane opponent:
  5+ points above its share against everyone else, 100+ games in the matchup, and more than chance (z >= 3). Learned on half
  the games, 98-99% of the marks held on the other half. It never changes the order: weighting win rates by opponent did
  not improve the advice on held-out games. Only shown when the opponent's lane is at least 60% sure.
- **Review**: the first one-minute drop of 6 points or more is the highlighted "start here" row. Two self-check buttons
  per lost moment, stored on this PC only.
- **Focus next games**: one metric I choose, counted over eight games in wins and losses alike.
- **Session note** (idle screen): after three games, or two losses in a row. Never during a game, closes per game.
- **Simple autofill picks** (pool settings): only for lanes with nothing flagged. A fixed list, coach opinion, not data.

## Draft balance and build branches (2026-12-23)

- **Draft balance** splits our advantage in win-chance points by cause, in the order that usually matters (typical size over
  61k games): champion strength 5.2, lanes 2.4, other matchups 1.8, synergy 1.4, damage and range 1.0. A comp effect counts only
  when it is measured clearly (2 standard errors) and worth ≥ 0.5 points. **No frontline is not listed**: over 1.1M games it costs
  0.2 ± 0.2 points. No AP costs 5.4, short on AD 2.7.
- **1st back**: the best purchase per budget (under 600, under 1000, more), cheapest first, plus the best of the rest. Scores
  are corrected for the gold spent, so prices are not ranked against each other. In game the best one I can afford is marked,
  and the step goes away after the first purchase.
- **Click a 1st item** and the first back, boots, later items, rune shares and default keystone follow the players who built it
  first (`build_path`, bundle schema v11). A rune page I clicked myself stays. The choice is kept into the game, and the imported
  item set is the branch on screen.

## Statistics of an older patch (2026-12-27)

- When the installed game is on a newer patch than the statistics, the header shows a small gold "Stats: 16.24" on every
  screen, with the reason in its tooltip; the idle screen spells it out in its last line. It goes away when the NAS publishes
  the new patch (30,000 games). The patch comes from the League client; when that doesn't answer, nothing is shown.

## Clicks that reach the client, and what I hold (2026-12-27)

- A click on a spell pair sets it in the client at once. Under the marked pair: "✓ set in client" or "click to set", read from the client itself.
- A ban stays two steps: the tile shows it in the client, "Lock in ban: X" locks it. "Banned" only appears once the client shows the ban as locked.
- Start sets leave the free trinket out, need 5% of the champion's games, and are pulled hard toward 0 (2026-12-28): one start differs from another by about 1 point at most, and under 300 games it is all chance.
- **Buy early**: when the build is heading for an item made from a Tear (1st, 2nd or 3rd), a line above the path asks for the Tear until I hold it, and the first back offers it and marks it when I can afford it. Measured on 124k games: 92% of players with such an item 2nd have the Tear before their 1st item, typically at 3:35. Once I hold a Tear, the item it goes into is the marked one.
- The same line asks for other parts that at least half of a champion's players buy ahead for that item in that slot (`build_path` kinds `early2`/`early3`): Tiamat on Rengar, Bami's Cinder on Zac. All items were scanned (2026-12-28): the Tear is the only one everybody buys ahead.
- **Boots go where players put them** (`boots_at`, per 1st item): before the 1st item when at least half do (Yone, Yasuo, Janna), after the 2nd when under half have them by then (Rengar, Graves), no step when 80% never buy them (Yuumi). The item set in the client has the same order.
- **Against [opponent]**: up to two parts that players of my champion buy in the first ten minutes clearly more against this lane opponent (10 points or more, 100 games), e.g. Null-Magic Mantle on Ornn against Mordekaiser: 93%, usually 26%. What players choose, not a better win rate. Gone once I hold them or have my 1st item.
- In game the path starts at Start until the starting item is bought (potions and wards don't count).
- The marked option is the best one, unless the parts I hold clearly go into another (300 gold more, and 35% of its price). The item after the boots becomes current the same way.
- Items the game won't sell next to what I hold are left out. The groups come from the game data (bundle meta `item_groups`, else `exclusive.rs`).
- The 2nd and 3rd item use the numbers of players with the same 1st item. Also using the 2nd for the 3rd was tested on held-out games (763k third items) and was not better: +1.4 to +1.5 points against +1.6.
- Kai'Sa in game: progress to each evolve above the path (100 bonus AD, 100 AP, 100% attack speed, from items and level growth only), and a Q/W/E mark on every item or part that would complete one. The order of the options doesn't change for it.
- Late items (4th on) follow the 1st item when the bundle has them (`build_path` kind `late`), else the general list. Tested on held-out games: equal over all builds, clearly closer to what players of less common builds buy.

## Game plan per phase (2026-12-30)

- First panel in game. Five phases (0–4, 4–8, 8–14, 14–25, 25+); the one the game clock is in is open, a click looks ahead.
- **Stance**, the one large word: lane phases use the kills between the laners in that phase (`lane_phase`; both pairs in bot lane)
  and the gold the matchup usually moves in it. 56–44 in kills counts as winning the fights. On 124k games the balance per phase
  repeated at 0.9+ between two halves for most lanes, and 61% of matchups change character during the lane. Older bundles
  have one kill number for the whole lane. Mid and late game use both teams' win rate by game length.
- "Poke" = ranged against melee where neither side wins the fights. Damage per minute isn't in Riot's data.
- **Policy line:** the plan is made from champions and lanes only and is the same all game (`plan.rs` never sees live data). Riot allows
  static information known before the game and not "drawing conclusions for you during gameplay", so: no stance that reacts to
  the score, no "back now", no respawn timers. Objectives are the published first spawns, "back by" is one minute earlier.
- **Back with X g** is my own next purchase from the build: the first back, the biggest missing part when an item costs more than
  1,500, else what finishes it.
- Written tips carry a phase and appear with it. They are written again once while the game loads, when every lane is certain.
- Focus only shows when it has something to say.
