"""People, and what belongs to an account: API tokens, push subscriptions,
and the custom emoji they add."""

import hashlib
import re

from flask_login import UserMixin
from sqlalchemy import func
from werkzeug.security import check_password_hash, generate_password_hash

from .base import db, utcnow

HANDLE_RE = re.compile(r"^[a-z0-9][a-z0-9._-]{0,39}$")


def handle_from(text: str) -> str:
    """A @handle made from an email address or a name: lower case, the
    characters a mention can carry, at most 40."""
    base = re.sub(r"[^a-z0-9._-]+", "", text.split("@")[0].lower())[:40].strip("._-")
    return base or "user"


class User(UserMixin, db.Model):
    __tablename__ = "users"

    id = db.Column(db.Integer, primary_key=True)
    username = db.Column(db.String(80), unique=True, nullable=False, index=True)  # an email address
    handle = db.Column(db.String(40), unique=True, nullable=False, index=True)  # what @mentions name
    name = db.Column(db.String(120))  # the full name
    title = db.Column(db.String(120), default="", nullable=False)
    password_hash = db.Column(db.String(256), nullable=False)
    is_admin = db.Column(db.Boolean, default=False, nullable=False)
    is_active = db.Column(db.Boolean, default=True, nullable=False)  # False: deactivated
    avatar = db.Column(db.LargeBinary)  # a 256px WebP, or none for initials
    avatar_version = db.Column(db.Integer, default=0, nullable=False)
    status_emoji = db.Column(db.String(64), default="", nullable=False)
    status_text = db.Column(db.String(100), default="", nullable=False)
    status_expires_at = db.Column(db.DateTime)
    away = db.Column(db.Boolean, default=False, nullable=False)  # set away by hand
    dnd_until = db.Column(db.DateTime)  # notifications paused until
    timezone = db.Column(db.String(64), default="", nullable=False)
    # Preferences live on the account, not in localStorage, so they follow the
    # user to another browser and to the desktop and phone apps.
    theme = db.Column(db.String(10), default="system", nullable=False)  # system|light|dark
    notify = db.Column(db.String(10), default="mentions", nullable=False)  # all|mentions|none
    notify_sound = db.Column(db.Boolean, default=True, nullable=False)
    enter_sends = db.Column(db.Boolean, default=True, nullable=False)
    compact = db.Column(db.Boolean, default=False, nullable=False)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)

    @classmethod
    def find(cls, username: str) -> "User | None":
        """The account with this email, whatever its case."""
        return cls.query.filter(func.lower(cls.username) == username.strip().lower()).first()

    @classmethod
    def free_handle(cls, wanted: str) -> str:
        """The handle, or the handle with the lowest number that is free."""
        base, n = handle_from(wanted), 1
        candidate = base
        # @channel, @here and @everyone already mean a group of people.
        while candidate in ("channel", "here", "everyone") or cls.query.filter_by(handle=candidate).first():
            n += 1
            candidate = f"{base[:36]}{n}"
        return candidate

    @classmethod
    def create(cls, username: str, password: str, name: str | None = None, is_admin: bool = False) -> "User":
        user = cls(username=username, name=name, is_admin=is_admin, handle=cls.free_handle(username))
        user.set_password(password)
        db.session.add(user)
        db.session.commit()
        from ..channels import join_default_channels

        join_default_channels(user)
        return user

    @property
    def display_name(self) -> str:
        return self.name or self.handle or self.username

    def get_id(self) -> str:
        """What the session and the remember-me cookie hold: the id and a
        stamp of the password. A new password changes the stamp, so every
        other session and remember-me cookie of the account ends."""
        return f"{self.id}.{self.password_stamp}"

    @property
    def password_stamp(self) -> str:
        return hashlib.sha256(self.password_hash.encode()).hexdigest()[:12]

    def set_password(self, password: str) -> None:
        self.password_hash = generate_password_hash(password)

    def check_password(self, password: str) -> bool:
        return check_password_hash(self.password_hash, password)


class ApiToken(db.Model):
    """A bearer token for the desktop and phone apps. Only its SHA-256 is
    stored; the token itself is shown once, when it is made."""

    __tablename__ = "api_tokens"

    id = db.Column(db.Integer, primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    token_hash = db.Column(db.String(64), unique=True, nullable=False)
    name = db.Column(db.String(120), default="", nullable=False)  # the device, as the app names it
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
    last_used_at = db.Column(db.DateTime)

    user = db.relationship("User")

    @staticmethod
    def digest(token: str) -> str:
        return hashlib.sha256(token.encode()).hexdigest()


class PushSubscription(db.Model):
    """A browser's Web Push endpoint, for notifications while Tack is closed."""

    __tablename__ = "push_subscriptions"

    id = db.Column(db.Integer, primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    endpoint = db.Column(db.String(1000), unique=True, nullable=False)
    p256dh = db.Column(db.String(200), nullable=False)
    auth = db.Column(db.String(100), nullable=False)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)


class CustomEmoji(db.Model):
    """An image anyone can react and write with as :name:."""

    __tablename__ = "custom_emoji"

    name = db.Column(db.String(64), primary_key=True)
    image = db.Column(db.LargeBinary, nullable=False)
    mime = db.Column(db.String(40), nullable=False)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
