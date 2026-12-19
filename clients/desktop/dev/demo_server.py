#!/usr/bin/env python3
"""A throwaway Flaq server for working on the desktop app: an empty data
directory, seeded with a conversation between Ada and Bob,
sealed as the apps seal it. Runs until interrupted.

    .venv/bin/python clients/desktop/dev/demo_server.py [PORT]

Sign in as admin@example.com or bob@example.com, password "password1".
"""

import signal
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path[:0] = [str(ROOT / "server"), str(ROOT / "tools")]

from tests.browser.conftest import Server  # noqa: E402
from tests.browser.test_visual import populate  # noqa: E402


def main() -> None:
    # Stopped by another tool, it stops the server it started and cleans up too.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    port = int(sys.argv[1]) if len(sys.argv) > 1 else None  # a free one unless given
    with tempfile.TemporaryDirectory(prefix="flaq-demo-") as data, Server(Path(data), port) as server:
        populate(server)
        print(server.url, flush=True)
        try:
            while True:
                time.sleep(3600)
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    main()
