# Accounts across servers

**Built**: every server is a home and takes accounts from others, a Connect
can be a home with its own email, the desktop app signs in once and joins
the account's servers, and an account can move to another home. This page
is the specification, as [CONNECT.md](CONNECT.md) is for Connect; the
formats are in `crates/flaq-proto/src/account.rs` and `server/flaq/passports.py`, checked
against each other both ways (`tools/proto-vectors.py`).

Today an account belongs to one server: a person on three servers has three
accounts, three passwords and three security codes. This design gives every
account a **home** and a **handle**, so a person signs in once, at their
home, and their app signs in to each server they belong to by itself.

- **Every Flaq server is a home** for its own accounts. Someone on
  flaq.hyprlab.co is `@jason@flaq.hyprlab.co`. A server that never uses any of
  this keeps working exactly as it does now, with no Connect involved.
- **A Flaq Connect can be a home too**, for people who don't belong to any one
  server: `@jason@connect.flaq.dev`. This is optional and off by default; each
  Connect's operator decides.
- **A server accepts accounts from other homes only if its admin allows it.**

This is shared identity, not shared messaging. A conversation still lives on
one server, and its messages never leave it. People on different servers
meet only on a server they both belong to.

## Terms

| Term | Meaning |
| --- | --- |
| Home | Where an account lives: its password check, its key backup, the list of its servers |
| Member server | Any server the account belongs to; its home may be one of them |
| Handle | `@name@home`, the account's readable name |
| Account id | The account's permanent id, made from its first signing key; the handle can change, the id can't |
| Passport | A statement signed by the home: this handle has this account id and these keys, until a time a day away |

## Handles

`@name@home`. The name follows today's username rules: lower-case letters,
numbers, dots, dashes and underscores, up to 40 characters. The home is a
domain:

| Account on | Handle |
| --- | --- |
| A server with its own domain | `@jason@flaq.hyprlab.co`, the host of its `PUBLIC_URL` |
| A server with no domain, listed on a Connect as `anas-place` | `@jason@anas-place.connect.flaq.dev` |
| A Connect with home accounts on | `@jason@connect.flaq.dev`, or `@jason@flaq.dev` with `CONNECT_HANDLE_DOMAIN` |

- A handle is unique within its home. Homes don't coordinate, and don't need
  to, since the home's domain is part of the handle.
- A server shows its own accounts as `@jason` and accounts from elsewhere in
  full, so the difference is always visible.
- **A server with no domain** gets its handles from its name on its Connect,
  so it needs a name there before its accounts can be used elsewhere. The
  Connect serves every name as a subdomain, which needs a wildcard DNS record
  and a wildcard certificate (`*.connect.flaq.dev`). A wildcard certificate
  from Let's Encrypt needs a DNS challenge, so the operator needs API access to
  their DNS, or renews it by hand. A server listed on several Connects picks
  one as its home in the admin console.
- **A Connect's handles can name another domain** than its own host, as
  Flaq's does: `CONNECT_HANDLE_DOMAIN=flaq.dev` on `connect.flaq.dev` gives
  `@jason@flaq.dev`. That domain's `/.well-known/flaq` must be the
  Connect's, passed on by its web server, since member servers fetch the
  home key there. Its `home` part says where the apps sign in (`server`), so
  an app given `@jason@flaq.dev` signs in at `connect.flaq.dev`. Choose it
  before the first account: changing it changes every handle.
- **Renaming** a server's Connect name, or a server moving to its own domain,
  changes its accounts' handles. The account ids stay, and member servers
  follow the new handle once the home's passport says it (see Moving).

## Keys

Each account keeps the identity [ENCRYPTION.md](ENCRYPTION.md) describes, an
ECDH key, an ML-KEM key and a signing key, with **the same keys on every
server.** The
security code is then the same everywhere: verify Ana once, and she is
verified on every server you share.

- **The account id** is `base32(SHA-256(first signing SPKI)[0..16])`, lower
  case, like a server id, made when the account is. It stays when the keys
  change.
- **The backup** is sealed exactly as now, with the account's user id at its
  home, so every backup made before this still opens. Only the home stores
  it.
- **The ML-KEM key** isn't in the passport. The account's app gives it to
  each member server itself, signed by the identity (`PUT
  /api/v1/keys/kem`), so a member server checks it against the signing key
  it already holds.
