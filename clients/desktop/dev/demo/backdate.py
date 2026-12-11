"""Moves the demo's history to when talk.txt says it happened (seed.py): the
server stamped everything with the minute it was seeded. Straight in the
database, in one transaction."""

import random
from datetime import UTC, datetime, timedelta

import psycopg2
from people import JOINED_DAYS

# What follows from the messages' own times.
FOLLOW = [
    # A thread's newest reply, a pin an hour or two after its message, a poll a week after.
    "UPDATE messages m SET last_reply_at = (SELECT max(r.created_at) FROM messages r WHERE r.thread_id = m.id) "
    "WHERE m.reply_count > 0",
    "UPDATE messages SET pinned_at = created_at + interval '97 minutes' WHERE pinned_at IS NOT NULL",
    "UPDATE messages SET poll_ends_at = created_at + interval '7 days' WHERE poll_ends_at IS NOT NULL",
    "UPDATE reactions r SET created_at = m.created_at + interval '6 minutes' FROM messages m WHERE m.id = r.message_id",
    "UPDATE conversations c SET last_message_at = (SELECT max(created_at) FROM messages WHERE conversation_id = c.id)",
    # Direct messages began with their first message; channels long ago.
    "UPDATE conversations c SET created_at = coalesce((SELECT min(created_at) FROM messages "
    "WHERE conversation_id = c.id) - interval '1 minute', c.created_at) WHERE c.kind <> 'channel'",
    "UPDATE conversations SET created_at = %(long_ago)s WHERE kind = 'channel'",
    "UPDATE memberships ms SET joined_at = greatest(u.created_at, c.created_at) "
    "FROM users u, conversations c WHERE u.id = ms.user_id AND c.id = ms.conversation_id",
    "UPDATE categories SET created_at = %(long_ago)s",
    "UPDATE roles SET created_at = %(long_ago)s",
    "UPDATE audit_log SET created_at = %(long_ago)s + id * interval '17 minutes'",
]


def utc(at: datetime, offset: float) -> datetime:
    """A local time from talk.txt, as the database keeps it (UTC)."""
    return at - timedelta(hours=offset)


def joined(ids: dict[str, int], now: datetime) -> list[tuple]:
    """When each joined: the founders as people.py says, the rest over the last year."""
    rand = random.Random(11)
    out = []
    for handle, user_id in ids.items():
        days = JOINED_DAYS.get(handle) or rand.randint(15, 340)
        out.append((now - timedelta(days=days, minutes=rand.randint(0, 900)), user_id))
    return out


def apply(dsn: str, posted: list, ids: dict[str, int], offset: float) -> None:
    now = datetime.now(UTC).replace(tzinfo=None)
    long_ago = now - timedelta(days=121)
    seeded = {p.id for p in posted}
    with psycopg2.connect(dsn) as db, db.cursor() as cur:
        times = [(utc(p.at, offset), p.id) for p in posted]
        cur.executemany("UPDATE messages SET created_at = %s WHERE id = %s", times)
        # The server's own lines (who joined, what changed) from when the channels began.
        cur.execute("SELECT id FROM messages")
        rest = [mid for (mid,) in cur.fetchall() if mid not in seeded]
        others = [(long_ago + timedelta(minutes=i), mid) for i, mid in enumerate(rest)]
        cur.executemany("UPDATE messages SET created_at = %s WHERE id = %s", others)
        cur.executemany("UPDATE users SET created_at = %s WHERE id = %s", joined(ids, now))
        for statement in FOLLOW:
            cur.execute(statement, {"long_ago": long_ago})
