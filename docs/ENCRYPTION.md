# Encryption

Messages and files in Flaq are end-to-end encrypted: they are encrypted in
the sender's app and decrypted in the recipients' apps, and the server only
ever holds ciphertext and the keys to it wrapped for each person. Nobody with
the server, its database or its backups can read them, the people who run it
included. People never see a key: their password unlocks everything, on any
device, and other members' apps share what a newcomer needs without anyone
doing anything.

This page is the specification. The reference implementation the tests use
(`tools/flaqcrypto.py`), the apps' core (`crates/flaq-core`, held to the
reference by `tests/vectors.json` both ways) and the phone apps to come must
all follow it byte for byte. The admin console derives the sign-in secret in
the browser (`server/flaq/static/js/e2e-identity.js`) and does nothing else
here.

## What is and isn't encrypted

| End-to-end encrypted | Visible to the server |
| --- | --- |
| Message text, edits included | Who is in which conversation, who wrote when, thread structure |
| Threads' names and forum posts' titles | Whether a thread is archived; a forum's tags and which a post has |
| A poll's question and answers | How many answers a poll has, when it ends, and who voted for which number |
| File contents, names, types, image previews and dimensions | A file's size and kind (image, video, audio, file) |
| Search terms (a blind index the server can't reverse) | Who a message mentions, so it can badge and notify them |
| Each person's private keys (a backup sealed by their password) | Reactions, pins, saves, read positions |
| Notes you keep about people | Friends, friend requests and blocks; whether you have a note about someone |
| Calls' voice, video and screen sharing | Who is in which call and since when; mute, deafen, camera and stream on or off; how much each sends, and when |
| | Channel names, topics and descriptions; people's names, statuses, avatars, banners, pronouns and About Me; who shows as online, idle or do not disturb, and that someone chose invisible; custom emoji and stickers (which sticker a message sends is sealed) |
| | System lines such as "joined" and "renamed the channel" |
| | Bots' slash commands' names, descriptions and options; who a message is shown to alone |
| | A webhook's message as it arrives, in plain text from the service posting it: the server seals it at once and keeps nothing in plain |
| | What is typed into the GIF picker, which the server passes to KLIPY; the GIF sent is a sealed file |

Everything also travels over TLS.

## Building blocks

Only primitives every platform has natively: CryptoKit on Apple platforms,
the JCA on Android, `cryptography` in Python, and, for what the admin
console derives, WebCrypto in browsers.

| | |
| --- | --- |
| Key agreement | ECDH on P-256, with ML-KEM-768 (FIPS 203) beside it: hybrid, never ML-KEM alone ([POST-QUANTUM.md](POST-QUANTUM.md)) |
| Signatures | ECDSA on P-256 with SHA-256 (the signature hashes the bytes given), encoded as `r ‖ s` (64 bytes) |
| Encryption | AES-256-GCM, 96-bit random nonces, 128-bit tags |
| Key derivation | HKDF-SHA256 with an empty salt; PBKDF2-SHA256 for passwords |
| Search index | HMAC-SHA256, truncated to 8 bytes |

Binary values travel as unpadded base64url; `eph SPKI` in a signed string is its DER bytes. Public keys are SubjectPublicKeyInfo
(SPKI) DER; private keys in the backup are PKCS #8 DER. An ML-KEM public key
is its raw 1,184-byte encapsulation key, and its private key is the 64-byte
seed FIPS 203 makes it from (`d ‖ z`). `‖` is concatenation,
and `|` inside a quoted label is a literal character. Integers in labels are
written in decimal.

## Passwords and the identity

**Deriving.** The server gives out a 16-byte salt and an iteration count per
account (`GET /api/v1/auth/prelogin?email=`; an unknown address gets a stable
made-up salt, so the answer doesn't reveal who has an account).

```
master   = PBKDF2-SHA256(password UTF-8, salt, iterations, 32 bytes)
auth     = HKDF(master, info "flaq/auth", 32 bytes)     → base64url, sent as the sign-in secret
backupk  = HKDF(master, info "flaq/backup", 32 bytes)   → AES-256-GCM key, never sent
```

The server stores a slow hash of `auth`, so it can check sign-ins without ever
learning the password or `backupk`. Password length rules are the app's to
enforce, since the server never sees the password.

**The identity** is three key pairs per person: an ECDH key and an ML-KEM
key for receiving keys, and an ECDSA key for signing. They are made once,
on the first sign-in, and uploaded with a backup of the private halves:

```
backup  = base64url(nonce ‖ AES-256-GCM(backupk, nonce, JSON{"ecdh": pkcs8, "sign": pkcs8, "kem": seed},
                                        aad "flaq/backup|<user id>"))
kem_sig = ECDSA(sign_private, "flaq/kem|" ‖ kem public key)
```

The ML-KEM public key goes to the server with the identity's signature over
it (`kem_key`, `kem_sig`), and apps use it only once the signature checks
out against the identity's signing key, so a server can't put its own in
its place. It needs no new identity version and leaves the security code as
it is: the signing key in the code vouches for it.

**Identities made before ML-KEM** have no `"kem"` in their backup. The first
app to hold the password afterwards, at a sign-in or by asking for it once
on an app signed in from before, makes the seed, seals the backup again
with it, and gives the server the public key (`PUT /api/v1/keys/kem`). An
app that finds `"kem"` in the backup takes it from there; the vault keeps
it beside the other keys. A server holding no backup for the person, one
from another home ([IDENTITY.md](IDENTITY.md)), takes the signed key alone
from any of their apps that has it.

Signing in on another device fetches the backup and opens it with the
password. The app then keeps both private keys in storage only the person
can read and forgets the password. Changing the password seals
the same backup under the new `backupk`.

**A reset** by an admin can't recover the backup, which only the old password
opens. It discards the identity: the person's next sign-in makes a new one,
their `keys_version` goes up, and other members' apps share the
conversations' keys again to the new identity. History survives as long as
one other member of each conversation still has its keys.

## Conversation keys

Who holds a channel's keys follows who may see it (docs/API.md#roles):
giving someone a role or an overwrite that lets them see a channel makes them
a member, and their apps are shared its keys; taking it away removes them and
the next message goes under a new epoch. Unlike Discord's Administrator, a
server admin outside a private channel doesn't see it until someone, perhaps
the admin, lets them in where the channel's members can see it happen.

Every conversation has numbered **epochs**, each with a random 32-byte
`secret`. From it:

```
msgkey    = HKDF(secret, info "flaq/msg|<conversation id>|<epoch>", 32 bytes)      AES-256-GCM
searchkey = HKDF(secret, info "flaq/search|<conversation id>|<epoch>", 32 bytes)   HMAC-SHA256
```

**An envelope** carries an epoch's secret to one person. Where the
recipient's identity has an ML-KEM key, it is hybrid: the key that wraps
the secret needs both exchanges, so opening it means breaking both P-256
and ML-KEM.

```
eph       = a fresh ECDH key pair
(kct, kss)= ML-KEM-768.Encaps(recipient.kem_public)        only for a recipient with an ML-KEM key
label     = "flaq/wrap|<conversation id>|<epoch>|<recipient id>|<recipient keys_version>"
kek       = HKDF(ECDH(eph.private, recipient.ecdh_public) ‖ kss, info label, 32 bytes)
ct        = AES-256-GCM(kek, nonce, secret, aad label)
signer    = "|<wrapper id>|<wrapper keys_version>"
sig       = ECDSA(wrapper.sign_private, label ‖ signer ‖ eph SPKI ‖ kct ‖ nonce ‖ ct)
envelope  = {"eph": SPKI, "iv": nonce, "ct": ct, "by": wrapper id, "kv": wrapper keys_version,
             "rv": recipient keys_version, "sig": sig, "kem": kct}
```

Without an ML-KEM key, `kct` and `kss` are empty and `"kem"` is left out:
the envelope every version before ML-KEM made. The signature covers `kct`,
so dropping it leaves an envelope that doesn't check out. Once an app has
seen someone's ML-KEM key it remembers it (Trusting keys, below) and wraps
for them only this way, even if the server stops listing it.

The server refuses an envelope whose `rv` isn't the recipient's identity now
(409): their password was reset while it was being made, and the app makes it
again for the new identity. A recipient checks the signature against the signing key of the wrapper's
identity `kv`, and that the wrapper is a member, before trusting the secret.
The server keeps every identity a person has had (`GET
/api/v1/users/<id>/keys`), so what someone signed before a reset still
checks out afterwards.

**Rotation.** A new epoch is made by whichever app next needs one, with
envelopes for every member who has an identity:

- when the conversation has no epoch yet (a new channel or direct message);
- after a member leaves or is removed (the server sets `needs_rotation`), so
  they can't read what follows;
- when the app about to send has no key for the current epoch (a newcomer
  nobody has shared keys with yet), so it can post at once;
- when every member with an identity has an ML-KEM key and someone still
  holds the current epoch in an envelope without one (the server says
  `classic`), so what follows is under a secret only hybrid envelopes
  carry. An epoch is only as safe as its weakest envelope.

The server accepts `epoch = current + 1` only, with envelopes for exactly the
members who have identities; a second app rotating at the same moment gets
409 and uses the epoch that won.

**Sharing.** Newcomers read the whole history, as in Slack: any member's app
that holds an epoch shares it with members who lack it. The server lists what
each app can share (`GET /api/v1/keys/requests`) and tells members when there
is something to share (the `keys.needed` event); apps answer in the
background. A member who has no identity yet (an account made by an admin and
never used) is left out of envelopes and gets them shared on their first
sign-in.

## Messages

```
payload = JSON {"text": ..., "kind": "text"|"me"|"thread", "files": [file entries], "fmt": 2, "poll": {"question", "answers": [...]},
                "embeds": [{"url", "site", "title", "description", "color", "image": file entry, "bare"}],
                "forward": {"conversation_id", "message_id", "at"}, "sticker": {"id", "name"},
                "interaction": {"type", "bot_id", "command", "options", "message_id", "custom_id"},
                "components": [{"type", "label", "style", "custom_id", "url"}]}
aad     = "flaq/msg|<conversation id>|<epoch>|<sender id>|<sender keys_version>"
ct      = AES-256-GCM(msgkey, nonce, payload UTF-8, aad)
sig     = ECDSA(sender.sign_private, aad ‖ nonce ‖ ct)
cipher  = {"v": 1, "epoch": epoch, "kv": sender keys_version, "iv": nonce, "ct": ct, "sig": sig}
```

`fmt` says which rules the text follows: 2, Discord's markdown, or with no
`fmt`, Flaq's first rules (`*bold*`, `_italic_`, `~strike~`), which a
message keeps when edited. A thread's name, and a forum post's title, is sealed the same way with
`"kind": "thread"` and its text, by whoever names it; the app checks it
against that person's signature (the thread's `by`).

A file entry may also carry `"spoiler": true` and `"alt"`, its description;
`"duration"`, a sound's or video's length in seconds; and `"waveform"`, a
sound's loudness as 64 bytes in base64. A video's `thumb` is its first
picture. All are left out when unset.

`forward` marks a message forwarded from another conversation: the
forwarder's app seals the original's text, files and previews again under
the new conversation's keys, uploading each file again under a new key, and
declares no mentions, so no one is called on twice.

`embeds` are link previews, made by the sender's app as Discord's server
makes them: it fetches each link's page (up to five, none inside `<...>`,
code or a spoiler, none at a private address), takes its title,
description, site name, color and picture, and uploads the picture sealed
like a file. Readers' apps draw the preview from the message alone and
never reach the site. The server sees the pictures' sizes, as for files.
The app sends the message at once and seals its previews apart when they
are made, in the message's `embed_cipher`: the payload
`{"for": message id, "embeds": [...]}`, signed by the message's author, its
`for` checked against the message so previews can't be moved to another.
They stand over any `embeds` in the message itself, an empty list included;
removing a preview seals the rest again, and neither marks the message
edited. An edit seals its previews inside the message and clears
`embed_cipher`.

