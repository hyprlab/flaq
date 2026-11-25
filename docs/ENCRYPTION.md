# Encryption

What Tack encrypts, with which keys, and what that does and does not protect
against. The short version: everything travels over TLS, and message text,
file names and file contents are encrypted at rest with keys that live on the
server. It is the model Slack and most team chat use. It is not end-to-end
encryption; the last section says what that would take.

## In transit

Tack expects to be served over HTTPS behind a reverse proxy
([DOCUMENTATION.md](DOCUMENTATION.md#behind-a-reverse-proxy)). Pages, the API and the
WebSocket (`wss://`) all ride on that TLS connection. With
`SESSION_COOKIE_SECURE=1` the session cookie is never sent over plain HTTP and
responses carry `Strict-Transport-Security`.

Web Push notifications are encrypted for the receiving browser
(RFC 8291) before they leave the server, so the browser vendor's push service
relays them without being able to read them.

## At rest

| What | How |
| --- | --- |
| Message text | AES-256-GCM, a fresh 96-bit nonce per message, in the `Encrypted` column type |
| File names | The same |
| File contents and image previews | AES-256-GCM in 64 KiB chunks (below) |
| Search | A blind index of keyed hashes (below) |
| Everything else | Stored as is (see "What is not encrypted") |

**Keys.** One 256-bit master key, `TACK_MASTER_KEY`, or a key generated on
first start and kept in the data volume as `.master_key`. Separate keys for
messages, files and the search index are derived from it with HKDF-SHA256, so
each key has one job.

**Sealed values** are one version byte, the nonce, then the ciphertext and its
16-byte tag. GCM's tag means a changed byte is detected, not decrypted into
nonsense. The version byte leaves room for a new key or algorithm: a later
version reads the old ones and writes the new.

**Files** are stored as a header (a magic string and a random 8-byte prefix)
followed by chunks of 64 KiB of plaintext, each sealed with a nonce made of the
prefix and the chunk's number. The chunk's number and whether it is the last
are bound in as associated data, so chunks can't be reordered, dropped, or the
file cut short without decryption failing. Fixed-size chunks are what let a
video seek or a download resume: a byte range decrypts only the chunks it
covers.

**Search** can't read encrypted text, so each message also gets a blind
index: an HMAC-SHA256 (under its own key, truncated to 64 bits) of every word
and every word prefix of three letters or more, lower-cased and with accents
removed. A search hashes the words typed and looks for messages that have all
of them. The index reveals which messages share a word, and how often words
recur, to someone holding the database; it never reveals the words.

## What this protects against

- A copy of the database, a backup of it, or the disk it lived on, without
  the master key: message text, file names and search terms are unreadable.
- A copy of the files volume without the master key: files are unreadable.
- Tampering with stored messages or files: detected, not silently accepted.

## What it does not protect against

- **Anyone who controls the running server.** The key is on the server, so
  whoever has root on it, or can change the code it runs, can read
  everything. Choose who runs your instance accordingly.
- **Metadata.** Who is in which conversation, who wrote when, reactions,
  channel names and topics, people's names, file sizes and types are stored
  in the clear, because the server needs them to work.
- **A lost key.** Without the master key nothing encrypted can be recovered.
  Back it up apart from the database and the data volume
  ([DOCUMENTATION.md](DOCUMENTATION.md#backups)).

## Choosing your own key

Generate one and set it before the first start:

```sh
python3 -c "import secrets, base64; print(base64.urlsafe_b64encode(secrets.token_bytes(32)).decode())"
```

Put the result in `.env` as `TACK_MASTER_KEY=...`. Changing the key of an
instance that already has messages makes them unreadable; there is no
rotation command yet.

## End-to-end encryption

End-to-end encryption would mean the server never holds the keys: each
device has its own key pair and messages are encrypted to the devices of
everyone in the conversation. It changes what the server can do:

- search would run on each device, over what that device has downloaded;
- someone who joins a channel couldn't read its history unless a member's
  device re-shares the keys;
- every new device needs its keys from an existing one, or a recovery key;
- link previews, push notification text and server-side retention rules all
  need rethinking.

The native apps are where this becomes practical, since they can hold keys
safely. The likely first step is opt-in end-to-end encryption for direct
messages, built on an audited protocol (Messaging Layer Security, RFC 9420),
alongside the server-held encryption described here.