- **The security code** uses the account id in place of the per-server user
  id: `SHA-256("flaq/safety|<account id>|" ‖ ecdh SPKI ‖ signing SPKI)`, with the
  two halves in ascending order of account id. Codes verified before the
  change lapse once.
- **A password reset** works as today, but only the home can do it. The new
  identity's passport says a higher `keys_version`, which apps show as the
  expected change, not the warning.

The cost of one key on every server: servers can tell they share a person.
The handle shows that anyway. Someone who wants to be unconnected on two
servers keeps a separate account on each, with nothing changed.

## Signing in once

1. **At the home**, the app signs in exactly as today, with the handle or
   the email address, whichever the person types: `prelogin` for the salt,
   then the derived `auth`. The password never leaves the device.
2. **The home returns** the sealed backup, a passport, and the sealed list of
   the account's servers:

   ```
   listk   = HKDF(master, info "flaq/servers", 32 bytes)
   servers = base64url(nonce ‖ AES-256-GCM(listk, nonce, JSON[{id, address, connect}], aad "flaq/servers|<account id>"))
   ```

   The home can't read the list, so it doesn't know where its accounts go.
   Changing the password seals both again.
3. **At each member server**, the app shows the passport and signs the
   server's challenge with the account's signing key:

   ```
   proof = ECDSA(sign key, "flaq/join|" ‖ server id ‖ nonce)
   ```

   The server answers with a token, as `POST /api/v1/auth/token` does now.
   No password, derived or not, reaches a member server.

**The passport** is signed by the home and holds nothing about where it will
be shown, so the home can't learn which servers an account uses:

```
{"body": "<base64url of the JSON bytes>", "sig": "<r ‖ s by the home key>"}
body = {"v": 1, "handle": "@jason@connect.flaq.dev", "account": "<account id>",
        "keys": {"ecdh": "<SPKI>", "sign": "<SPKI>"}, "keys_version": 2,
        "issued_at": "...", "expires_at": "<a day later>"}
```

**The home key** is a server's own key when the home is a server, and a new
key in a Connect's data directory when the home is a Connect. A member server
finds it at `https://<home>/.well-known/flaq`, or, for a server with no
domain, in the record its Connect serves at that address.

## Joining a server

A member server checks, in order:

1. the passport's signature by the home key, and that it hasn't expired;
2. that the handle's home is the home that signed it;
3. the proof, with the passport's signing key;
4. that its admin accepts accounts from that home, and its usual rules: an
   invite link, sign-up open or closed;
5. for an account it already has, the `keys_version` and keys, as apps check
   them in "Trusting keys": a lower version, or the same version with other
   keys, is refused.

It then keeps the account by its id, with the handle and keys, and makes a
local user for it. The admin console's People page shows where each person's
home is.

**The admin's choice**, a new setting on the Security page: **accounts from
this server only** (the default), **this server and these homes** (a list,
such as `connect.flaq.dev`), or **any Flaq home**. Since anyone can name a
home in a passport, a home's key is fetched only from a public address, and
a redirect is not followed. A home the admin named in the list may be on
their own network, at a private address.

An admin can deactivate a person from elsewhere, which removes them from this
server only. Only their home can reset their password.

**Leaving is on by default.** A server's own accounts can join other servers
that accept them, without asking. Its admin can turn that off on the same
page ("Let this server's accounts join other servers"); the server then stops
issuing passports, and its accounts stay its own.

## Staying signed in, and signing out

- A member server's token lasts only as long as the passport it was issued
  against. The app fetches a fresh passport from the home each day and shows
  it to each server to renew its token. The home learns that the device is in
  use, not where.
- **Signing a device out at the home** stops its passports. Within a day, its
  tokens on every member server lapse, without the home contacting any
  server.
- **Deleting the account** at its home works the same way: no more passports,
  and member servers keep the person's past messages as they would for anyone
  deactivated.

## Moving homes

An account can move, for example from a Connect to a server of its own
(App settings > Servers > Move to another home).

1. **A new account at the new home takes the identity**, instead of making
   one: `PUT /api/v1/keys/identity` carries the same public keys, the backup
   sealed under the new password, and `moving: {account, keys_version,
   proof}`, where `proof` is the identity's signature over
   `"flaq/move|" ‖ account id ‖ new handle`. The home keeps the account id
   and the version, so its passports name the same account with the same
   keys.
2. **The list of servers moves** to the new home, sealed under the new
   password's key.
3. **Each server on it is joined again** with a passport from the new home
   and `"move": proof` beside it. A server that knows the account under
   another handle follows it only when the proof checks out against the keys
   it already holds for the account, and the passport carries those keys at
   that version.

