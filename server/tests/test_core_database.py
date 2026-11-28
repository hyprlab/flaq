"""SQLite under concurrent requests: a write after a read never fails on a
stale snapshot, and savepoints still roll back."""

from sqlalchemy.orm import Session

from flaq.models import Setting, db


def test_a_write_after_someone_elses_commit(app):
    """A request that read, waited (a slow body, another worker) and then
    writes after someone else committed. SQLite refuses that write at once
    ("database is locked") unless the transaction starts again first."""
    with app.app_context(), Session(db.engine) as slow, Session(db.engine) as quick:
        assert slow.get(Setting, "a") is None  # its snapshot starts here
        quick.add(Setting(key="b", value="1"))
        quick.commit()
        slow.add(Setting(key="a", value="1"))
        slow.commit()
        assert slow.get(Setting, "b").value == "1"


def test_a_savepoint_before_the_first_write_still_rolls_back(app):
    with app.app_context(), Session(db.engine) as session:
        session.get(Setting, "x")
        try:
            with session.begin_nested():
                session.add(Setting(key="inner", value="1"))
                session.flush()
                raise ValueError
        except ValueError:
            pass
        session.add(Setting(key="outer", value="1"))
        session.commit()
        assert session.get(Setting, "inner") is None and session.get(Setting, "outer").value == "1"
