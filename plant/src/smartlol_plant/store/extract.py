"""Turn match-v5 and timeline JSON into flat rows for the Parquet tables."""

from __future__ import annotations

from collections.abc import Callable

import pyarrow as pa

from ..riot.routing import PLATFORM_TO_REGION, patch_of, platform_of_match

i8, i16, i32, i64, f32 = pa.int8(), pa.int16(), pa.int32(), pa.int64(), pa.float32()
s, b = pa.string(), pa.bool_()

SCHEMAS: dict[str, pa.Schema] = {
    "matches": pa.schema([
        ("match_id", s), ("patch", s), ("game_version", s), ("platform", s), ("region", s),
        ("queue", i16), ("start_ts", i64), ("duration_s", i32), ("winner_team", i16), ("remake", b),
        ("rank_avg", f32), ("rank_known", i8), ("has_timeline", b), ("own", b),
    ]),
    "participants": pa.schema([
        ("match_id", s), ("patch", s), ("participant_id", i8), ("puuid_hash", s), ("team", i16),
        ("role", s), ("champion_id", i16), ("champ_level", i8), ("win", b), ("rank", i8),
        ("spell1", i16), ("spell2", i16),
        ("rune_primary_style", i16), ("rune_keystone", i16), ("rune_primary", pa.list_(i16)),
        ("rune_sub_style", i16), ("rune_sub", pa.list_(i16)), ("rune_shards", pa.list_(i16)),
        ("items", pa.list_(i32)), ("kills", i16), ("deaths", i16), ("assists", i16),
        ("gold_earned", i32), ("cs", i16), ("damage_to_champions", i32), ("damage_taken", i32),
        ("vision_score", i16), ("time_played_s", i32),
        # comp profiles (added 2026-12; null in older files)
        ("physical_damage_to_champions", i32), ("magic_damage_to_champions", i32),
        ("true_damage_to_champions", i32), ("time_ccing_others", i32), ("damage_self_mitigated", i32),
    ]),
    "bans": pa.schema([
        ("match_id", s), ("patch", s), ("team", i16), ("pick_turn", i8), ("champion_id", i16),
    ]),
    "frames": pa.schema([
        ("match_id", s), ("patch", s), ("minute", i16), ("ts", i32), ("participant_id", i8),
        ("total_gold", i32), ("current_gold", i32), ("xp", i32), ("level", i8),
        ("cs", i16), ("jungle_cs", i16), ("x", i16), ("y", i16),
    ]),
    "events": pa.schema([
        ("match_id", s), ("patch", s), ("ts", i32), ("type", s), ("participant_id", i8),
        ("item_id", i32), ("before_id", i32), ("after_id", i32), ("skill_slot", i8), ("level_up_type", s),
        ("killer_id", i8), ("victim_id", i8), ("assists", pa.list_(i8)), ("team_id", i16),
        ("monster_type", s), ("monster_sub_type", s), ("building_type", s), ("lane_type", s),
        ("tower_type", s), ("ward_type", s), ("bounty", i32), ("x", i16), ("y", i16),
    ]),
}

TABLES = list(SCHEMAS)


def _perks(p: dict) -> tuple[int | None, int | None, list[int], int | None, list[int], list[int]]:
    perks = p.get("perks") or {}
    styles = perks.get("styles") or []
    prim = next((st for st in styles if st.get("description") == "primaryStyle"), styles[0] if styles else {})
    sub = next((st for st in styles if st.get("description") == "subStyle"),
               styles[1] if len(styles) > 1 else {})
    prim_sel = [x["perk"] for x in prim.get("selections", [])]
    sub_sel = [x["perk"] for x in sub.get("selections", [])]
    sp = perks.get("statPerks") or {}
    shards = [sp[k] for k in ("offense", "flex", "defense") if k in sp]
    return (prim.get("style"), prim_sel[0] if prim_sel else None, prim_sel[1:],
            sub.get("style"), sub_sel, shards)


