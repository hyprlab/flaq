"""The server's own modules that need nothing of Flask (passports.py,
kem.py, webhook_crypto.py), for the reference implementation and the tools,
which use the server's copy rather than one of their own."""

import importlib
import importlib.util
import sys
from pathlib import Path


def server_module(name: str):
    """server/flaq/<name>.py: the server's own module where the server is
    importable, as in its tests, so there is one copy loaded; otherwise
    loaded from its file, which needs `cryptography` and nothing of the
    server, so the tools run where Flask isn't installed."""
    try:
        return importlib.import_module(f"flaq.{name}")
    except ImportError:
        pass
    if f"flaq_{name}" not in sys.modules:
        path = Path(__file__).resolve().parent.parent / "server" / "flaq" / f"{name}.py"
        spec = importlib.util.spec_from_file_location(f"flaq_{name}", path)
        sys.modules[f"flaq_{name}"] = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(sys.modules[f"flaq_{name}"])
    return sys.modules[f"flaq_{name}"]
