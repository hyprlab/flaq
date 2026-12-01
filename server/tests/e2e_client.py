"""The Python client the tests drive, kept in tools/flaqclient.py so bots
use the same one (bots/flaqbot.py), and its transport over Flask's test
client."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))

from flaqclient import CODE_RE, Person, RequestsTransport, tc  # noqa: E402
from flaqclient import headers as auth_headers  # noqa: E402

__all__ = ["CODE_RE", "FlaskTransport", "Person", "RequestsTransport", "tc"]


class FlaskTransport:
    def __init__(self, client, csrf: str):
        self.client, self.csrf, self.token = client, csrf, None

    def __call__(self, method: str, path: str, body=None, files=None):
        headers = auth_headers(self)
        if files is not None:
            resp = self.client.open(
                path, method=method, data=files, headers=headers, content_type="multipart/form-data"
            )
        else:
            resp = self.client.open(path, method=method, json=body, headers=headers)
        return resp.status_code, resp.get_json(silent=True) or {}, resp.data
