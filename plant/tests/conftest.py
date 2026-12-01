"""Synthetic match/timeline fixtures (no real player data in the repo)."""

import pytest


def make_participant(pid: int) -> dict:
    team = 100 if pid <= 5 else 200
    return {
        "participantId": pid, "puuid": f"puuid-{pid}", "teamId": team, "win": team == 100,
        "teamPosition": ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"][(pid - 1) % 5],
        "championId": 100 + pid, "champLevel": 15, "summoner1Id": 4, "summoner2Id": 14,
        "perks": {
            "statPerks": {"offense": 5008, "flex": 5008, "defense": 5011},
            "styles": [
                {"description": "primaryStyle", "style": 8100,
                 "selections": [{"perk": 8112}, {"perk": 8139}, {"perk": 8138}, {"perk": 8135}]},
                {"description": "subStyle", "style": 8300, "selections": [{"perk": 8304}, {"perk": 8347}]},
            ],
        },
        **{f"item{i}": 1000 + i for i in range(7)},
        "kills": 3, "deaths": 2, "assists": 5, "goldEarned": 10000, "totalMinionsKilled": 150,
        "neutralMinionsKilled": 10, "totalDamageDealtToChampions": 15000, "totalDamageTaken": 20000,
        "visionScore": 20, "timePlayed": 1800, "gameEndedInEarlySurrender": False,
    }


@pytest.fixture
def match() -> dict:
    return {
        "metadata": {"matchId": "EUW1_123"},
        "info": {
            "platformId": "EUW1", "gameVersion": "16.23.712.1234", "queueId": 420,
            "gameStartTimestamp": 1_760_000_000_000, "gameDuration": 1800,
            "participants": [make_participant(i) for i in range(1, 11)],
            "teams": [
                {"teamId": 100, "win": True, "bans": [{"championId": 1, "pickTurn": 1},
                                                       {"championId": -1, "pickTurn": 2}]},
                {"teamId": 200, "win": False, "bans": [{"championId": 2, "pickTurn": 6}]},
            ],
        },
    }


@pytest.fixture
def timeline() -> dict:
    frames = []
    for minute in range(3):
        frames.append({
            "timestamp": minute * 60000,
            "participantFrames": {
                str(pid): {"totalGold": 500 + minute * 400, "currentGold": 100, "xp": minute * 300,
                           "level": 1 + minute, "minionsKilled": minute * 8, "jungleMinionsKilled": 0,
                           "position": {"x": 1000, "y": 2000}}
                for pid in range(1, 11)
            },
            "events": [
                {"type": "ITEM_PURCHASED", "timestamp": minute * 60000 + 10, "participantId": 1, "itemId": 1055},
                {"type": "CHAMPION_KILL", "timestamp": minute * 60000 + 20, "killerId": 2, "victimId": 7,
                 "assistingParticipantIds": [1, 3], "bounty": 300, "position": {"x": 5, "y": 6}},
            ] if minute else [],
        })
    return {"metadata": {"matchId": "EUW1_123"}, "info": {"frames": frames}}
