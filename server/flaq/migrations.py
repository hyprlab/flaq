"""Schema changes for databases created by older versions."""

import json
from contextlib import contextmanager

from flask import Flask
from sqlalchemy import text

from . import passports, system_events
from .models import db, get_setting, set_setting

SCHEMA_LOCK = 0x7461636B  # "flaq"

# Work a step leaves until every step has run: the models read their tables
# whole, so they wait until later steps have added the columns they expect.
_LATER: list = []


@contextmanager
def schema_lock():
    """One process at a time sets up the schema. Every web worker starts at
    once, and on PostgreSQL two running create_all() together collide; an
    advisory lock makes the others wait and then find the tables made. SQLite
    serializes the writes itself."""
    if db.engine.dialect.name != "postgresql":
        yield
        return
    with db.engine.connect() as conn:
        conn.execute(text("SELECT pg_advisory_lock(:k)"), {"k": SCHEMA_LOCK})
        try:
            yield
        finally:
            conn.execute(text("SELECT pg_advisory_unlock(:k)"), {"k": SCHEMA_LOCK})
            conn.commit()


def _events_from_lines() -> None:
    """Each system line's event, read back from its English (system_events.py)."""
    for row in db.session.execute(text("SELECT id, text FROM messages WHERE kind = 'system'")).all():
        if (said := system_events.parse(row.text)) is not None:
            said = {"e": json.dumps(said), "id": row.id}
            db.session.execute(text("UPDATE messages SET event = :e WHERE id = :id"), said)


def _account_ids() -> None:
    """Each account's id, from the signing key of its first identity."""
    rows = db.session.execute(text("SELECT user_id, signing_key FROM user_keys ORDER BY version DESC")).all()
    first = {row.user_id: row.signing_key for row in rows}  # the lowest version is written last
    for user_id, key in first.items():
        said = {"a": passports.account_id(key), "id": user_id}
        db.session.execute(text("UPDATE users SET account_id = :a WHERE id = :id"), said)


def _roles_from_private_channels() -> None:
    """@everyone and each private channel's overwrites, in the step's own
    transaction, so a failure leaves the step to run again; then, once every
    step has run, the members of every channel exactly those who may see it,
    with nothing unread. Only ids are read here: the conversations table may
    still lack columns a later step adds."""
    from . import permissions
    from .models import Conversation, Membership, Overwrite, Role

    base = Role(name="@everyone", permissions=permissions.EVERYONE, is_default=True, position=0)
    db.session.add(base)
    db.session.flush()
    for (conv_id,) in db.session.query(Conversation.id).filter_by(kind="private"):
        db.session.add(Overwrite(conversation_id=conv_id, role_id=base.id, allow=0, deny=permissions.VIEW))
        for (uid,) in db.session.query(Membership.user_id).filter_by(conversation_id=conv_id):
            db.session.add(Overwrite(conversation_id=conv_id, user_id=uid, allow=permissions.VIEW, deny=0))
    _LATER.append(lambda: permissions.sync(quiet=True))


def _seal_plain_webhooks() -> None:
    from .webhooks import seal_plain

    seal_plain()
    set_setting("plain_webhooks_sealed", "1")


