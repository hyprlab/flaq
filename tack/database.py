"""How every SQLite connection is set up.

Registered on import (models.py imports this), for every engine in the
process: WAL lets the web threads read while the worker writes; busy_timeout
makes a writer wait for the lock instead of failing at once; SQLite leaves
foreign keys off unless asked.
"""

from sqlalchemy import event
from sqlalchemy.engine import Engine


@event.listens_for(Engine, "connect")
def _sqlite_pragmas(dbapi_conn, _record):
    if type(dbapi_conn).__module__.startswith("sqlite3"):
        cur = dbapi_conn.cursor()
        cur.execute("PRAGMA journal_mode=WAL")
        cur.execute("PRAGMA synchronous=NORMAL")
        cur.execute("PRAGMA busy_timeout=5000")
        cur.execute("PRAGMA foreign_keys=ON")
        cur.close()
        # The sqlite3 driver starts transactions its own way, which breaks
        # SAVEPOINT: releasing one would commit it. With the driver's handling
        # off, SQLAlchemy begins each transaction itself (below), and
        # db.session.begin_nested() rolls back as it should.
        dbapi_conn.isolation_level = None


@event.listens_for(Engine, "begin")
def _sqlite_begin(conn):
    if conn.dialect.name == "sqlite":
        conn.exec_driver_sql("BEGIN")
        conn.info["tack_reading"] = True


@event.listens_for(Engine, "savepoint")
def _sqlite_savepoint(conn, _name):
    conn.info["tack_reading"] = False  # COMMIT below would end the savepoint too


@event.listens_for(Engine, "before_cursor_execute")
def _sqlite_fresh_write(conn, cursor, statement, _params, _context, _executemany):
    """Take the write lock on a fresh snapshot. A transaction that has only
    read so far holds a snapshot from its first SELECT; if anyone committed
    since, its first write fails at once with SQLITE_BUSY_SNAPSHOT ("database
    is locked"), which no busy_timeout waits out. That happens whenever a
    request reads (signs the user in) and then waits (for the rest of its
    body, a slow client), or with several workers. Nothing has been written
    yet, so ending the read and beginning again loses nothing; it reads as
    PostgreSQL's READ COMMITTED does."""
    if not conn.info.get("tack_reading") or conn.dialect.name != "sqlite":
        return
    if statement.lstrip()[:6].upper() in ("INSERT", "UPDATE", "DELETE"):
        conn.info["tack_reading"] = False
        cursor.connection.execute("COMMIT")
        cursor.connection.execute("BEGIN IMMEDIATE")
