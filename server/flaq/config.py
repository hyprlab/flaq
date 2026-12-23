"""Configuration.

Everything an operator can change is an environment variable with a working
default, so the app starts with no configuration at all. Values an admin
changes while the app runs live in the ``settings`` table instead (see
``models.get_setting``); the variables here are only the fresh-install
defaults for those.
"""

import hashlib
import os
import secrets
from pathlib import Path

from .i18n import N_

BASE_DIR = Path(__file__).resolve().parent.parent
# Translated where it is shown (templating.py), unless APP_TAGLINE replaces it.
TAGLINE = N_("Private messaging on your own server, end-to-end encrypted.")


def write_once(path: Path, data: bytes) -> bytes:
    """Make path hold data, unless another process got there first: then its
    data wins. Every web worker starts at once on a fresh install, and two
    workers each generating a key would encrypt with a key that is then lost.
    The file is written aside and linked into place, which only one can do."""
    tmp = path.with_name(f"{path.name}.{os.getpid()}.tmp")
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "wb") as f:
        f.write(data)
    try:
        os.link(tmp, path)
    except FileExistsError:
        pass
    finally:
        tmp.unlink()
    return path.read_bytes()


def _secret_key(data_dir: Path) -> str:
    """SECRET_KEY from the environment, otherwise a generated one kept in the
    data directory, so sessions survive a restart."""
    env = os.environ.get("SECRET_KEY")
    if env:
        return env
    keyfile = data_dir / ".secret_key"
    if keyfile.exists():
        return keyfile.read_text().strip()
    return write_once(keyfile, secrets.token_hex(32).encode()).decode().strip()


def _cookie_name(kind: str, key: str) -> str:
    """Named after the secret key, so each install has its own. Browsers share
    cookies between the ports of one host: under Flask's default names, any
    other app at the same address signed this one out when it set its own."""
    return f"flaq_{kind}_{hashlib.blake2b(key.encode(), digest_size=4).hexdigest()}"


def _flag(name: str, default: str) -> bool:
    return os.environ.get(name, default).strip().lower() not in ("0", "false", "no", "")


def _int(name: str, default: int) -> int:
    try:
        return int(os.environ.get(name, default))
    except ValueError:
        return default


def _database_url(data_dir: Path) -> str:
    """DATABASE_URL, or SQLite in the data directory. A bare postgresql://
    URL gets the psycopg2 driver, the one psycogreen makes cooperative."""
    url = os.environ.get("DATABASE_URL") or f"sqlite:///{data_dir / 'flaq.db'}"
    for prefix in ("postgresql://", "postgres://"):
        if url.startswith(prefix):
            return "postgresql+psycopg2://" + url[len(prefix) :]
    return url


def _engine_options() -> dict:
    """A bigger pool for PostgreSQL, where hundreds of sockets share each
    worker; SQLite keeps SQLAlchemy's defaults."""
    options = {"pool_pre_ping": True}
    if os.environ.get("DATABASE_URL", "").startswith("postgres"):
        options.update(pool_size=_int("DB_POOL_SIZE", 10), max_overflow=20, pool_recycle=1800)
    return options


def _sign_in(data_dir: Path) -> type:
    """The settings for staying signed in: the key and the cookies it signs.
    A base class of Config."""

    class SignIn:
        SECRET_KEY = _secret_key(data_dir)
        # The session cookie; SESSION_COOKIE_SECURE=1 once it is served over HTTPS.
        SESSION_COOKIE_NAME = _cookie_name("session", SECRET_KEY)
        REMEMBER_COOKIE_NAME = _cookie_name("remember", SECRET_KEY)
        SESSION_COOKIE_HTTPONLY = True
        SESSION_COOKIE_SAMESITE = "Lax"
        SESSION_COOKIE_SECURE = _flag("SESSION_COOKIE_SECURE", "0")
        REMEMBER_COOKIE_HTTPONLY = True
        REMEMBER_COOKIE_SAMESITE = "Lax"
        REMEMBER_COOKIE_SECURE = SESSION_COOKIE_SECURE

    return SignIn


