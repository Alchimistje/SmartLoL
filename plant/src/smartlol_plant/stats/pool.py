"""Champion pool builder (M5): a 2-3 champion pool per role that covers each other's bad matchups.

For one player (me / duo) and one role, every candidate champion ``c`` against every lane opponent
``e`` has a value in log-odds:

    value(c, e) = strength(c) - strength(e) + counter(c vs e) + comfort(owner, c)

The pool objective assumes you pick knowing the lane opponent (counter-pick) and falls back to the
best blind option otherwise: ``score(P) = sum_e pick_rate(e) * max_{c in P} value(c, e)``. Pools are
grown greedily, which is within (1 - 1/e) of optimal for this monotone submodular objective.

The pool is built from champions the player has played in that role (new champions fill it only
when fewer than ``MIN_POOL`` are played), plus one ``learn`` suggestion: the mainstream champion
(pick rate >= 2%) that adds the most coverage, carrying the comfort penalty of a new champion.
Niche picks are excluded from learning: one-tricks make them look stronger than they are. Counter terms come from
the bundle as is: they are already shrunk toward 0 by sample size.
"""

from __future__ import annotations

import json
import sqlite3
from collections import defaultdict

ROLES = ("TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY")
POOL_SIZE = 3
MIN_CHAMP_GAMES = 100  # bundle sample needed for a champion-role to count
MIN_OWN_GAMES = 3  # own games in the role to count as "played"
MIN_POOL = 2  # fill with new champions when I play fewer than this in a role
MIN_LEARN_PICK_RATE = 0.02  # share of games in the role
MIN_LEARN_GAIN_WP = 0.1
NEW_CHAMP_COMFORT = -0.15


def build(bundle: sqlite3.Connection, profile_rows: list[tuple]) -> list[tuple]:
    """Rows (owner, role, rank, champion_id, kind, gain_wp, blind_wp, covers_json).

    ``gain_wp``: win-probability points the champion adds to the pool's coverage (x100, approx.
    ``value / 4``); ``blind_wp``: its average value over opponents; ``covers``: the most-picked
    opponents for which it is the pool's best answer."""
    champ = {(c, r): (s, pr, g) for c, r, s, pr, g in bundle.execute(
        "SELECT champion_id, role, strength, pick_rate, games FROM champ_role")}
    counter: dict[tuple[int, str], dict[int, float]] = defaultdict(dict)
    for c, r, e, d in bundle.execute("SELECT champion_id, role, enemy_id, delta FROM counter WHERE role = enemy_role"):
        counter[(c, r)][e] = d
    comfort: dict[tuple[str, int, str], float] = {}
    played: dict[tuple[str, str], set[int]] = defaultdict(set)
    owners = set()
    for owner, c, role, games, *_rest, cf in profile_rows:
        owners.add(owner)
        comfort[(owner, c, role)] = cf
        if role != "ANY" and games >= MIN_OWN_GAMES:
            played[(owner, role)].add(c)

    out = []
    for owner in sorted(owners):
        for role in ROLES:
            pool_in_role = {c: v for (c, r), v in champ.items() if r == role and v[2] >= MIN_CHAMP_GAMES}
            if not pool_in_role:
                continue
            enemies = [(e, v[1], v[0]) for e, v in pool_in_role.items()]
            total = sum(w for _, w, _ in enemies) or 1.0
            mine = played[(owner, role)] & pool_in_role.keys()
            # Learn options must be mainstream picks: niche picks look strong because one-tricks play them.
            learn = [c for c, v in pool_in_role.items() if c not in mine and v[1] >= MIN_LEARN_PICK_RATE]

            def value(c: int, e: int, s_e: float, _role=role, _owner=owner, _p=pool_in_role) -> float:
                cf = comfort.get((_owner, c, _role), comfort.get((_owner, c, "ANY"), NEW_CHAMP_COMFORT))
                return _p[c][0] - s_e + counter[(c, _role)].get(e, 0.0) + cf

            weights = [w / total for _, w, _ in enemies]
            cands = {c: [value(c, e, s_e) for e, _, s_e in enemies] for c in [*mine, *learn]}
            best = [-1e9] * len(enemies)

            def gain(c: int, _best: list[float], _w=weights, _c=cands) -> float:
                return sum(w * (max(b, v) - (b if b > -1e8 else 0.0)) for w, b, v in zip(_w, _best, _c[c], strict=True))

            # The pool is built from champions I play; new champions fill it only when I play too few.
            # Then one extra "learn" suggestion: the mainstream champion that adds the most on top.
            order = []
            for group, n in ((sorted(mine), POOL_SIZE), (learn, max(0, MIN_POOL - len(mine))), (learn, 1)):
                for _ in range(n):
                    options = [c for c in group if c not in order]
                    if not options:
                        break
                    c = max(options, key=lambda c, _b=best: gain(c, _b))
                    g = gain(c, best)
                    if c not in mine and order and g * 25 < MIN_LEARN_GAIN_WP:
                        break  # a new champion has to earn its place
                    newly = [i for i, v in enumerate(cands[c]) if v > best[i]]
                    first = not order
                    best = [max(b, v) for b, v in zip(best, cands[c], strict=True)]
                    order.append(c)
                    top = [] if first else sorted(newly, key=lambda i: -weights[i])[:5]
                    blind = sum(w * v for w, v in zip(weights, cands[c], strict=True))
                    out.append((owner, role, len(order), c, "played" if c in mine else "learn", round(g * 25, 2),
                                round(blind * 25, 2), json.dumps([enemies[i][0] for i in top])))
    return out
