#!/usr/bin/env python3
"""Seeds a server for trying calls (calls.sh): Ada (the admin) and Bob with
their keys, a conversation between them, a voice channel, #lounge, and a
stage channel, #town-hall. The
server must be fresh, with LiveKit running: the image, not demo_server.py.

    .venv/bin/python clients/desktop/dev/call_seed.py http://10.0.1.14:8196
"""

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path[:0] = [str(ROOT / "server"), str(ROOT / "tools")]

from tests.browser.test_visual import populate  # noqa: E402


class At:
    def __init__(self, url: str):
        self.url = url


admin, _bob = populate(At(sys.argv[1]))
lounge = admin.post("/api/v1/channels", {"name": "lounge", "channel_type": "voice"})["conversation"]
stage = admin.post("/api/v1/channels", {"name": "town-hall", "channel_type": "stage"})["conversation"]
admin.send("PATCH", f"/api/v1/conversations/{stage['id']}", {"voice_status": "Ask us anything"})
print(f"#lounge is conversation {lounge['id']}, #town-hall {stage['id']}")
