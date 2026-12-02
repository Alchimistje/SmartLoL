"""Patch-change alerts (M5): what moved for the champions I and my duo actually play.

Compares the newest bundle with the previous patch's bundle:

* ``strength``: change in the champion-role strength (log-odds; shown as win-probability points),
* ``best_<kind>``: the top-WPA option changed for keystone / spells / boots / core1 / skill_max.

Only champion-roles the owner has played (``MIN_OWN_GAMES``) are checked, and both bundles must have
enough games for the champion-role, so alerts never come from noise in a fresh patch.
"""

from __future__ import annotations

import json
import sqlite3
from pathlib import Path

from ..riot.routing import patch_key

MIN_OWN_GAMES = 5
MIN_BUNDLE_GAMES = 200
MIN_STRENGTH_DELTA = 0.06  # log-odds, ~1.5 win-probability points
LOADOUT_KINDS = ("keystone", "spells", "boots", "core1", "skill_max")
MIN_OPTION_GAMES = 50


def previous_bundle(bundles_dir: Path, current: str) -> Path | None:
    older = [p for p in bundles_dir.glob("*.sqlite") if patch_key(p.stem) < patch_key(current)]
    return max(older, key=lambda p: patch_key(p.stem)) if older else None


def _strength(db: sqlite3.Connection) -> dict[tuple[int, str], tuple[float, int]]:
    return {(c, r): (s, g) for c, r, s, g in db.execute("SELECT champion_id, role, strength, games FROM champ_role")}


def _best(db: sqlite3.Connection) -> dict[tuple[int, str, str], str]:
    out: dict[tuple[int, str, str], tuple[str, float]] = {}
    q = ",".join("?" * len(LOADOUT_KINDS))
    for c, r, k, o, w in db.execute(
            f"SELECT champion_id, role, kind, option, wpa FROM loadout WHERE kind IN ({q}) AND games >= ?",
            [*LOADOUT_KINDS, MIN_OPTION_GAMES]):
        if (c, r, k) not in out or w > out[(c, r, k)][1]:
            out[(c, r, k)] = (o, w)
    return {key: o for key, (o, _) in out.items()}


def build(new: sqlite3.Connection, old: sqlite3.Connection, profile_rows: list[tuple]) -> list[tuple]:
    """Rows (owner, champion_id, role, kind, old, new, delta_wp, games)."""
    played = sorted({(o, c, r) for o, c, r, g, *_ in profile_rows if r != "ANY" and g >= MIN_OWN_GAMES})
    s_new, s_old = _strength(new), _strength(old)
    b_new, b_old = _best(new), _best(old)
    out = []
    for owner, c, r in played:
        n, o = s_new.get((c, r)), s_old.get((c, r))
        if not n or not o or min(n[1], o[1]) < MIN_BUNDLE_GAMES:
            continue
        d = n[0] - o[0]
        if abs(d) >= MIN_STRENGTH_DELTA:
            out.append((owner, c, r, "strength", json.dumps(round(o[0], 3)), json.dumps(round(n[0], 3)),
                        round(d * 25, 2), n[1]))
        for k in LOADOUT_KINDS:
            bo, bn = b_old.get((c, r, k)), b_new.get((c, r, k))
            if bo and bn and bo != bn:
                out.append((owner, c, r, f"best_{k}", bo, bn, None, n[1]))
    return out
