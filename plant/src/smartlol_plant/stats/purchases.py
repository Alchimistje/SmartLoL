"""Purchases that were undone in the shop: they never were part of the build."""

from __future__ import annotations

from collections.abc import Iterable

import duckdb


def find_undone(con: duckdb.DuckDBPyConnection, item_ids: Iterable[int]) -> None:
    """Temp table ``undone``(match_id, participant_id, item_id, ts): purchases of these items that the
    player took back. An undo cancels the last purchase of that item before it.

    Needs ``games`` and ``events_raw``. Undos are few, so everything is joined to them."""
    ids = ",".join(str(i) for i in item_ids) or "NULL"
    con.execute(f"""
        CREATE OR REPLACE TEMP TABLE undone AS
        WITH u AS (
            SELECT match_id, participant_id, before_id AS item_id, ts
            FROM events_raw SEMI JOIN games USING (match_id)
            WHERE type = 'ITEM_UNDO' AND before_id IN ({ids})
        )
        SELECT DISTINCT e.match_id, e.participant_id, e.item_id, max(e.ts) AS ts
        FROM events_raw e JOIN u ON u.match_id = e.match_id AND u.participant_id = e.participant_id
                                AND u.item_id = e.item_id AND e.ts <= u.ts
        WHERE e.type = 'ITEM_PURCHASED' AND e.item_id IN ({ids})
        GROUP BY e.match_id, e.participant_id, e.item_id, u.ts
    """)
