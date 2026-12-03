"""Roles and permissions as Discord has them (permissions.py): roles, which
people hold them, and the overwrites a category or channel puts on a role or
one person."""

from .base import db, utcnow


class Role(db.Model):
    """A role: its name and color, its place among the others (higher is
    more), whether the member list shows its people apart (hoist) and whether
    anyone may mention it, and the permissions it gives. Exactly one is
    @everyone (is_default), which everyone holds, and one is Admin
    (is_admin_role), which the server's admins hold, and one Owner
    (is_owner_role), which the server's owner holds: they have no member
    rows, since who holds them is `User.is_admin` and the `owner_id` setting
    (permissions.role_ids)."""

    __tablename__ = "roles"

    id = db.Column(db.Integer, primary_key=True)
    name = db.Column(db.String(100), nullable=False)
    color = db.Column(db.Integer, default=0, nullable=False)  # 0xRRGGBB; 0 is none
    position = db.Column(db.Integer, default=0, nullable=False)
    hoist = db.Column(db.Boolean, default=False, nullable=False)
    mentionable = db.Column(db.Boolean, default=False, nullable=False)
    permissions = db.Column(db.BigInteger, default=0, nullable=False)
    is_default = db.Column(db.Boolean, default=False, nullable=False)
    is_admin_role = db.Column(db.Boolean, default=False, nullable=False)
    is_owner_role = db.Column(db.Boolean, default=False, nullable=False)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)


class MemberRole(db.Model):
    __tablename__ = "member_roles"
    __table_args__ = (db.UniqueConstraint("user_id", "role_id", name="uq_member_role"),)

    id = db.Column(db.Integer, primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    role_id = db.Column(db.Integer, db.ForeignKey("roles.id", ondelete="CASCADE"), nullable=False, index=True)


class Overwrite(db.Model):
    """On a category or a channel: permissions allowed and denied there to a
    role, or to one person (user_id)."""

    __tablename__ = "overwrites"

    id = db.Column(db.Integer, primary_key=True)
    conversation_id = db.Column(db.Integer, db.ForeignKey("conversations.id", ondelete="CASCADE"), index=True)
    category_id = db.Column(db.Integer, db.ForeignKey("categories.id", ondelete="CASCADE"), index=True)
    role_id = db.Column(db.Integer, db.ForeignKey("roles.id", ondelete="CASCADE"))
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"))
    allow = db.Column(db.BigInteger, default=0, nullable=False)
    deny = db.Column(db.BigInteger, default=0, nullable=False)
