# Post-quantum encryption

Flaq's end-to-end encryption is built to hold up against quantum computers
as well as today's. This page explains what that means, what Flaq does
about it, and what it doesn't cover yet. [ENCRYPTION.md](ENCRYPTION.md) is
the specification; this is the overview.

## The threat

The public-key cryptography most of the internet relies on, Flaq's P-256
included, could be broken by a large enough quantum computer. None exists
today, and nobody knows when one will. The risk is already real, though,
because of **harvest now, decrypt later**: someone who copies a server's
database, its backups or its network traffic today can keep the copy and
open it once they have a quantum computer.

Private messages often stay sensitive for years, so Flaq protects what it
stores now against that future, not only against attackers who exist today.

## What Flaq does

**Hybrid key exchange.** Every key that unlocks messages, files and calls
reaches each person through two key exchanges at once:

- **ECDH on P-256**, the classical exchange Flaq has always used;
- **ML-KEM-768**, the post-quantum key encapsulation NIST standardized in
  2024 as FIPS 203.

Both results go into the key that wraps the secret, so opening it means
breaking both. If ML-KEM, still young, turns out to have a weakness, P-256
still protects the message, exactly as before. If a quantum computer breaks
P-256, ML-KEM still protects it. This is the same hybrid approach TLS,
Signal and iMessage use.

It covers:

- each conversation's keys, which open its messages, files, thread names,
  link previews and search;
- each call's keys, which seal its voice, video and screen sharing;
- the keys to a webhook's message while the server holds it sealed.

**Symmetric encryption that already holds.** Messages, files, backups and
search use AES-256-GCM, HKDF-SHA256, HMAC-SHA256 and PBKDF2-SHA256. The
best known quantum attack on these, Grover's algorithm, at most halves
their strength, which leaves 256-bit keys with a comfortable margin. They
need no change.

**Keys a server can't swap.** Each person's ML-KEM public key is signed by
their identity, and apps check the signature before using it. Once an app
has seen someone's ML-KEM key it remembers it, and keeps wrapping keys for
them with it even if a server stops listing it. A server therefore can't
quietly take the post-quantum half away from anyone an app has already
seen it for.

**Post-quantum connections.** The desktop app's HTTPS connections offer
the hybrid X25519MLKEM768 key exchange. A connection uses it when the
server's TLS front end offers it too: Caddy built with Go 1.24 or later
does by default, and nginx does with OpenSSL 3.5 or later. This protects
what travels outside the end-to-end encryption, such as metadata.

## How existing accounts move over

Nobody has to manage a key.

- **New accounts** get an ML-KEM key from the start.
- **Existing accounts** get one the next time someone signs in. An app that
  was already signed in asks for the password once; it never asks again
  after that. The new key is kept in the same password-sealed backup as the
  rest of the person's keys, so every app they sign in to finds it there.
- **Conversations** switch to hybrid keys as soon as every member has an
  ML-KEM key: the next message sent starts a new key that only hybrid
  envelopes carry. A conversation that has someone still without one keeps
  its current key until they have one, since a key is only as safe as its
  weakest copy.
- **Bots** made with Flaq's Python bot library add an ML-KEM key the next
  time they start on the updated library.

## What isn't covered yet

- **Messages from before the switch.** A conversation's keys from before it
  moved to hybrid keys were only ever wrapped with P-256. Someone who copied
  the server's data before then, and later has a quantum computer, could
  open those messages. Everything after the switch is protected.
- **Signatures.** Flaq still signs with ECDSA on P-256. A signature proves
  who sent a message at the moment it arrives, so this matters only once a
  quantum computer exists: then it could forge new signatures, but it could
  not use them to read anything recorded earlier. Post-quantum signatures
  (ML-DSA) are about 3.3 KB each, which every message would carry. They are
  left for a later version, before quantum computers are a practical
  threat.
- **The call's transport.** WebRTC's own connection encryption is
  classical, but it only wraps frames the apps have already sealed with
  keys that came through hybrid envelopes.
- **What a server sees anyway.** Metadata, and a webhook's words as they
  arrive (see [ENCRYPTION.md](ENCRYPTION.md#what-is-and-isnt-encrypted)),
  are visible to the server whatever the cryptography.

## Checking it

The format is in [ENCRYPTION.md](ENCRYPTION.md). The reference
implementation (`tools/flaqcrypto.py`, with `server/flaq/kem.py`) and the
apps' core (`crates/flaq-core`, `src/kem.rs`) are held to each other by
shared test vectors, checked in both directions on every change.
