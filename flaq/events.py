"""Publishing what happened, to the sockets of the people it concerns.

Called after the change is committed, never before: a client that hears of
a message must be able to fetch it. ``user_ids`` None means everyone.
"""

from flask import current_app

from .models import Membership, db


def publish(user_ids, event: dict) -> None:
    current_app.extensions["broker"].publish(user_ids, event)


def member_ids(conversation_id: int) -> list[int]:
    return [uid for (uid,) in db.session.query(Membership.user_id).filter_by(conversation_id=conversation_id)]


def to_conversation(conversation_id: int, event: dict) -> None:
    """Everyone in the conversation."""
    publish(member_ids(conversation_id), event)


def to_user(user_id: int, event: dict) -> None:
    """Every device of one person: their read position, saves, preferences."""
    publish([user_id], event)