def from_environment() -> type:
    """The configuration as the environment has it now. Config, below, is
    this read once at import; a test builds its own after setting variables."""
    # Runtime state (the SQLite file, the generated secret key) lives here. In
    # Docker it is the /data volume; locally it is ./var, which git ignores. The
    # repository's own data/ directory holds tracked assets and is a different thing.
    data_dir = Path(os.environ.get("DATA_DIR", BASE_DIR / "var"))
    data_dir.mkdir(parents=True, exist_ok=True)

    class Config(_sign_in(data_dir)):
        APP_NAME = os.environ.get("APP_NAME", "Flaq")
        APP_TAGLINE = os.environ.get("APP_TAGLINE", TAGLINE)

        SQLALCHEMY_DATABASE_URI = _database_url(data_dir)
        SQLALCHEMY_TRACK_MODIFICATIONS = False
        SQLALCHEMY_ENGINE_OPTIONS = _engine_options()

        # How many reverse proxies sit in front (Cloudflare Tunnel, Caddy...); 0
        # trusts no X-Forwarded-* header. Too high lets a client spoof its IP.
        TRUST_PROXY = _int("TRUST_PROXY", 0)
        # https://chat.example.com: plain-HTTP visits are sent there.
        PUBLIC_URL = os.environ.get("PUBLIC_URL", "").strip().rstrip("/")

        # Cloudflare Turnstile. Leave both unset to run without the challenge.
        TURNSTILE_SITE_KEY = os.environ.get("TURNSTILE_SITE_KEY", "")
        TURNSTILE_SECRET_KEY = os.environ.get("TURNSTILE_SECRET_KEY", "")
        # Where KLIPY's API is: another address only to try GIFs without a key.
        KLIPY_API = os.environ.get("KLIPY_API", "https://api.klipy.com/api/v1").rstrip("/")

        # ——— Fresh-install defaults; an admin overrides these at runtime ———
        ALLOW_REGISTRATION = _flag("ALLOW_REGISTRATION", "1")
        # Background worker cadence, in minutes. 0 keeps the thread from starting.
        WORKER_MINUTES = _int("WORKER_MINUTES", 1)
        # The largest upload, in megabytes.
        MAX_UPLOAD_MB = _int("MAX_UPLOAD_MB", 1024)

        # The largest request Flask will read: the upload limit's ceiling.
        MAX_CONTENT_LENGTH = 4096 * 1024 * 1024

    for key, value in (_links() | _runtime(data_dir)).items():
        setattr(Config, key, value)
    return Config


def _links() -> dict:
    """Where the pages send people off the server."""
    return {
        # Where the About section's Source link points. Empty hides the link.
        "SOURCE_URL": os.environ.get("SOURCE_URL", "https://github.com/hyprlab/flaq"),
        # Where an invite link's page sends people who don't have the app yet.
        "APP_DOWNLOAD_URL": os.environ.get("APP_DOWNLOAD_URL", "https://flaq.dev/#install"),
    }


def _runtime(data_dir: Path) -> dict:
    """Where files and keys live, and how workers talk to each other."""
    return {
        "DATA_DIR": data_dir,
        # Uploaded files, encrypted, under the data volume.
        "FILES_DIR": data_dir / "files",
        # PBKDF2 rounds for new accounts (docs/ENCRYPTION.md). Stored per
        # account: raising it applies to accounts made afterwards.
        "KDF_ITERATIONS": _int("KDF_ITERATIONS", 600000),
        # New accounts the apps may make from one address in an hour.
        "SIGN_UPS_PER_HOUR": _int("SIGN_UPS_PER_HOUR", 10),
        # Redis fans events out between web workers and keeps presence. Unset,
        # everything stays in one process, which then must be the only one.
        "REDIS_URL": os.environ.get("REDIS_URL", ""),
        # Flaq Connect is paused (docs/CONNECT.md): 1 shows its admin page,
        # to list the server on a Connect, as before.
        "FLAQ_CONNECT": _flag("FLAQ_CONNECT", "0"),
        # Calls, through the LiveKit server start.sh runs beside the web
        # workers (livekit_api.py); FLAQ_CALLS=0 leaves both out.
        "CALLS": _flag("FLAQ_CALLS", "1"),
        "LIVEKIT_URL": os.environ.get("LIVEKIT_URL", "http://127.0.0.1:7880").rstrip("/"),
    }


Config = from_environment()
