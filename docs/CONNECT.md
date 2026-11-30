# Flaq Connect

Flaq has three parts: **Messaging Servers**, which hold a group's encrypted
messages; **clients**, the apps people use; and **Flaq Connect**, an optional
directory that helps a client find a server that has no domain of its own,
such as one running on a computer at home. A fourth piece, the **relay**, is
optional too and only for servers that want to hide their address.

A server with its own domain and reverse proxy needs none of this: people type
its address, as they always have. Connect is for everyone else.

This page is the specification. The server's gate (`gate/`), Connect
(`connect/`), the relay (`relay/`) and the apps' core (`crates/flaq-core`)
follow it, sharing `crates/flaq-proto`; a change to a format changes them
together, with the vectors in `crates/flaq-proto/tests/vectors.json` checked
against the reference, `tools/flaqproto.py`, both ways
(`tools/proto-vectors.py`), as for [ENCRYPTION.md](ENCRYPTION.md).

> **Paused.** Flaq Connect and Flaq Relay are not part of the current
> release. Their code stays in `connect/`, `gate/` and `relay/`, built and
> tested with every change, and the formats below stay as they are, so they
> can return as a new feature with nothing to migrate. While paused, the
> app's core has `CONNECT = false` (`crates/flaq-core/src/reach.rs`): no Flaq
> accounts, no finding a server by name, no Connect invite links. The
> server's Flaq Connect page shows only with `FLAQ_CONNECT=1`, and
> `tools/publish-image.sh` publishes their images only with `WITH_CONNECT=1`.
> A server at its own domain makes its own invite links instead.

## What Connect never sees

No message, file, password, sign-in or token passes through Connect, and it
stores no address of any server. It does see metadata:

| Who | Learns a home server's IP address? |
| --- | --- |
| Someone with only the server's name or id | No, unless the server is public |
| Someone with a current invite link, and the server's members | Yes, unless the server uses a relay |
| A removed member, or someone with a reset invite link | Only what they learned before; not a new address |
| Connect | Yes, while the server is connected to it, in memory only; the relay's address instead when the server uses one |
| A relay's operator | Yes, for the servers using that relay |

Connect also learns which ids exist, when each server is online, and which
client addresses ask for which server and when.

## Identity

A server is its key, not its name or its address.

- **The server key** is a P-256 key pair the server makes on its first start
  and keeps in its data directory (`server-key.pem`, readable only by the
  server). The same building blocks as [ENCRYPTION.md](ENCRYPTION.md): ECDSA
  P-256 with SHA-256, signatures as `r ‖ s`, keys as SPKI DER, binary values
  as unpadded base64url.
- **The server id** is `base32(SHA-256(SPKI)[0..16])`, lower case, RFC 4648
  alphabet, no padding: 26 characters, such as `q3k7m2…`. It never changes
  while the key doesn't. `GET /api/v1/server` and `GET /.well-known/flaq`
  include it.
- **Pinning.** An app remembers the id of every server it adds, and refuses a
  server that later answers with another, whatever the address or the route.

## The addresses people type

The app's address box takes one URL:

| Typed | What it is |
| --- | --- |
| `chat.example.com`, `https://chat.example.com` | A server with its own domain; `https://` is added when no scheme is given |
| `https://connect.example/ana#k=<secret>` | A server listed on a Connect under a name, with an invite secret; without one, only a public server lets the app in |
| `https://connect.example/s/<id>#k=<secret>` | A server listed on a Connect, with an invite secret: an invite link |

The app asks the address's origin `GET /.well-known/flaq`. A Messaging Server
answers:

```
{"kind": "server", "id": "<id>", "name": "...", "icon_url": "/api/v1/server/icon?v=3" | null,
 "registration": "open" | "closed"}
```

and a Connect answers:

```
{"kind": "connect", "version": 1, "quic_port": 443, "operator": "...", "policy_url": "..."}
```

Anything else is "That is not a Flaq server or a Flaq Connect address." A
Connect URL's path is then resolved to a record (below). In a browser, the
same Connect URL is an invite page that opens the app (`flaq://join/<id>?via=
<connect host>#k=<secret>`, the fragment copied by the page's script on the
device, so it never reaches Connect) or offers the download.

