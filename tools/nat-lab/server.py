#!/usr/bin/env python3
"""A stand-in for the Flaq server behind the gate in tools/nat-lab.sh: the
loopback API the gate reads (gate_api.py) and a server name for the app to
ask for. Listed on the lab's Connect, invite-only, with a fixed invite
secret; RELAY, if set, is the relay and access key for Hide my home address.

    tools/nat-lab/server.py PORT INVITE_SECRET [RELAY_ADDR RELAY_KEY]
"""

import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT, SECRET = int(sys.argv[1]), sys.argv[2]
RELAY = {"addr": sys.argv[3], "key": sys.argv[4]} if len(sys.argv) > 4 else None


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/internal/gate/state":
            body = {
                "on": True,
                "id": "",
                "name": "Lab",
                "access": "invite",
                "hosts": ["connect.lab:8443"],
                "https": None,
                "invite_secret": SECRET,
                "invite_epoch": 1,
                "relay": RELAY,
                "claim": "lab-server",
                "contact": "lab@example.com",
            }
        elif self.path.startswith("/internal/gate/device/"):
            return self.send_error(404)
        else:
            body = {"server": {"name": "Lab server", "id": "", "registration": "closed"}}
        data = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass


ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
