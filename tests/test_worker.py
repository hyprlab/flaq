"""The background worker: one pass of work, and the thread that repeats it.

The thread is checked in a separate Python process, because it starts at most
once per process and these tests need to see it start.
"""

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

from tack import worker

ROOT = Path(__file__).resolve().parent.parent


def test_a_pass_commits_and_logs(app, caplog, monkeypatch):
    from tack.models import Setting, db

    def work():
        db.session.add(Setting(key="worked", value="1"))
        return 1

    monkeypatch.setattr(worker, "_work", work)
    caplog.set_level("INFO")
    worker.run_once(app)
    with app.app_context():
        assert db.session.get(Setting, "worked").value == "1"
    assert "background pass: 1 rows in" in caplog.text


def test_a_failed_pass_rolls_back_and_raises(app, monkeypatch):
    from tack.models import Setting, db

    def work():
        db.session.add(Setting(key="half-done", value="1"))
        db.session.flush()
        raise RuntimeError("broken")

    monkeypatch.setattr(worker, "_work", work)
    with pytest.raises(RuntimeError):
        worker.run_once(app)
    with app.app_context():
        assert db.session.get(Setting, "half-done") is None


def test_with_nothing_due_the_work_changes_nothing(app, admin):
    with app.app_context():
        assert worker._work() == 0


def upload(app, days_old: float, sent: bool = False) -> str:
    """A stored file, uploaded days_old days ago, attached to a message or not."""
    from datetime import timedelta

    from tack import storage
    from tack.models import File, Message, db, utcnow

    key = storage.new_key()
    storage.write_bytes(b"bytes", key)
    message_id = None
    if sent:
        message = Message(conversation_id=1, user_id=1, text="with a file")
        db.session.add(message)
        db.session.flush()
        message_id = message.id
    db.session.add(
        File(
            user_id=1,
            conversation_id=1,
            message_id=message_id,
            name="a.txt",
            mime="text/plain",
            kind="file",
            size=5,
            storage_key=key,
            created_at=utcnow() - timedelta(days=days_old),
        )
    )
    db.session.commit()
    return key


def test_the_work_prunes_uploads_never_sent(app, admin):
    from tack import storage
    from tack.models import File

    with app.app_context():
        stale, fresh, sent = upload(app, 2), upload(app, 0.5), upload(app, 2, sent=True)
        assert worker._work() == 1
        assert {f.storage_key for f in File.query.all()} == {fresh, sent}
        assert not storage.exists(stale) and storage.exists(fresh) and storage.exists(sent)


def test_the_work_clears_statuses_whose_time_is_up(app, admin, monkeypatch):
    from datetime import timedelta

    from tack import events
    from tack.models import User, db, utcnow

    published = []
    monkeypatch.setattr(events, "publish", lambda ids, event: published.append(event))
    with app.app_context():
        user = User.query.one()
        user.status_emoji, user.status_text = ":palm_tree:", "Away"
        user.status_expires_at = utcnow() - timedelta(minutes=1)
        db.session.commit()
        assert worker._work() == 1
        user = User.query.one()
        assert (user.status_emoji, user.status_text, user.status_expires_at) == ("", "", None)
    assert published[-1]["type"] == "user.updated" and published[-1]["user"]["status"]["text"] == ""


def test_a_pass_runs_only_with_the_lock(app, monkeypatch):
    """With several web workers, only the one that takes the broker's lock works."""
    calls = []
    monkeypatch.setattr(worker, "_work", lambda: calls.append(1) or 0)
    broker = app.extensions["broker"]
    monkeypatch.setattr(broker, "lock", lambda name, seconds: (name, seconds) == ("worker", 50) and not calls)
    worker.run_once(app)
    worker.run_once(app)
    assert calls == [1]


def run(script: str, tmp_path, **env) -> dict:
    """Run a script in a fresh interpreter against an empty data directory."""
    full_env = {**os.environ, "DATA_DIR": str(tmp_path), "SECRET_KEY": "x", **env}
    full_env.pop("WERKZEUG_RUN_MAIN", None)
    full_env.update(env)
    out = subprocess.run(
        [sys.executable, "-c", script], cwd=ROOT, env=full_env, capture_output=True, text=True, timeout=60
    )
    assert out.returncode == 0, out.stderr
    return json.loads(out.stdout.strip().splitlines()[-1])


THREADS = """
import json, threading
from tack import config, create_app
class C(config.Config):
    TESTING = {testing}
    DEBUG = {debug}
create_app(C)
create_app(C)
print(json.dumps([t.name for t in threading.enumerate() if t.name.endswith("-worker")]))
"""


@pytest.mark.parametrize(
    "minutes, testing, debug, run_main, expected",
    [
        ("5", False, False, None, ["tack-worker"]),  # once, though two apps were made
        ("0", False, False, None, []),
        ("5", True, False, None, []),
        ("5", False, True, None, []),  # the reloader's parent process
        ("5", False, True, "true", ["tack-worker"]),  # the reloader's child
    ],
)
def test_when_the_thread_starts(tmp_path, minutes, testing, debug, run_main, expected):
    env = {"WORKER_MINUTES": minutes}
    if run_main:
        env["WERKZEUG_RUN_MAIN"] = run_main
    script = THREADS.format(testing=testing, debug=debug)
    assert run(script, tmp_path, **env) == expected


LOOP = """
import json, logging, threading, time
calls, passes = [], []

class Stop(BaseException):
    pass

def fake_sleep(seconds):
    calls.append(seconds)
    if len(calls) >= 4:
        raise Stop

class InlineThread:
    # Runs the worker's thread in place; any other thread (presence) is left unstarted.
    def __init__(self, *args, **kwargs):
        self.target = kwargs.get("target") or args[1]
        self.args = kwargs.get("args", ())
        self.name = kwargs.get("name")
    def start(self):
        if self.name != "tack-worker":
            return
        try:
            self.target(*self.args)
        except Stop:
            pass

from tack import config, create_app, worker
from tack.models import set_setting
logged = []
class Collect(logging.Handler):
    def emit(self, record):
        logged.append(record.getMessage())
logging.getLogger().addHandler(Collect())

def work():
    passes.append(1)
    if len(passes) == 1:
        raise RuntimeError("first pass fails")
    if len(passes) == 2:
        set_setting("worker_minutes", "0")
    return 0
worker._work = work

class Quiet(config.Config):
    WORKER_MINUTES = 0
create_app(Quiet)
time.sleep, threading.Thread = fake_sleep, InlineThread

class C(config.Config):
    WORKER_MINUTES = 7
create_app(C)
print(json.dumps({"sleeps": calls, "passes": len(passes), "failed": "background work failed" in logged,
                  "thread": InlineThread.__name__}))
"""


def test_the_loop_rereads_the_cadence_and_survives_a_failure(tmp_path):
    result = run(LOOP, tmp_path)
    # Boot delay; a failed pass, logged; a good pass that sets the cadence to
    # 0; then no pass, waiting a minute at a time.
    assert result["sleeps"] == [20, 7 * 60, 7 * 60, 60]
    assert result["passes"] == 2 and result["failed"] is True
