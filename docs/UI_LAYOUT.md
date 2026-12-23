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
- **Nothing twice.** Items live in Build only (Loadout keeps spells, runes and skills); champions live in the strip, so the comp panel shows only the bars.
- **Unknowns stay small.** A lane gets a row once both laners are known; the others wait in one line.
- **After lock-in** the artwork replaces the lists, followed by the game plan and the duo.
- **Two marks on a tile:** gold box = the one explained below the grid, teal ring = what you hover in the client.
- `.row` and `.tile` are global list styles: do not reuse those class names inside a component for something else.

## Coaching aids (2026-12-23)

- **Difficulty line** (draft, under Picks and in the locked hero): the sum of my measured matchups against the revealed
  enemies, in win-chance points. Hard/great from ±1.5, slightly hard/good from ±0.8. It names the matchups that cause it.
  No team-comp rules of thumb: "three divers is a hard game for carries" did not show up in the win rates.
- **▲ on a build tile**: mostly bought by players already ahead (win chance before buying ≥ 5 points above that slot's
  average; about 2% of the options). Grey WPA = smaller than its margin of error. The tooltip splits behind / even / ahead.
- **Review**: the first one-minute drop of 6 points or more is the highlighted "start here" row. Two self-check buttons
  per lost moment, stored on this PC only.
- **Focus next games**: one metric I choose, counted over eight games in wins and losses alike.
- **Session note** (idle screen): after three games, or two losses in a row. Never during a game, closes per game.
- **Simple autofill picks** (pool settings): only for lanes with nothing flagged. A fixed list, coach opinion, not data.