## The record

A server publishes a record, signed with its key, on every Connect it uses.
Connect stores it and hands it out unchanged; an app checks it, so no Connect
can forge or redirect one.

```
record = {"body": base64url(B), "sig": base64url(ECDSA(server key, "flaq/record|" ‖ B))}
B      = UTF-8 JSON:
{
  "v": 1,
  "id": "<id>",
  "key": "<server SPKI>",
  "seq": 42,                        // grows with every record the server makes
  "issued_at": "2026-12-01T10:00:00Z",
  "expires_at": "2026-12-02T10:00:00Z",
  "name": "Ana's server",
  "access": "invite" | "public",
  "https": "https://chat.example.com" | null,
  "connect": ["connect.example", "connect.other.org"]
}
```

The signature covers the exact bytes `B`, so nobody has to agree on a
canonical form of the JSON. An app accepts a record only if the signature
verifies with `key`, `key` hashes to `id`, `id` is the one it pinned (if any),
`seq` is at least the last one it saw, it hasn't expired, and `expires_at` is
at most 24 hours after `issued_at`. A record is at most 4 KiB. **It holds no
IP address.**

## Reaching a server: admission

An app gets a server's addresses by asking the server itself, through
Connect, and proving it may. Both halves are sealed between the app and the
server, so Connect can't read them.

```
request (app → Connect → server):
  {"id": "<id>", "eph": "<fresh P-256 SPKI>", "nonce": "<16 bytes>", "by": "invite" | "device" | "public",
   "device": <token id, for "device">, "proof": "<32 bytes>"}

proof  = HMAC-SHA256(S, "flaq/admit|" ‖ id ‖ eph SPKI ‖ nonce)
         S: the invite secret ("invite"), the device's route secret ("device"); absent for "public"

answer (server → Connect → app):
  {"iv": "<12 bytes>", "ct": "<...>"}
  k      = HKDF(ECDH(server key, eph), info "flaq/admit|<id>|<nonce as base64url>", 32 bytes)
  ct     = AES-256-GCM(k, iv, JSON{"routes": [...], "invite_epoch": 7, "ticket": "<16 bytes>"}, aad "flaq/admit")
```

- **The invite secret** is 32 random bytes the server keeps, carried in the
  invite link's fragment. Resetting it (the admin console's Reset invite
  link, and by itself whenever someone is deactivated) makes every old link
  useless at once.
- **A device's route secret** is 32 random bytes the server gives each
  signed-in app with its token (`route_secret` in `POST /api/v1/auth/token`
  and `POST /api/v1/auth/register`), so members keep reaching the server
  after the invite link changes. Signing the app out, or deactivating the
  person, ends it.
- **Only the real server can answer**: the answer is sealed with a key only
  the holder of the server key derives. A server answers a wrong proof and an
  unknown device alike, after the same delay, and limits attempts per Connect
  and per id.
- **A public server** (`access: "public"`) admits anyone who asks, so anyone
  who knows its name learns its address; the admin console says so where the
  setting is.

**Routes** in an answer, in the order the app should try them:

```
{"kind": "quic",  "addr": "[2001:db8::5]:4433"}     // a public address, checked by Connect
{"kind": "quic",  "addr": "203.0.113.5:4433"}
{"kind": "punch", "via": "connect.example"}          // both behind routers: punch through, below
{"kind": "relay", "addr": "198.51.100.7:40213"}      // the server uses a relay; then it is the only route
```

Addresses on the server's own network are never in a record or an answer.
An app on the same network finds the server by mDNS (`_flaq._udp.local`, the
TXT record carrying the id), which works without Connect or the internet.

## The connection

Every route other than `https` is QUIC (RFC 9000) with TLS 1.3 and ALPN
`flaq/1`. The server's certificate is self-signed with the server key; the
app accepts it only if its public key is the pinned one, with no certificate
authority involved. Over the connection, each HTTP/1.1 request to the
[API](API.md) is one bidirectional stream, and the WebSocket is one
long-lived stream, so the API is the same on every route. The gate forwards
each stream to the server on loopback, adding the app's real address
(`X-Forwarded-For`) so sign-in throttling works.