The person keeps their account on each server, their messages and their
verified status. Neither home can make or stop a move: the old one isn't
asked, and a new one can't claim an account without its key. Only a new
account at the new home takes an identity this way.

## A Connect as a home

Off by default. An admin turns it on with the Home accounts switch on the
console's Settings page, which takes effect at once. Then the Connect also
holds, for each account:

- the handle and email address;
- the salt and a slow hash of `auth`;
- the sealed backup and the sealed server list;
- the current keys and their version;
- its signed-in devices.

It never holds a password, a message, or which servers an account belongs
to. It does learn when each device fetches a passport, and from which
address. Whoever takes its database can try passwords against the backups,
as for any server's.

Turning this on also changes the [Names](CONNECT.md#names) section's "a
Connect keeps no accounts": a Connect with home accounts keeps them. The
console gets an Accounts page, and sign-ups are limited per address, as on
the Flaq Server.

A Connect that is a home answers the Flaq Server's account routes
([API.md](API.md#signing-in)): prelogin, register, token, the identity,
`/api/v1/me/passport`, `/api/v1/me/servers`, `/api/v1/me/password` and
`/api/v1/me/confirm` (the confirmation email again), so
the apps sign in there as they do at a server. `POST /api/v1/auth/forgot
{"email"}` emails the link that sets a new password, and answers the same
whether or not the address has an account. Its links open pages at
`/account/confirm/<token>`, `/account/sign-out/<token>` and
`/account/reset/<token>`; the last derives the new sign-in secret in the
browser, as the apps do. Its people are listed on the console's Accounts
page, where an admin can delete one.

### Email

A Connect with home accounts sends email through an SMTP server, set on the
console's Settings page, under Email:

| Field | Meaning |
| --- | --- |
| Mail server, Port | The SMTP server; the port defaults to 587 |
| Security | STARTTLS (the default), TLS for port 465, or none for a relay on the same machine |
| Username, Password | Its sign-in, if it asks for one |
| Sender | The From address, such as `Flaq Connect <no-reply@connect.flaq.dev>` |

They are stored in the Connect's database and change without a restart. The
password is never shown again: the field says it is set, and a new one
replaces it. Like everything else in the data directory, it is as safe as
the machine's disk.

Email is optional for Connect to start, with or without home accounts. While
none is set, a Connect with home accounts turned on takes no sign-ups and
sends no mail; people already signed up keep signing in and using their
passports. The console's Overview says so until a mail server is set.

**Turning it off** stops sign-ups, sign-ins and passports, so within a day
its accounts' sessions on member servers lapse. The accounts stay in the
database, and turning it on again brings them back as they were. The switch
says this before it turns off.

It sends three kinds of mail, each in the language of the person who asked
for it, with a link that works once and for an hour:

- **Confirming an address**, at sign-up and when it changes. An account can
  sign in before it confirms, but gets no passport, so it can't join a server
  until it does.
- **A forgotten password.** Nobody else can reset it, since a Connect has no
  admin who knows its people. The link sets a new password and, as any reset
  does, starts a new identity: the old backup only the old password opens.
  The page says so before it does it.
- **A new device signed in**, with a link to sign every device out.

The console's Settings page sends a test message, and says what the mail
server answered when one fails.

## What this doesn't protect against

- **A dishonest home** can issue a passport for a handle on a server the
  account never joined, and so pose as that person there. Once an account has
  joined, the server pins its keys, so a swap shows as the warning, not the
  quiet notice. This is the same trust anyone places in an identity provider.
- **A dishonest member server** learns the account's handle, id and public
  keys, which it needs. It never gets the password or the backup.
- **Linking.** Servers that share a person can tell, by handle and by keys.

## Building it

1. The account id, handles, passports and the sealed server list in
   `crates/flaq-proto`, with vectors checked both ways against the reference.
2. Every server as a home: account ids for existing accounts, the passport
   route, and the new security code.
3. Joining with a passport, with the admin's choice of homes.
4. The app signing in once and joining its servers by itself.
5. Home accounts on Connect, with its email, and handles for servers with no
   domain.
6. Moving homes.

Not yet handled: a server reached only through a Connect lets in an app with
an invite link or a route secret of its own (CONNECT.md, admission). A new
device joining it from the list has neither, so for now it needs the
server's invite link once. The gate taking a passport as proof is the way
to close this.
