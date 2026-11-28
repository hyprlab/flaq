#!/usr/bin/env python3
"""A throwaway Flaq server for working on the desktop app: an empty data
directory, seeded with the conversation the web client's screenshots show,
sealed as the web client seals it. Runs until interrupted.

    .venv/bin/python clients/desktop/dev/demo_server.py [PORT]

Sign in as admin@example.com or bob@example.com, password "password1".
"""

import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path[:0] = [str(ROOT / "server"), str(ROOT / "tools")]

from tests.browser.conftest import Server  # noqa: E402
from tests.browser.test_visual import populate  # noqa: E402


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="flaq-demo-") as data, Server(Path(data)) as server:
        if len(sys.argv) > 1:
            print("the port is chosen for you; ignoring", sys.argv[1], file=sys.stderr)
        populate(server)
        print(server.url, flush=True)
        try:
            while True:
                time.sleep(3600)
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    main()
