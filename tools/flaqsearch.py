"""Search's blind index (docs/ENCRYPTION.md#search), as the reference
implementation (flaqcrypto.py) gives it: every word and word prefix, hashed
under an epoch's search key, so the server matches what it can't read."""

import hashlib
import hmac
import re
import unicodedata

MIN_PREFIX = 3
MAX_WORD = 24
MAX_TOKENS = 400
MARKUP_RE = re.compile(r"<[@#!][^>]*>")
WORD_RE = re.compile(r"[^\W_]+")


def words(text: str) -> list[str]:
    plain = unicodedata.normalize("NFKD", MARKUP_RE.sub(" ", text).lower())
    plain = "".join(c for c in plain if not unicodedata.combining(c))
    return WORD_RE.findall(plain)


def _token(searchkey: bytes, term: str) -> str:
    return hmac.new(searchkey, term.encode(), hashlib.sha256).hexdigest()[:16]


def index_tokens(text: str, searchkey: bytes) -> list[str]:
    terms: set[str] = set()
    for word in words(text):
        word = word[:MAX_WORD]
        if len(word) < 2:
            continue
        terms.add(word)
        terms.update(word[:n] for n in range(MIN_PREFIX, len(word)))
        if len(terms) >= MAX_TOKENS:
            break
    return sorted(_token(searchkey, t) for t in terms)


def query_tokens(query: str, searchkey: bytes) -> list[str]:
    return [_token(searchkey, w[:MAX_WORD]) for w in dict.fromkeys(words(query)) if len(w) >= 2]
