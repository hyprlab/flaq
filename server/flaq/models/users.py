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
    # A slow hash of the sign-in secret the app derives from the password
    # (docs/ENCRYPTION.md); the password itself never reaches the server.
    password_hash = db.Column(db.String(256), nullable=False)
    kdf_salt = db.Column(db.String(32), nullable=False, default="")
    kdf_iterations = db.Column(db.Integer, nullable=False, default=600000)
    # The identity: public keys, and the private ones sealed by the password.
    # keys_version counts identities; a reset makes the next one.
    public_key = db.Column(db.Text)
    signing_key = db.Column(db.Text)
    key_backup = db.Column(db.Text)
    keys_version = db.Column(db.Integer, nullable=False, default=0)
    # The identity's ML-KEM key (docs/ENCRYPTION.md), signed by it; null for
    # one made before, until an app with the password adds it.
    kem_key = db.Column(db.Text)
    kem_sig = db.Column(db.Text)
    # Accounts across servers (docs/IDENTITY.md): the account's permanent id,
    # from its first signing key; for an account from another home, that
    # home's domain and its name there (both null for this server's own).
    account_id = db.Column(db.String(26), unique=True, index=True)
    home = db.Column(db.String(260))
    home_name = db.Column(db.String(40))
    # This server's own accounts: the sealed list of the servers each is on.
    server_list = db.Column(db.Text)
    is_admin = db.Column(db.Boolean, default=False, nullable=False)
    # The roles held (permissions.py), loaded with the person.
    member_roles = db.relationship("MemberRole", lazy="selectin", viewonly=True)
    is_active = db.Column(db.Boolean, default=True, nullable=False)  # False: deactivated
    avatar = db.Column(db.LargeBinary)  # a 256px WebP, or none for initials
    avatar_version = db.Column(db.Integer, default=0, nullable=False)
    status_emoji = db.Column(db.String(64), default="", nullable=False)
    status_text = db.Column(db.String(100), default="", nullable=False)
    status_expires_at = db.Column(db.DateTime)
    away = db.Column(db.Boolean, default=False, nullable=False)  # set away by hand
    # What others see: online, idle, dnd or invisible (shown offline).
    presence = db.Column(db.String(10), default="online", nullable=False)
    # The profile others see beside the name: server-visible, like the name.
    pronouns = db.Column(db.String(40), default="", nullable=False)
    bio = db.Column(db.Text, default="", nullable=False)
    accent_color = db.Column(db.Integer)  # 0xRRGGBB, or none
    banner = db.Column(db.LargeBinary)  # a 680x240 WebP, or none
    banner_version = db.Column(db.Integer, default=0, nullable=False)
    # Notifications: whether @everyone and @here, and role mentions, call on them.
    suppress_everyone = db.Column(db.Boolean, default=False, nullable=False)
    suppress_roles = db.Column(db.Boolean, default=False, nullable=False)
    # Privacy: new direct messages from anyone here or only friends, and
    # whether anyone may send a friend request.
    allow_dms = db.Column(db.Boolean, default=True, nullable=False)
    allow_friend_requests = db.Column(db.Boolean, default=True, nullable=False)
    # Moderation: can read but not take part until then; removed by a kick
    # (an invite lets them back) as opposed to a ban (moderation.py).
    timeout_until = db.Column(db.DateTime)
    kicked_at = db.Column(db.DateTime)
    # Community: the rules accepted (screening), and onboarding answered.
    rules_accepted_at = db.Column(db.DateTime)
    onboarded = db.Column(db.Boolean, default=False, nullable=False)
    is_bot = db.Column(db.Boolean, default=False, nullable=False)  # made in Integrations, signed in by token
    nickname = db.Column(
        db.String(32), default="", nullable=False
    )  # shown in place of the name, as Discord's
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
    def create(
        cls,
        username: str,
        auth: str,
        name: str | None = None,
        is_admin: bool = False,
        handle: str | None = None,
    ) -> "User":
        """An account, with the sign-in secret its app derived from the
        password and the salt passwords.salt_for() gives for this address,
        and the handle chosen or one made from the address."""
        from ..passwords import iterations, salt_for

        handle = handle or cls.free_handle(username)
        user = cls(username=username, name=name, is_admin=is_admin, handle=handle)
        user.kdf_salt, user.kdf_iterations = salt_for(username), iterations()
        user.set_password(auth)
        db.session.add(user)
        db.session.commit()
        from ..channels import join_default_channels

        join_default_channels(user)
        return user

    @property
    def display_name(self) -> str:
        return self.nickname or self.name or self.handle or self.username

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

    @classmethod
    def create_with_password(cls, username: str, password: str, **kwargs) -> "User":
        """For the command line and the tests, which hold the password itself."""
        from ..passwords import auth_secret, iterations, salt_for

        return cls.create(username, auth_secret(password, salt_for(username), iterations()), **kwargs)

    def forget_identity(self) -> None:
        """After a reset nobody can open the old backup: the next sign-in
        makes a new identity, and other members share keys with it again."""
        self.public_key = self.signing_key = self.key_backup = self.kem_key = self.kem_sig = None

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
    # What the app proves to reach the server through Flaq Connect (docs/CONNECT.md).
    route_secret = db.Column(db.String(64), default="", nullable=False)
    # An account from another home: when its passport ends, unless renewed.
    expires_at = db.Column(db.DateTime)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
    last_used_at = db.Column(db.DateTime)

    user = db.relationship("User")

    @staticmethod
    def digest(token: str) -> str:
        return hashlib.sha256(token.encode()).hexdigest()


class CustomEmoji(db.Model):
    """An image anyone can react and write with as :name:."""

    __tablename__ = "custom_emoji"

    name = db.Column(db.String(64), primary_key=True)
    image = db.Column(db.LargeBinary, nullable=False)
    mime = db.Column(db.String(40), nullable=False)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)


class Sticker(db.Model):
    """A picture anyone can send on its own, as Discord's stickers."""

    __tablename__ = "stickers"

    id = db.Column(db.Integer, primary_key=True)
    name = db.Column(db.String(30), nullable=False)
    image = db.Column(db.LargeBinary, nullable=False)
    mime = db.Column(db.String(40), nullable=False)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)


class UserKey(db.Model):
    """Every identity a person has had, so what they signed before a reset
    still checks out after it (docs/ENCRYPTION.md)."""

    __tablename__ = "user_keys"
    __table_args__ = (db.UniqueConstraint("user_id", "version", name="uq_user_key"),)

    id = db.Column(db.Integer, primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    version = db.Column(db.Integer, nullable=False)
    public_key = db.Column(db.Text, nullable=False)
    signing_key = db.Column(db.Text, nullable=False)
    kem_key = db.Column(db.Text)
    kem_sig = db.Column(db.Text)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)


class KnownHome(db.Model):
    """Each home this server has taken an account from, with the key it
    signed with the first time: a home answering later with another key is
    refused (docs/IDENTITY.md)."""

    __tablename__ = "known_homes"

    domain = db.Column(db.String(260), primary_key=True)
    key = db.Column(db.Text, nullable=False)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