def migrate(app: Flask) -> None:
    """In-place migrations for databases created by older versions.

    Every step inspects the schema first, so it is safe to run on every boot
    and safe to run twice. Add new steps at the end and never edit an old one:
    an install that has already run it will not run it again. A step that makes
    the database unreadable to the previous version is a MAJOR release
    (docs/RELEASING.md).
    """
    from sqlalchemy import inspect

    inspector = inspect(db.engine)

    def columns(table: str) -> set[str]:
        return {c["name"] for c in inspector.get_columns(table)}

    # The steps stay byte for byte as they shipped, so the formatter is told
    # to leave them alone. New steps go at the end, before "fmt: on".
    # fmt: off

    # The shape every step takes, for the first one:
    #
    #   if "pronouns" not in columns("users"):
    #       db.session.execute(text("ALTER TABLE users ADD COLUMN pronouns VARCHAR(40) NOT NULL DEFAULT ''"))
    #       db.session.commit()
    #       app.logger.info("migrated: added users.pronouns")

    # 2.0: Web Push left with the web app.
    if inspector.has_table("push_subscriptions"):
        db.session.execute(text("DROP TABLE push_subscriptions"))
        db.session.commit()
        app.logger.info("migrated: dropped push_subscriptions")

    # 2.0: each app's route secret, for reaching the server through Flaq Connect.
    if "route_secret" not in columns("api_tokens"):
        db.session.execute(text("ALTER TABLE api_tokens ADD COLUMN route_secret VARCHAR(64) NOT NULL DEFAULT ''"))
        db.session.commit()
        app.logger.info("migrated: added api_tokens.route_secret")

    # 1.0: channel events as data, so each app words them in its reader's language.
    if "event" not in columns("messages"):
        db.session.execute(text("ALTER TABLE messages ADD COLUMN event TEXT"))
        _events_from_lines()
        db.session.commit()
        app.logger.info("migrated: added messages.event")

    # 1.0: accounts across servers: each account's id, from its first signing key.
    if "account_id" not in columns("users"):
        for column in ("account_id VARCHAR(26)", "home VARCHAR(260)", "home_name VARCHAR(40)", "server_list TEXT"):
            db.session.execute(text(f"ALTER TABLE users ADD COLUMN {column}"))
        db.session.execute(text("CREATE UNIQUE INDEX ix_users_account_id ON users (account_id)"))
        _account_ids()
        db.session.commit()
        app.logger.info("migrated: added users.account_id, home, home_name and server_list")

    # 1.0: a token from another home's passport ends with it.
    if "expires_at" not in columns("api_tokens"):
        db.session.execute(text("ALTER TABLE api_tokens ADD COLUMN expires_at TIMESTAMP"))
        db.session.commit()
        app.logger.info("migrated: added api_tokens.expires_at")

    # 1.1: categories, the order of channels, and what each channel is for.
    if "category_id" not in columns("conversations"):
        for column in (
            "category_id INTEGER REFERENCES categories(id) ON DELETE SET NULL",
            "position INTEGER NOT NULL DEFAULT 0",
            "channel_type VARCHAR(12) NOT NULL DEFAULT 'text'",
        ):
            db.session.execute(text(f"ALTER TABLE conversations ADD COLUMN {column}"))
        db.session.commit()
        app.logger.info("migrated: added conversations.category_id, position and channel_type")

    # 1.1: threads with names that archive themselves, forum posts' tags.
    if "thread_name" not in columns("messages"):
        for column in (
            "thread_name TEXT",
            "thread_by INTEGER REFERENCES users(id) ON DELETE SET NULL",
            "thread_archived_at TIMESTAMP",
            "thread_archive_after INTEGER NOT NULL DEFAULT 4320",
            "tag_ids VARCHAR(200) NOT NULL DEFAULT '[]'",
        ):
            db.session.execute(text(f"ALTER TABLE messages ADD COLUMN {column}"))
        db.session.execute(text("ALTER TABLE conversations ADD COLUMN forum_tags TEXT NOT NULL DEFAULT '[]'"))
        db.session.commit()
        app.logger.info("migrated: added threads' names, archiving and tags")

    # 1.1: roles and permissions. A private channel becomes one hidden from
    # @everyone and shown to its members, and everyone joins every channel
    # they may see, as in Discord.
    if not db.session.execute(text("SELECT id FROM roles WHERE is_default")).first():
        _roles_from_private_channels()
        db.session.commit()
        app.logger.info("migrated: roles, and everyone in the channels they may see")

    # 1.1: inline replies.
    if "reply_to" not in columns("messages"):
        column = "reply_to INTEGER REFERENCES messages(id) ON DELETE SET NULL"
        db.session.execute(text(f"ALTER TABLE messages ADD COLUMN {column}"))
        db.session.commit()
        app.logger.info("migrated: added messages.reply_to")

    # 1.1: polls.
    if "poll_answers" not in columns("messages"):
        for column in ("poll_answers INTEGER", "poll_multi BOOLEAN NOT NULL DEFAULT FALSE", "poll_ends_at TIMESTAMP"):
            db.session.execute(text(f"ALTER TABLE messages ADD COLUMN {column}"))
        db.session.commit()
        app.logger.info("migrated: added polls")

    # 1.1: link previews' pictures, told apart from files for search.
    if "embed" not in columns("files"):
        db.session.execute(text("ALTER TABLE files ADD COLUMN embed BOOLEAN NOT NULL DEFAULT FALSE"))
        db.session.commit()
        app.logger.info("migrated: added files.embed")

    # 1.1: permissions added since roles were (Embed Links), to @everyone.
    from . import permissions

    if permissions.grant_new_defaults():
        db.session.commit()
        app.logger.info("migrated: gave @everyone the permissions added since")

    # 1.1: presence as Discord has it, and profiles.
    if "presence" not in columns("users"):
        blob = "BYTEA" if db.engine.dialect.name == "postgresql" else "BLOB"
        for column in (
            "presence VARCHAR(10) NOT NULL DEFAULT 'online'", "pronouns VARCHAR(40) NOT NULL DEFAULT ''",
            "bio TEXT NOT NULL DEFAULT ''", "accent_color INTEGER", f"banner {blob}",
            "banner_version INTEGER NOT NULL DEFAULT 0",
        ):
            db.session.execute(text(f"ALTER TABLE users ADD COLUMN {column}"))
        db.session.execute(text("UPDATE users SET presence = 'idle' WHERE away"))
        db.session.commit()
        app.logger.info("migrated: added users.presence, pronouns, bio, accent_color and banner")

    # 1.1: notification and privacy settings, and mutes for a while.
    if "allow_dms" not in columns("users"):
        for column in ("suppress_everyone", "suppress_roles", "allow_dms", "allow_friend_requests"):
            on = "TRUE" if column.startswith("allow") else "FALSE"
            db.session.execute(text(f"ALTER TABLE users ADD COLUMN {column} BOOLEAN NOT NULL DEFAULT {on}"))
        db.session.execute(text("ALTER TABLE memberships ADD COLUMN muted_until TIMESTAMP"))
        db.session.commit()
        app.logger.info("migrated: added notification and privacy settings, and memberships.muted_until")

    # 1.1: moderation and community.
    if "timeout_until" not in columns("users"):
        for column in ("timeout_until TIMESTAMP", "kicked_at TIMESTAMP", "rules_accepted_at TIMESTAMP",
                       "onboarded BOOLEAN NOT NULL DEFAULT FALSE"):
            db.session.execute(text(f"ALTER TABLE users ADD COLUMN {column}"))
        db.session.execute(text("ALTER TABLE conversations ADD COLUMN slowmode INTEGER NOT NULL DEFAULT 0"))
        column = "channel_id INTEGER REFERENCES conversations(id) ON DELETE SET NULL"
        db.session.execute(text(f"ALTER TABLE invites ADD COLUMN {column}"))
        db.session.commit()
        app.logger.info("migrated: added timeouts, kicks, screening, slowmode and invites' channels")

    # 1.1: bots, and messages one person sees.
    if "is_bot" not in columns("users"):
        db.session.execute(text("ALTER TABLE users ADD COLUMN is_bot BOOLEAN NOT NULL DEFAULT FALSE"))
        column = "visible_to INTEGER REFERENCES users(id) ON DELETE CASCADE"
        db.session.execute(text(f"ALTER TABLE messages ADD COLUMN {column}"))
        db.session.commit()
        app.logger.info("migrated: added users.is_bot and messages.visible_to")

    # 1.1: nicknames.
    if "nickname" not in columns("users"):
        db.session.execute(text("ALTER TABLE users ADD COLUMN nickname VARCHAR(32) NOT NULL DEFAULT ''"))
        db.session.commit()
        app.logger.info("migrated: added users.nickname")

    # 1.1: link previews sealed apart, and webhooks' messages sealed by a member.
    if "embed_cipher" not in columns("messages"):
        db.session.execute(text("ALTER TABLE messages ADD COLUMN embed_cipher TEXT"))
        column = "sealed_by INTEGER REFERENCES users(id) ON DELETE SET NULL"
        db.session.execute(text(f"ALTER TABLE messages ADD COLUMN {column}"))
        db.session.commit()
        app.logger.info("migrated: added messages.embed_cipher and sealed_by")

    # 1.1: AutoMod's keywords hidden from members' apps, by a salt per rule.
    if "salt" not in columns("automod_rules"):
        db.session.execute(text("ALTER TABLE automod_rules ADD COLUMN salt VARCHAR(64) NOT NULL DEFAULT ''"))
        db.session.commit()
        app.logger.info("migrated: added automod_rules.salt")

    # 1.1: the Admin role, which the server's admins hold.
    if "is_admin_role" not in columns("roles"):
        db.session.execute(text("ALTER TABLE roles ADD COLUMN is_admin_role BOOLEAN NOT NULL DEFAULT FALSE"))
        db.session.commit()
        app.logger.info("migrated: added roles.is_admin_role")

    # 1.1: the Owner role, which the server's owner holds.
    if "is_owner_role" not in columns("roles"):
        db.session.execute(text("ALTER TABLE roles ADD COLUMN is_owner_role BOOLEAN NOT NULL DEFAULT FALSE"))
        db.session.commit()
        app.logger.info("migrated: added roles.is_owner_role")

    # 1.1: voice and stage channels' settings.
    if "bitrate" not in columns("conversations"):
        for column in ("bitrate INTEGER NOT NULL DEFAULT 64", "user_limit INTEGER NOT NULL DEFAULT 0",
                       "video_quality VARCHAR(8) NOT NULL DEFAULT 'auto'",
                       "voice_status VARCHAR(500) NOT NULL DEFAULT ''"):
            db.session.execute(text(f"ALTER TABLE conversations ADD COLUMN {column}"))
        db.session.commit()
        app.logger.info("migrated: added voice channels' bitrate, user limit, video quality and status")

    # 1.1: identities' ML-KEM keys, and which envelopes use them.
    if "kem_key" not in columns("users"):
        for table in ("users", "user_keys"):
            for column in ("kem_key", "kem_sig"):
                db.session.execute(text(f"ALTER TABLE {table} ADD COLUMN {column} TEXT"))
        db.session.execute(text("ALTER TABLE conversation_keys ADD COLUMN hybrid BOOLEAN NOT NULL DEFAULT FALSE"))
        db.session.commit()
        app.logger.info("migrated: added identities' ML-KEM keys")

    # 1.1: webhooks' messages from before they were sealed on arrival, sealed now.
    if get_setting("plain_webhooks_sealed") is None:
        _LATER.append(_seal_plain_webhooks)
    # fmt: on

    while _LATER:
        _LATER.pop(0)()
        db.session.commit()