def extract_match(match: dict, timeline: dict | None, *, hash_puuid: Callable[[str], str],
                  ranks: dict[str, int], own_puuids: set[str] | None = None) -> dict[str, list[dict]]:
    info = match["info"]
    match_id = match["metadata"]["matchId"]
    platform = (info.get("platformId") or platform_of_match(match_id)).lower()
    patch = patch_of(info["gameVersion"])
    parts = info["participants"]

    winner = next((t["teamId"] for t in info.get("teams", []) if t.get("win")), None)
    known = [ranks[p["puuid"]] for p in parts if p.get("puuid") in ranks]
    own = bool(own_puuids) and any(p.get("puuid") in own_puuids for p in parts)

    out: dict[str, list[dict]] = {t: [] for t in TABLES}
    out["matches"].append({
        "match_id": match_id, "patch": patch, "game_version": info["gameVersion"],
        "platform": platform, "region": PLATFORM_TO_REGION.get(platform),
        "queue": info.get("queueId"), "start_ts": info.get("gameStartTimestamp") or info.get("gameCreation"),
        "duration_s": info.get("gameDuration"), "winner_team": winner,
        "remake": any(p.get("gameEndedInEarlySurrender") for p in parts),
        "rank_avg": sum(known) / len(known) if known else None, "rank_known": len(known),
        "has_timeline": timeline is not None, "own": own,
    })

    for p in parts:
        ps, keystone, prim, ss, sub, shards = _perks(p)
        out["participants"].append({
            "match_id": match_id, "patch": patch, "participant_id": p["participantId"],
            "puuid_hash": hash_puuid(p["puuid"]) if p.get("puuid") else None, "team": p["teamId"],
            "role": p.get("teamPosition") or None, "champion_id": p["championId"],
            "champ_level": p.get("champLevel"), "win": p.get("win"), "rank": ranks.get(p.get("puuid")),
            "spell1": p.get("summoner1Id"), "spell2": p.get("summoner2Id"),
            "rune_primary_style": ps, "rune_keystone": keystone, "rune_primary": prim,
            "rune_sub_style": ss, "rune_sub": sub, "rune_shards": shards,
            "items": [p.get(f"item{i}", 0) for i in range(7)],
            "kills": p.get("kills"), "deaths": p.get("deaths"), "assists": p.get("assists"),
            "gold_earned": p.get("goldEarned"),
            "cs": (p.get("totalMinionsKilled") or 0) + (p.get("neutralMinionsKilled") or 0),
            "damage_to_champions": p.get("totalDamageDealtToChampions"),
            "damage_taken": p.get("totalDamageTaken"), "vision_score": p.get("visionScore"),
            "time_played_s": p.get("timePlayed"),
            "physical_damage_to_champions": p.get("physicalDamageDealtToChampions"),
            "magic_damage_to_champions": p.get("magicDamageDealtToChampions"),
            "true_damage_to_champions": p.get("trueDamageDealtToChampions"),
            "time_ccing_others": p.get("timeCCingOthers"),
            "damage_self_mitigated": p.get("damageSelfMitigated"),
        })

    for t in info.get("teams", []):
        for ban in t.get("bans", []):
            if ban.get("championId", -1) > 0:
                out["bans"].append({"match_id": match_id, "patch": patch, "team": t["teamId"],
                                    "pick_turn": ban.get("pickTurn"), "champion_id": ban["championId"]})

    if timeline:
        _extract_timeline(timeline, match_id, patch, out)
    return out


def _extract_timeline(timeline: dict, match_id: str, patch: str, out: dict[str, list[dict]]) -> None:
    for minute, frame in enumerate(timeline["info"].get("frames", [])):
        for pid, pf in (frame.get("participantFrames") or {}).items():
            pos = pf.get("position") or {}
            out["frames"].append({
                "match_id": match_id, "patch": patch, "minute": minute, "ts": frame.get("timestamp"),
                "participant_id": int(pid), "total_gold": pf.get("totalGold"),
                "current_gold": pf.get("currentGold"), "xp": pf.get("xp"), "level": pf.get("level"),
                "cs": pf.get("minionsKilled"), "jungle_cs": pf.get("jungleMinionsKilled"),
                "x": pos.get("x"), "y": pos.get("y"),
            })
        for ev in frame.get("events", []):
            pos = ev.get("position") or {}
            out["events"].append({
                "match_id": match_id, "patch": patch, "ts": ev.get("timestamp"), "type": ev.get("type"),
                "participant_id": ev.get("participantId") or ev.get("creatorId") or ev.get("killerId"),
                "item_id": ev.get("itemId"), "before_id": ev.get("beforeId"), "after_id": ev.get("afterId"),
                "skill_slot": ev.get("skillSlot"), "level_up_type": ev.get("levelUpType"),
                "killer_id": ev.get("killerId"), "victim_id": ev.get("victimId"),
                "assists": ev.get("assistingParticipantIds"), "team_id": ev.get("teamId") or ev.get("killerTeamId"),
                "monster_type": ev.get("monsterType"), "monster_sub_type": ev.get("monsterSubType"),
                "building_type": ev.get("buildingType"), "lane_type": ev.get("laneType"),
                "tower_type": ev.get("towerType"), "ward_type": ev.get("wardType"),
                "bounty": ev.get("bounty"), "x": pos.get("x"), "y": pos.get("y"),
            })
