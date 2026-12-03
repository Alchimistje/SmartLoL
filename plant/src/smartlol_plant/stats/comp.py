"""Enemy-comp buckets for context-aware item WPA.

A participant's *enemy comp* gets flags from the five enemy champions' Data Dragon tags
(same damage-class mapping as the client's ``m5::damage_class``) plus a list of champions
with notable healing. Item WPA is then computed per flag, so the client can rank e.g.
armor items higher into an AD-heavy team or anti-heal into a healing comp.
"""

from __future__ import annotations

import duckdb

# Flags and their thresholds (enemy champions of that class on the 5-man team).
CTX = ("ad_heavy", "ap_heavy", "tanky", "healing")
AD_HEAVY, AP_HEAVY, TANKY, HEALING = 3, 3, 2, 2

# Champions whose kit heals or sustains enough that anti-heal is a standard answer (by champion id).
HEALERS = frozenset({
    266,  # Aatrox
    16,   # Soraka
    8,    # Vladimir
    517,  # Sylas
    350,  # Yuumi
    37,   # Sona
    267,  # Nami
    19,   # Warwick
    36,   # Dr. Mundo
    9,    # Fiddlesticks
    50,   # Swain
    233,  # Briar
    2,    # Olaf
    106,  # Volibear
    75,   # Nasus
    887,  # Gwen
    420,  # Illaoi
    902,  # Milio
    147,  # Seraphine
    48,   # Trundle
    11,   # Master Yi
    77,   # Udyr
    114,  # Fiora
    57,   # Maokai
    154,  # Zac
    234,  # Viego
    44,   # Taric
})


def damage_class(tags: list[str]) -> str:
    """Mirror of the client's ``m5::damage_class``: Mage anywhere wins, then AD classes, Tank, Support."""
    has = {t.lower() for t in tags}.__contains__
    if has("mage"):
        return "AP"
    if has("marksman") or has("assassin") or has("fighter"):
        return "AD"
    if has("tank"):
        return "tank"
    if has("support"):
        return "utility"
    return "AD"


def meta() -> dict:
    """Shipped in bundle meta (``enemy_ctx``) so the client flags live comps exactly like the plant."""
    return {"healers": sorted(HEALERS), "ad_heavy": AD_HEAVY, "ap_heavy": AP_HEAVY, "tanky": TANKY,
            "healing": HEALING}


def register_classes(con: duckdb.DuckDBPyConnection, champ_tags: dict[int, list[str]]) -> None:
    """Create ``champ_class(champion_id, dmg, healer)`` for the SQL below."""
    con.execute("CREATE OR REPLACE TABLE champ_class (champion_id INTEGER, dmg VARCHAR, healer BOOLEAN)")
    rows = [(cid, damage_class(tags), cid in HEALERS) for cid, tags in champ_tags.items()]
    if rows:
        con.executemany("INSERT INTO champ_class VALUES (?, ?, ?)", rows)


def build_enemy_ctx(con: duckdb.DuckDBPyConnection) -> None:
    """``enemy_ctx(match_id, team, ctx)``: one row per flag that the *enemies of* ``team`` trigger."""
    con.execute(f"""
        CREATE OR REPLACE TABLE enemy_ctx AS
        WITH counts AS (
            SELECT p.match_id, p.team AS enemy_team,
                   count(*) FILTER (WHERE c.dmg = 'AD') AS ad,
                   count(*) FILTER (WHERE c.dmg = 'AP') AS ap,
                   count(*) FILTER (WHERE c.dmg = 'tank') AS tanks,
                   count(*) FILTER (WHERE c.healer) AS healers
            FROM parts p JOIN champ_class c USING (champion_id)
            GROUP BY 1, 2
        ),
        flags AS (
            SELECT match_id, 300 - enemy_team AS team, ad >= {AD_HEAVY} AS ad_heavy, ap >= {AP_HEAVY} AS ap_heavy,
                   tanks >= {TANKY} AS tanky, healers >= {HEALING} AS healing
            FROM counts
        )
        SELECT match_id, team, 'ad_heavy' AS ctx FROM flags WHERE ad_heavy
        UNION ALL SELECT match_id, team, 'ap_heavy' FROM flags WHERE ap_heavy
        UNION ALL SELECT match_id, team, 'tanky' FROM flags WHERE tanky
        UNION ALL SELECT match_id, team, 'healing' FROM flags WHERE healing
    """)
