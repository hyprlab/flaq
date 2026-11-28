#!/usr/bin/env python3
"""Sends one message as someone else, sealed as the web client seals it,
to see the desktop app receive it live.

    .venv/bin/python clients/desktop/dev/say.py URL EMAIL TEXT [CHANNEL]
"""

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path[:0] = [str(ROOT / "server"), str(ROOT / "tools")]

from tests.browser.conftest import Api, _ServerRef  # noqa: E402

url, email, text = sys.argv[1:4]
api = Api(_ServerRef(url)).login(email, "password1")
print(api.message(text, sys.argv[4] if len(sys.argv) > 4 else "general")["id"])
