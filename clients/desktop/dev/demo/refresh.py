#!/usr/bin/env python3
"""Brings the demo Hyprlab community (seed.py) up to now: its history moves
forward so the newest message is a few minutes old, as on the day it was
seeded, and forum and media posts that went quiet are listed again. Run it
before taking screenshots on a later day:

    podman compose run --rm tools python /src/clients/desktop/dev/demo/refresh.py
"""

import os
from datetime import UTC, datetime, timedelta

import psycopg2

# Every time the history has, by table.
COLUMNS = {
    "messages": ["created_at", "edited_at", "last_reply_at", "pinned_at", "poll_ends_at"],
    "reactions": ["created_at"],
    "conversations": ["created_at", "last_message_at"],
    "memberships": ["joined_at"],
    "users": ["created_at"],
    "categories": ["created_at"],
    "roles": ["created_at"],
    "audit_log": ["created_at"],
    "scheduled_events": ["starts_at", "ends_at", "created_at"],
}


def main() -> None:
    with psycopg2.connect(os.environ["DATABASE_URL"]) as db, db.cursor() as cur:
        cur.execute("SELECT max(created_at) FROM messages")
        (newest,) = cur.fetchone()
        shift = datetime.now(UTC).replace(tzinfo=None) - timedelta(minutes=3) - newest
        for table, columns in COLUMNS.items():
            sets = ", ".join(f"{c} = {c} + %(shift)s" for c in columns)
            cur.execute(f"UPDATE {table} SET {sets}", {"shift": shift})
        cur.execute("UPDATE messages SET thread_archived_at = NULL WHERE thread_archived_at IS NOT NULL")
        cur.execute("UPDATE messages SET thread_archive_after = 10080 WHERE thread_name IS NOT NULL")
    print(f"moved forward by {shift}")


if __name__ == "__main__":
    main()