An `https` route is ordinary HTTPS with a certificate authority's
certificate, as for a server added by its domain; the app also checks the id
that `/.well-known/flaq` answers.

## The app's order

1. At once: look for the server on this network by mDNS, for up to five
   seconds, and ask for admission. Whatever either finds is dialed the
   moment it is found, a quarter of a second apart; the first handshake to
   complete with the pinned key wins.
2. A second later, or at once if admission named no other route, punch
   through each Connect in the answer's `punch` routes in turn.
3. Otherwise say why: "Ana's server is offline" when Connect says so, or
   "Can't reach Ana's server from this network" when it is online.

`FLAQ_DEBUG` set in an app's environment has flaq-core say each step on
standard error.

## The gate and Connect

The gate is the server's side: a small program beside the server, off unless
the admin turns it on. It keeps one QUIC connection (ALPN
`flaq-connect/1`, Connect's own certificate-authority certificate) to each
Connect in its record, from the same UDP socket it serves apps on. On one
stream the gate opens, each message is JSON with a `type` (`hello`,
`challenge`, …, and `error` for either side) preceded by its length as a
4-byte big-endian number, at most 64 KiB:

| Message | |
| --- | --- |
| `hello {id, key}` → `challenge {nonce}` → `proof {sig}` | The gate proves it holds the key: `sig = ECDSA(server key, "flaq/control|" ‖ connect host ‖ nonce)` |
| `observed {addr}` | Connect tells the gate the address and port it sees it from |
| `probe {addr}` → `probe_result {ok}` | Connect tries a QUIC handshake to an address the gate thinks is public (from UPnP, NAT-PMP or IPv6); the gate offers a `quic` route only once one passed |
| `record {record}` | A new record to store |
| `admit {ref, request}` → `admitted {ref, answer}` | An app's admission request, and the sealed answer, or `null` when the app may not reach the server |
| `punch {ref, addr, ticket}` → `punched {ref, ok}` | An app at `addr` shows `ticket` to punch through; the gate says whether the ticket is one it gave out, and if so starts sending to `addr` |
| `claim {name, contact}` → `claimed {name, ok, error}` | The server's name on this Connect, below; an empty name releases it |

While the connection is open the server is online. Connect keeps the gate's
address in memory for the connection's life and never writes it to its
database or its logs.

**Connect's HTTP API**, under `https://<connect host>/v1`:

| Route | |
| --- | --- |
| `GET /.well-known/flaq` | The `connect` answer above |
| `GET /v1/servers/<id>` | The record, or 404 |
| `GET /v1/names/<name>` | `{"id"}`, or 404 |
| `GET /s/<id>`, `GET /<name>` | The invite page an invite link opens in a browser |
| `POST /v1/servers/<id>/admit` | Forwards a request; answers the sealed answer, 403 when the server refused it, `{"offline": true}` (503), or 404 |

## Names

A server can be listed under a name on each Connect, so its invite link is
short enough to say aloud: `https://connect.example/anas-place#k=…`. The
admin picks it on the admin console's Flaq Connect page, and the gate
claims it with `claim {name, contact}` over its control connection, which
has already proved it holds the server's key; so a name belongs to a key,
not to an account, and nobody else can claim it from under the server.
Connect answers `claimed {name, ok, error}`; the gate claims again whenever
the listing changes, and an empty name releases it.

- A name is 3 to 32 lower-case letters, digits and single hyphens, not
  starting or ending with one, and not one of the words a Connect keeps for
  its own paths (`crates/flaq-proto/src/names.rs`).
- First come, first served on each Connect, one name per server there;
  claiming another releases the first. Each Connect is its own namespace.
- The contact is optional and only for the Connect's operator.
- An operator lists, suspends and releases names with
  `flaq-connect names [suspend|unsuspend|release NAME]`. A suspended name
  stops resolving and can't be claimed by anyone else.
- A name only leads to an id: the app checks the record against it as for
  any other, and keeps the id, so a name later pointing elsewhere never
  moves an account that already joined.

This takes the place of Connect accounts signed in by emailed link: the
server's key proves who owns a name better than an email address does, and
a Connect needs no mail server and keeps no accounts. Accounts for people, with a
Connect as their home, are a separate and optional plan:
[IDENTITY.md](IDENTITY.md); a Connect that turns them on keeps accounts and
sends email.

## Punching through

When neither side is reachable, both are behind routers that allow a
connection out but not in. Every admission answer carries a `ticket`, 16
random bytes the gate remembers for two minutes, and a `punch` route for
each Connect the gate is listed on now. The app opens a short QUIC
connection to that Connect (ALPN `flaq-punch/1`, with the Connect's
certificate-authority certificate) from the UDP socket it reaches servers
from, so Connect sees its outside address, and sends `punch_ask {id,
ticket}` in the same framing as the gate's messages. Connect asks the gate
`punch {ref, addr, ticket}`; only if the gate answers `punched {ok: true}`
does Connect answer the app `punch_go {addr}` with the gate's outside
address (otherwise `error`). The gate meanwhile starts a handshake toward
the app's address that it never means to finish: its packets open the
gate's router to the app, and the app's handshake to the gate opens the
app's router, so it goes through. Without a ticket from a real admission
nobody learns the gate's address this way. Routers that give every
destination a different outside port (symmetric NAT) on both sides can't
be punched through; the app then says it can't reach the server.

`tools/nat-lab.sh` checks all of this on one Linux machine, with routers
in network namespaces: an app on the server's own network, a forwarded
port, both sides behind routers (punched), both behind symmetric routers
(refused plainly), the relay, and that Connect writes down no server's
address.

## The relay

A server that turns on Hide my home address sends everything through a relay
it chooses. The gate keeps one connection out to the relay, which gives it a
public UDP port and forwards packets between that port and the gate. The
QUIC connection inside still runs from the app to the server with the pinned
key, so the relay forwards packets it can't read. In this mode the gate opens
no router port, offers no IPv6 or `punch` route, answers admission with the
relay's address only, and reaches Connect through the relay too, so only the
relay's operator sees the home's address. A relay's operator gives out access
keys and sets a traffic quota for each.

**The tunnel** is QUIC (ALPN `flaq-relay/1`, the relay's certificate-authority
certificate) from a UDP port of the gate's own, apart from the one it serves
on. On its first stream the gate sends `relay_hello {key}` and the relay
answers `relay_ready {addr, used, quota}` (again each minute, with the bytes
used) or `error`. Every packet then crosses as one QUIC datagram: 16 bytes of
the far end's IPv6 address (IPv4 as `::ffff:a.b.c.d`), 2 of its port, big
endian, then the packet. The relay sends what the gate gives it from the
gate's public port, to the address in front, and gives the gate what arrives
there, with the sender's address in front, so the gate still knows each
app's real address. The gate moves its own endpoint onto the tunnel and
keeps every packet within QUIC's least size, 1200 bytes, so each fits a
datagram.

**While the relay is down** the gate lists the server nowhere and gives out
no route, rather than fall back to the home's address.

## Running the gate

The gate (`gate/`) ships in the server's Docker image and starts with it
(`FLAQ_GATE=0` leaves it out). It does nothing until the admin turns on Flaq
Connect in the admin console, and follows that page's settings every few
seconds. Apps reach it on UDP 4433, which the compose file publishes once its
line is uncommented. A router that opens ports when asked (UPnP) can only
be asked from the host's own network: in Docker's default network the
gate can't reach it, so forward UDP 4433 on the router, or run the container
with `network_mode: host`. The admin console's Flaq Connect page shows which
ways in a Connect could check.

| Variable | |
| --- | --- |
| `DATA_DIR` | The server's data directory, with its key and the gate token (`/data`) |
| `FLAQ_UPSTREAM` | Where the server listens, on loopback (`127.0.0.1:8000`) |
| `FLAQ_GATE_PORT` | The UDP port (`4433`) |
| `FLAQ_GATE_UPNP`, `FLAQ_GATE_MDNS` | `0` turns off asking the router, or announcing on the local network |

## Running a relay

A relay is one program (`relay/`, the `hyprlab/flaq-relay` image) on a
machine with a public address, a domain and a certificate-authority
certificate for it:

| Variable | |
| --- | --- |
| `RELAY_BIND` | Where gates' tunnels arrive (UDP), `0.0.0.0:7443` by default |
| `RELAY_PUBLIC` | The machine's public IP address, which the gates' ports are on (by default `RELAY_BIND`'s, if it names one) |
| `RELAY_PORTS` | The UDP ports given to gates, `40000-40999` by default |
| `RELAY_CERT`, `RELAY_KEY` | PEM files: the certificate for the relay's host with its chain, and its key |
| `RELAY_KEYS` or `RELAY_KEYS_FILE` | The access keys, each with the bytes it may carry a month: `key 50000000000, key 1000000000` |
| `RELAY_USAGE` | Where each key's bytes this month are kept, `/data/relay-usage.json` by default |

The admin of a server enters the relay's `host:port` and their access key on
the admin console's Flaq Connect page, under Hide my home address.

## Running a Connect

A Connect is one program (`connect/`, the `hyprlab/flaq-connect` image) with
a domain and a certificate-authority certificate for it, TCP 443 for its API
and UDP on `quic_port`. It keeps its records and names in SQLite. Connects never talk to each other: a server
registers with several for resilience, and apps ask several. Anyone can run
one, and an app can use any number (App settings > Flaq Connect). Flaq's own is
`connect.flaq.dev`: every app knows it, and a server's new listing starts
with it.

It is set up by its environment:

| Variable | |
| --- | --- |
| `CONNECT_HOST` | Its host name, as gates' proofs and invite links name it (required) |
| `CONNECT_HANDLE_DOMAIN` | The domain in its home accounts' handles, the host by default ([IDENTITY.md](IDENTITY.md#handles)) |
| `CONNECT_CERT`, `CONNECT_KEY` | PEM files: the certificate for the host with its chain, and its key (required) |
| `CONNECT_HTTPS` | Where the API listens, `0.0.0.0:443` by default |
| `CONNECT_QUIC` | Where gates' control connections arrive (UDP), `0.0.0.0:443` by default |
| `CONNECT_QUIC_PORT` | The UDP port the world reaches that on, when a port forward changes it |
| `CONNECT_DB` | The SQLite file, `/data/connect.db` by default |
| `CONNECT_OPERATOR`, `CONNECT_POLICY_URL` | Who runs it and its policy, in its `/.well-known/flaq` |
| `CONNECT_DOWNLOAD_URL` | Where the invite page sends people without the app |
| `CONNECT_PROBE_PRIVATE` | `1` checks addresses in private networks too: for a test on one machine or in a lab only |
| `CONNECT_TRUST_PROXY` | `1` behind a reverse proxy: who is asking comes from the last `X-Forwarded-For` address, for the limits on admissions and sign-ins |

### The console

`/admin` is the operator's console: an overview with counts of what
Connect did by the hour (apps let in or refused, punches), the servers
listed, online or not, the names, and the settings (`CONNECT_OPERATOR`,
`CONNECT_POLICY_URL` and `CONNECT_DOWNLOAD_URL` until changed there) and
admins. It never shows, and Connect never keeps, where a server or an app
connects from. An admin can remove a listing, which the server's gate sends
again within minutes, or block a server: its record and names go and its
gate is turned away. Admins sign in with an email and a password (PBKDF2,
600,000 rounds); a one-time link makes each admin account, the first one
written to the log at a start with no admin, the rest from the console or
`flaq-connect admin link`.

The console's Settings page also turns on home accounts
([IDENTITY.md](IDENTITY.md#a-connect-as-a-home)) and sets the mail server
they need, with a test message; its Accounts page lists the people whose
home it is. For the handles of servers listed by name to work,
`@ana@anas-place.connect.example`, the Connect needs a wildcard DNS record
and a certificate that also covers `*.<host>`: it answers
`/.well-known/flaq` at `<name>.<host>` with the listed server's key.

The gate and the apps trust the system's certificate authorities. For a
development Connect with a certificate of its own, `FLAQ_CONNECT_ROOTS`
names a PEM file of roots to trust besides them, for both.

## Running Connect and the relay

How to install them, kept from the install guide while they are paused.

### A server at home

Nothing in front of the server, and no HTTPS to set up: the apps reach it
over the gate, which runs inside the same container. Two edits to
`docker-compose.yml`:

1. Keep the admin pages off the network, since they are served over plain
   HTTP here: change `"8105:8000"` to `"127.0.0.1:8105:8000"`.
2. Let the apps in: uncomment the line `- "4433:4433/udp"`.

Then start it:

```sh
docker compose up -d
```

Browsers only let the setup page work on HTTPS or `localhost`, so open it as
`localhost`: on the server itself at `http://localhost:8105`, or from your own
computer through an SSH tunnel:

```sh
ssh -L 8105:localhost:8105 you@home-server     # then open http://localhost:8105
```

**On the router**, forward UDP port 4433 to the server: the most reliable way
in. Without it the apps punch through the router instead, which works with
most home routers, but not when both sides are behind the strictest kind
(phone networks often are). With a relay, nothing needs forwarding.

### Flaq Relay

A relay hides a home server's address from everyone except the relay's
operator: the server keeps one tunnel open to the relay, and the apps reach
the server at the relay's address. The relay passes on packets it can't read.
Skip this part if you will use a relay someone else runs: they give you its
address and an access key, and you go to
[Turning it on](#turning-the-relay-on).

#### What it needs

- A VPS whose public IPv4 address is on its own network interface:
  `ip -4 addr` shows it. That is the case at Hetzner, DigitalOcean, Vultr or
  Linode; on AWS, Google Cloud or Azure the public address is translated and
  the relay can't hand out ports on it.
- A host name with an A record for that address, such as `relay.example.com`.
- Open in the firewall: UDP 7443 (the servers' tunnels), UDP 40000-40999 (one
  port for each server using the relay), and TCP 80 while the certificate is
  issued and renewed.
- Bandwidth: everything a server's people send and receive passes through,
  roughly 20 MB a person a day, most of it files.

#### Set it up

```sh
mkdir flaq-relay && cd flaq-relay
curl -O https://raw.githubusercontent.com/hyprlab/flaq/main/relay/docker-compose.yml
curl -o .env https://raw.githubusercontent.com/hyprlab/flaq/main/relay/.env.example
mkdir certs
```

Get the certificate as in [Certificates](#certificates), into `certs/`. Then
fill in `.env`:

| Variable | |
| --- | --- |
| `RELAY_PUBLIC` | The public IPv4 address, as `ip -4 addr` shows it |
| `RELAY_PORT` | The UDP port the tunnels arrive on, `7443` |
| `RELAY_PORTS` | The UDP ports handed to servers, `40000-40999`: as many as servers you will carry |
| `RELAY_KEYS` | The access keys, each with the bytes it may carry a month: `key bytes, key bytes` |

Make one access key for each server you carry, so each has its own allowance
and can be cut off alone:

```sh
openssl rand -hex 16
```

`RELAY_KEYS=3f9c…e1 30000000000, 8b20…7a 5000000000` gives the first 30 GB a
month and the second 5 GB. Start it:

```sh
docker compose up -d
docker compose logs relay       # flaq-relay: gates on UDP 0.0.0.0:7443
```

The relay uses the host's network, as its compose file says, since it opens
ports on the machine's own address. To take a key back, remove it from
`RELAY_KEYS` and run `docker compose up -d`. Each key's traffic this month is
kept in the `relay-data` volume.

#### Turning the relay on

On the Messaging Server's admin console, Flaq Connect, under **Hide my home
address**: enter the relay's address with its port (`relay.example.com:7443`)
and the access key, then tick **Send everything through a relay**. Status
then reads "Through the relay, at" the relay's address, with the traffic used
this month. From then on the server opens no router port, offers no other way
in, and while the relay is down it is listed nowhere rather than give its
address away.

### Flaq Connect

Most servers never need their own: `connect.flaq.dev` is built in, keeps no
server's address, and carries no messages. Run a Connect to depend on nobody
else's, or for a community whose servers list on it. A server can list on
several Connects at once, and apps ask each one.

#### What it needs

- A VPS and a host name with an **A record only**, such as
  `connect.example.com`. Connect relies on seeing each app's and server's real
  address, which Docker hides for IPv6 traffic unless its IPv6 support is
  set up, so leave out the AAAA record.
- Open in the firewall: TCP 443 and UDP 443, and TCP 80 for the certificate.
- Little else: a small VPS carries thousands of servers. Connect only
  exchanges a few small messages when an app first finds a server.

#### Set it up

```sh
mkdir flaq-connect && cd flaq-connect
curl -O https://raw.githubusercontent.com/hyprlab/flaq/main/connect/docker-compose.yml
curl -o .env https://raw.githubusercontent.com/hyprlab/flaq/main/connect/.env.example
mkdir certs
```

Get the certificate as in [Certificates](#certificates), into `certs/`. Then
fill in `.env`:

| Variable | |
| --- | --- |
| `CONNECT_HOST` | Its host name. Invite links name it, and servers prove their keys to it by name, so choose it for good |
| `CONNECT_OPERATOR`, `CONNECT_POLICY_URL` | Who runs it and its policy, for anyone who asks (optional; the console can change them later) |
| `CONNECT_DOWNLOAD_URL` | Where invite links send people without the app; Flaq's releases page by default |
| `CONNECT_HANDLE_DOMAIN` | For home accounts at another domain than the host, such as `@ana@example.com` on `connect.example.com`: that domain's web server must pass `/.well-known/flaq` on to the Connect (optional; choose it before the first account) |

```sh
docker compose up -d
curl -s https://connect.example.com/.well-known/flaq    # {"kind":"connect",...}
docker compose logs connect                             # the link that makes the first admin
```

#### The console

Connect's console is at `https://connect.example.com/admin`. It shows what
Connect is doing (counts only: it never shows where a server or an app
connects from), the servers listed and the names they go by, and its
settings and admins. From it you remove a listing, block a server, and
suspend or release a name.

Nobody can sign in until the first admin exists. At its first start Connect
writes a one-time link to its log, good for a day, which makes the first
admin account: open it from `docker compose logs connect`. A restart before
it is used writes a new one. More admins get links of their own from
Settings, and anyone who can reach the server can always make one:

```sh
docker exec flaq-connect flaq-connect admin link     # a one-time link that makes an admin
docker exec flaq-connect flaq-connect admin list     # the admins
```

That is also the way back in after a forgotten password: make a link, make
a new account, and remove the old one in Settings.

#### Behind a reverse proxy

When a reverse proxy, such as Nginx Proxy Manager, already holds TCP 443 for
other sites, it can carry Connect's HTTPS side too:

1. In `.env`, set `CONNECT_HTTPS_PORT` to a free port, such as `8107`, and
   run `docker compose up -d`.
2. In the proxy, forward `connect.flaq.dev` (your host name) to
   `https://<machine>:8107`. The scheme is `https`: Connect only speaks
   HTTPS, also to the proxy. Give the proxy host a Let's Encrypt
   certificate.
3. On the router, forward **UDP** 443 straight to the machine running
   Connect. No HTTP proxy carries it: it is how servers keep their listing
   and how apps punch through.
4. Give Connect **the same certificate** the proxy got, in `certs/`, and
   again after each renewal: the servers and apps check it on the UDP side,
   where the proxy isn't in between.

5. Set `CONNECT_TRUST_PROXY=1` in `.env`: Connect then takes who is asking
   from the `X-Forwarded-For` the proxy adds, instead of the proxy's own
   address, for its limits on admissions and on sign-in attempts. Set it only
   when Connect's HTTPS port is reachable through the proxy alone, or anyone
   could claim any address.

#### Using it

- **A server** lists on it from its admin console, Flaq Connect: add
  `connect.example.com` under Connects, one per line. Its invite links then
  lead there.
- **An app** needs nothing to follow an invite link. To find servers by their
  name alone on it, add it in the app's App settings, Flaq Connect.
- **Names** are first come, first served. Suspend or release one in the
  console's Names, or from the command line:

  ```sh
  docker exec flaq-connect flaq-connect names                 # every name, its server, its contact
  docker exec flaq-connect flaq-connect names suspend NAME
  docker exec flaq-connect flaq-connect names release NAME
  ```

- **Back up** the `connect-data` volume for its names, settings and admins. The records in it
  come back by themselves, since each server sends its own again every few
  minutes.

### Certificates

The relay and Connect each serve their own certificate, from a certificate
authority, for their host name; a reverse proxy can't stand in front of them.
[Certbot](https://certbot.eff.org/) gets one from Let's Encrypt, and a small
hook copies it where the container reads it and restarts the container at
every renewal. For a relay, replace `connect` with `relay` throughout, and
`/opt/flaq-connect` with the directory you made.

Save the hook as `/etc/letsencrypt/renewal-hooks/deploy/flaq-connect.sh`:

```sh
#!/bin/sh
# Hands a renewed certificate to Flaq Connect, which runs as uid 1000.
set -e
case "$RENEWED_LINEAGE" in */connect.example.com) ;; *) exit 0 ;; esac
dir=/opt/flaq-connect/certs
install -m 0644 -o 1000 "$RENEWED_LINEAGE/fullchain.pem" "$dir/fullchain.pem"
install -m 0600 -o 1000 "$RENEWED_LINEAGE/privkey.pem" "$dir/privkey.pem"
docker restart flaq-connect 2>/dev/null || true
```

Then, with TCP port 80 open and nothing else listening on it:

```sh
sudo chmod +x /etc/letsencrypt/renewal-hooks/deploy/flaq-connect.sh
sudo certbot certonly --standalone -d connect.example.com \
    --deploy-hook /etc/letsencrypt/renewal-hooks/deploy/flaq-connect.sh
```

Certbot's timer renews it before it expires and runs the hook each time.
`sudo certbot renew --dry-run` checks that renewing works.

### When something is wrong

**Status on the console's Flaq Connect page stays at Connecting, or shows
Failed.** The server can't reach the Connect over UDP: an outgoing firewall
that allows only TCP, or a mistyped host name under Connects. Failed gives
the reason beside the host. "The gate isn't running" instead means the
container was started with `FLAQ_GATE=0`.

**"The relay can't be reached".** The relay's address or port is wrong, its
UDP port is closed in its firewall, or its certificate doesn't match its host
name. The reason follows on the same line.

**Listed, but no way in was checked.** UDP 4433 isn't forwarded to the
server, or a firewall on the machine drops it. Apps still try to punch
through, which fails when both sides are behind strict routers; forward the
port or use a relay.

**The relay's log says "no port left in the relay's range".** `RELAY_PUBLIC`
isn't an address of the machine's own (`ip -4 addr`), or every port in
`RELAY_PORTS` is taken: widen the range and open it in the firewall.

**"That access key isn't one this relay gave out."** The key on the console
doesn't match one in `RELAY_KEYS`, or the relay wasn't restarted after it was
added. **"This access key has used its traffic for the month."** The key's
allowance is used up until the first of next month, or until the relay's
operator raises it.

**Connect or the relay stops at start with "reading /certs/…".** The
certificate files are missing, or uid 1000 can't read them: run the hook
above again, or `sudo chown 1000 certs/*.pem`.

**A server or an app on the same network as your Connect can't reach it,
though everyone outside can.** The router doesn't send traffic for its own
public address back inside (NAT loopback, or hairpinning). Turn it on in the
router, for UDP as well as TCP: on pfSense, System, Advanced, Firewall & NAT,
NAT Reflection mode "Pure NAT" (the proxy mode carries TCP only) with
"Enable automatic outbound NAT for Reflection" ticked. When Connect's HTTPS
and UDP are on one machine, the local DNS answering its host name with that
machine's LAN address works too; behind a reverse proxy on another machine
it can't, since one name would need two addresses.

A server behind the same router as the Connect still looks to the Connect
like a private address, so the Connect can't confirm a way in from the
internet for it or help apps punch through to it. Forward the server's UDP
4433 (with reflection), or test with the server and the Connect on different
networks.

**An invite link opens in the browser but the app can't join.** The app
reached the Connect but not the server: the server is offline (the app says
so), or no way in works from where the app is. See the two entries above.
