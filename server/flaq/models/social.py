"""Between two people: friends, requests and blocks, and the private notes
someone keeps about another, sealed by their app (docs/ENCRYPTION.md)."""

from .base import db, utcnow

# How user_id stands toward other_id. A friendship is two "friend" rows; a
# request is "outgoing" from the asker and "incoming" to the other; a block
# is one row, the blocker's, and leaves the other's row alone.
KINDS = ("friend", "outgoing", "incoming", "blocked")


class Relationship(db.Model):
    __tablename__ = "relationships"
    __table_args__ = (db.UniqueConstraint("user_id", "other_id", name="uq_relationship"),)

    id = db.Column(db.Integer, primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    other_id = db.Column(
        db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True
    )
    kind = db.Column(db.String(10), nullable=False)
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)


class Note(db.Model):
    """What user_id wrote about about_id, sealed so only their apps read it."""

    __tablename__ = "notes"
    __table_args__ = (db.UniqueConstraint("user_id", "about_id", name="uq_note"),)

    id = db.Column(db.Integer, primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True)
    about_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), nullable=False)
    sealed = db.Column(db.Text, nullable=False)
    updated_at = db.Column(db.DateTime, default=utcnow, onupdate=utcnow, nullable=False)