A webhook's message: see [Webhooks](#webhooks).

Text uses the tokens in [API.md](API.md#message-text) for mentions. The app
also sends, beside the cipher, who the message mentions (`mentions`,
`mention_all`) and its search tokens, which are all the server sees. An edit
replaces the cipher, under the current epoch.

`interaction` is a slash command for a bot, or a press on its button, and
`components` a bot's buttons; a bot's `embeds` may also carry `fields` and a
`footer` (docs/BOTS.md). A message sent with `visible_to` is sealed like any
other; the server hands it only to that person and its author.

A message whose key the app doesn't have yet shows that it will unlock when a
member's app is online, and unlocks itself when the key arrives.

## Files

Each file gets a random 32-byte key and is sealed before upload in chunks of
65,536 bytes of plaintext:

```
prefix  = 8 random bytes
nonce_i = prefix ‖ uint32_be(i)
chunk_i = AES-256-GCM(filekey, nonce_i, plaintext_i, aad uint32_be(i) ‖ (0x01 if last else 0x00))
blob    = "FLAQE1" ‖ prefix ‖ chunk_0 ‖ chunk_1 ‖ ...
```

The message's payload carries each file's entry:
`{"id", "key", "name", "mime", "size", "width", "height", "thumb"}`, where
`key` is the file key in base64url and `thumb` is a small preview of a
picture as a `data:` URL (WebP or JPEG, longest side at most 400 pixels and
under about 40 KB), inside the encrypted payload. The server stores the blob, knows its size and kind, and nothing
else.

## Notes

A note someone keeps about another person is sealed by their app with a key
only their identity gives, and the server keeps the sealed note:

```
notekey = HKDF-SHA256(ecdh private scalar, 32 bytes big-endian, info "flaq/notes")
note    = base64url(nonce ‖ AES-256-GCM(notekey, nonce, text, aad "flaq/note|" ‖ about_id))
```

`about_id` is the person's id on that server, so a note can't be moved onto
someone else. A new identity, after a password reset, can't open the notes
made under the old one; they are lost with it.

## Webhooks

A service posting to a webhook sends its words in plain text, over TLS, so
the server reads them once, in memory, as they arrive. It seals them at
once and keeps nothing of them in plain, stored or sent on:

```
key       = 32 random bytes, kept nowhere
label     = "flaq/webhook|<conversation id>|<message id>"
sealed    = {"iv": nonce, "ct": AES-256-GCM(key, nonce, said as JSON, aad label)}
said      = {"webhook": {"id", "name"}, "content", "embeds"}
for each member with an identity:
  there   = label ‖ "|<member id>|<member keys_version>"
  kek     = HKDF(ECDH(eph.private, member.ecdh_public) ‖ kss, info there, 32 bytes)
  wrapped = {"eph": SPKI, "iv": nonce, "ct": AES-256-GCM(kek, nonce, key, aad there), "rv": keys_version,
             "kem": kct}
```

`kct` and `kss` come from the member's ML-KEM key as in an envelope, and
are empty, with no `"kem"`, for a member without one.

`eph` is a fresh key pair for each member. The wrapped key is unsigned: the
server is the only one vouching for a webhook's words, as it is the only one
that received them. The server gives each reader their own wrapped key with
the message (`webhook_key`, with `for`, their id); a socket event carries
none, so the app fetches the message again.

The first member's app to open it seals it again as a message of its own
(text and `embeds`), signed by that member; the server then drops what it
sealed and every wrapped key, keeps only the webhook's name, and records who
sealed it (`sealed_by`). Readers check the signature against that member's
key, and the app says who sealed it. Someone who joins before any member's
app has done so has no key and sees the message once one has. Deleting the
message drops what the server sealed and the wrapped keys, keeping only the
webhook's name. Messages kept in plain by 1.0.0-beta.5 and earlier are
sealed this way by the server when it upgrades (deleted ones keep only the
name), then by a member's app as any other.

`server/flaq/webhook_crypto.py` and flaq-core's `webhook.rs` are the two
copies, held together by the test vectors. A service that must be end-to-end
from its own side posts through a bot instead (docs/BOTS.md), which seals
before sending.

## Calls

A call's voice, video and screen sharing pass through LiveKit, inside the
server's image, which forwards them without being able to open them. Each
frame is sealed by the sender's app with LiveKit's frame encryption
(AES-GCM through WebRTC's FrameCryptor, with LiveKit's own key derivation
from the key it is given).

Every call has numbered **generations**, each with a random 32-byte
`callkey`, made by an app in the call and wrapped for each person in it
with an envelope as above, under its own label:

```
label     = "flaq/call|<conversation id>|<call id>|<generation>|<recipient id>|<recipient keys_version>"
mediakey  = HKDF(callkey, info "flaq/media|<conversation id>|<call id>|<generation>", 32 bytes)
```

The envelope is hybrid where the recipient has an ML-KEM key, as an
epoch's is. `mediakey` is what LiveKit is given, as the shared key at index `generation
mod 16`. The app that has been in the call longest makes the next generation
whenever someone joins or leaves, as Discord's DAVE changes its key, so
someone who left can't follow what comes after and a newcomer can't hear
what came before. The server accepts `generation = current + 1` only, with
envelopes for exactly the people in the call (409 otherwise, and the app
tries again), and passes each on (`call.key`). An app starts sending under a
new generation a second after it arrives, so everyone has it by then; it
checks the wrapper's signature and that the wrapper is in the call before
using a key.

## Search

The app hashes every word, and every word prefix of three letters or more,
lower-cased and without accents, with the epoch's `searchkey`, keeping the
first 8 bytes as 16 hex digits. A search sends, for each word typed, its hash
under every epoch the person holds; the server finds messages that have one
hash for every word. It never learns the words, only which messages share
them.

## Trusting keys

The server hands out everyone's public keys, so a dishonest server could try
to substitute its own. Two things stop that from going unnoticed.

**Pinning.** An app remembers every identity version of each person the
first time it sees them (`GET /api/v1/users/<id>/keys`), and compares every
later answer with what it remembered:

- a version it has not seen, higher than the ones it has, is a new identity
  after a password reset: expected, and shown as a quiet notice in the
  direct message with that person ("Grace's security code changed, usually
  because their password was reset");
- a version it has seen, now with different keys, is not expected: the app
  shows a warning there and in the security code until the two people
  compare codes.

An ML-KEM key is pinned the first time it is seen with a good signature.
A pinned one stands in for one the server stops listing, and another key
for the same identity version is the unexpected change above.

An app keeps what it pinned beside the keys, and forgets it at sign-out
like the rest. It also checks that the keys the server lists for the person
themselves are the ones it holds: a signature made with the private signing
key must verify, and an ECDH exchange with a fresh key pair must agree from
both sides.

**The security code.** Two people compare a code made from both their
current identities, in person or on a call; a substituted key changes it.
For each of the two, in ascending order of account id, the id an account
keeps on every server ([IDENTITY.md](IDENTITY.md)), so two people have one
code wherever they meet:

```
digest = SHA-256("flaq/safety|<account id>|" ‖ ecdh SPKI ‖ signing SPKI)
groups = for i in 0..5: uint40_be(digest[5i .. 5i+5]) mod 100000, as 5 decimal digits
```

The code is the lower account id's six groups followed by the higher one's six:
twelve groups of five digits, the same on both sides. Each person's half is
the same in every code they are part of. When they match, an app may record
the pair as verified; the record holds the code, so it lapses by itself
when either person's identity changes. Verifying after a warning accepts the
identities the server lists now. A server too old to send account ids gets the user id in their place, in
decimal: the code its apps always made.

## What this does not protect against

- **A device someone else controls.** The keys are in the app; malware on
  the device can read what the person can.
- **A weak password.** Whoever has the database can try to guess passwords
  against the backup; PBKDF2's cost slows that, a strong password stops it.
- **Metadata**, listed in the table above.
- **A quantum computer, for what was sealed before ML-KEM.** An epoch whose
  secret only ever went out in envelopes without ML-KEM can be opened by
  whoever kept a copy of the server's data and later has a quantum
  computer. Conversations move to hybrid epochs once every member has an
  ML-KEM key; the epochs before stay as they were.
- **Forged signatures, at the time someone has a quantum computer.**
  Signatures are still ECDSA on P-256. They prove who sent what today; a
  quantum computer could later forge new ones, but can't use them to open
  anything recorded ([POST-QUANTUM.md](POST-QUANTUM.md)).
- **A server that changes the admin console.** The console's page is code
  the server sends, so a compromised server could capture an admin's password
  as it is typed there. It never holds anyone's keys or messages: those are
  only in the apps, whose code doesn't come from the server. An admin who
  worries about this sets passwords from an app instead.
