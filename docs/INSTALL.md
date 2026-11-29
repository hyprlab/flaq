# Installing Flaq

Step by step, from an empty machine to people chatting: the Messaging Server,
and, if you want them, your own Flaq Relay and Flaq Connect. Everything runs
with Docker Compose from the published images. Day-to-day running (every
setting, backups, commands, troubleshooting) is in
[DOCUMENTATION.md](DOCUMENTATION.md); how Connect and the relay work is in
[CONNECT.md](CONNECT.md).

## Which parts you need

| Part | Who runs it | You need it when |
| --- | --- | --- |
| **Messaging Server** (`hyprlab/flaq`) | Anyone hosting a group | Always: it is where accounts and the encrypted messages live |
| **Flaq Relay** (`hyprlab/flaq-relay`) | You, on a rented server, or someone you trust | A server at home should not give its home address to the people who use it |
| **Flaq Connect** (`hyprlab/flaq-connect`) | Rarely you: Flaq runs `connect.flaq.dev` for everyone | You want a directory of your own instead of, or besides, `connect.flaq.dev` |

People use the **Flaq app** (the desktop app for Linux, from the
[releases page](https://github.com/hyprlab/flaq/releases)): the browser is
only for setup and the admin console.

> **While Flaq 1.0.0 is in beta**, the images exist only as `:beta` and
> versions such as `:1.0.0-beta.1`, so the compose files and `.env.example`
> files below use `IMAGE_TAG=beta`. Once the stable 1.0.0 is out, set it to
> `latest` to follow stable releases.

## Before you start

- A Linux machine with **Docker Engine 24 or newer and the Compose plugin**:
  `docker compose version` prints a version. Docker's own
  [install guide](https://docs.docker.com/engine/install/) covers each
  distribution.
- For the Messaging Server: one CPU and 1 GB of memory carry a group of a
  few hundred; disk for the files people send.
- For a relay or a Connect: a rented server (VPS) with a public IPv4 address,
  a domain name you control, and TCP port 80 free for the certificate.

Each part lives in a directory of its own, with its `docker-compose.yml` and
a `.env` beside it. The commands below assume a shell in that directory.

## The Messaging Server

### 1. Download and configure

```sh
mkdir flaq && cd flaq
curl -O https://raw.githubusercontent.com/hyprlab/flaq/main/server/docker-compose.yml
curl -o .env https://raw.githubusercontent.com/hyprlab/flaq/main/server/.env.example
sed -i "s/^POSTGRES_PASSWORD=.*/POSTGRES_PASSWORD=$(openssl rand -hex 24)/" .env
```

Set the database password now, before the first start: the database is
created with it, and changing it later means changing it inside the database
too. Everything else in `.env` is optional and explained there and in
[DOCUMENTATION.md](DOCUMENTATION.md#configuration).

### 2. Choose how people reach it

The apps reach a server in one of two ways. Pick one; you can add the other
later.

| | With your own domain | At home, through Flaq Connect |
| --- | --- | --- |
| People add it by | Its address, `chat.example.com` | An invite link, `https://connect.flaq.dev/your-name#k=…` |
| You need | A domain, HTTPS (a reverse proxy) | Nothing: no domain, no certificate |
| Ports | TCP 443 on the proxy | UDP 4433, forwarded on the router if you can |
| The home address | Public, as for any website | Given only to people with an invite link, or to nobody with a relay |

#### With your own domain

Point the domain's DNS at the machine, and put a reverse proxy with HTTPS in
front of port 8105. [Caddy](https://caddyserver.com/docs/install) gets and
renews the certificate by itself; its whole configuration, in
`/etc/caddy/Caddyfile`:

```
chat.example.com {
    reverse_proxy 127.0.0.1:8105
}
```

Then, in `.env`:

```
TRUST_PROXY=1
SESSION_COOKIE_SECURE=1
PUBLIC_URL=https://chat.example.com
```

nginx and Cloudflare Tunnel work too; nginx needs WebSockets and large uploads
turned on ([DOCUMENTATION.md](DOCUMENTATION.md#behind-a-reverse-proxy)).
Start the server and open `https://chat.example.com`:

```sh
docker compose up -d
```

#### At home, through Flaq Connect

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

### 3. The setup wizard

The first visit opens the setup wizard. It creates the admin account (there
is no default account or password), the #general and #random channels, and
asks whether anyone may create an account from the app. It ends in the admin
console at `/admin`.

**At home:** open Flaq Connect in the console and tick **List this server on
Flaq Connect**. Within half a minute Status shows `connect.flaq.dev` as Listed
and which ways in it could check, and the **invite link** is ready to share. A
**name** makes the link short enough to say aloud
(`https://connect.flaq.dev/anas-place#k=…`).

### 4. The first people

1. Download `Flaq-<version>-x86_64.AppImage` from the
   [releases page](https://github.com/hyprlab/flaq/releases), make it
   executable (`chmod +x Flaq-*.AppImage`) and open it.
2. **The admin signs in to the app once**, with the account the wizard made:
   that is when their encryption keys are made. Until then, nobody can share
   a conversation's keys with them.
3. Everyone else pastes the server's address or the invite link where the app
   asks for one, then creates an account, or signs in to one the admin made
   (People, in the console). With sign-up off, only the admin adds people.

There is nothing else to set up for encryption: each person's keys are sealed
by their own password ([ENCRYPTION.md](ENCRYPTION.md)).

**Email is optional.** With a mail server set under Server settings > Email
in the console, people who forget their password ask the app for a link
that sets a new one; send yourself the test message there to check it.
Links in the email open the address the console was open at when you saved
it, so save it from the server's public address. Without a mail server, an
admin sets a new password on the People page.

### 5. Check it and keep it

```sh
docker compose ps                         # flaq healthy, flaq-db healthy
curl -s http://localhost:8105/healthz     # {"ok":true,"version":"..."}
docker compose logs -f flaq               # what it is doing
```

- **Back up** the database and the `flaq-data` volume
  ([DOCUMENTATION.md](DOCUMENTATION.md#backups)). The volume holds
  `server-key.pem`, the server's identity: restored without it, the server
  looks like a different one to every app, and its invite links stop working.
- **Update** with `docker compose pull && docker compose up -d`; migrations
  run by themselves.

## Flaq Relay

A relay hides a home server's address from everyone except the relay's
operator: the server keeps one tunnel open to the relay, and the apps reach
the server at the relay's address. The relay passes on packets it can't read.
Skip this part if you will use a relay someone else runs: they give you its
address and an access key, and you go to
[Turning it on](#turning-the-relay-on).

### What it needs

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

### Set it up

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

### Turning the relay on

On the Messaging Server's admin console, Flaq Connect, under **Hide my home
address**: enter the relay's address with its port (`relay.example.com:7443`)
and the access key, then tick **Send everything through a relay**. Status
then reads "Through the relay, at" the relay's address, with the traffic used
this month. From then on the server opens no router port, offers no other way
in, and while the relay is down it is listed nowhere rather than give its
address away.

## Flaq Connect

Most servers never need their own: `connect.flaq.dev` is built in, keeps no
server's address, and carries no messages. Run a Connect to depend on nobody
else's, or for a community whose servers list on it. A server can list on
several Connects at once, and apps ask each one.

### What it needs

- A VPS and a host name with an **A record only**, such as
  `connect.example.com`. Connect relies on seeing each app's and server's real
  address, which Docker hides for IPv6 traffic unless its IPv6 support is
  set up, so leave out the AAAA record.
- Open in the firewall: TCP 443 and UDP 443, and TCP 80 for the certificate.
- Little else: a small VPS carries thousands of servers. Connect only
  exchanges a few small messages when an app first finds a server.

### Set it up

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

### The console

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

### Behind a reverse proxy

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

### Using it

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

## Certificates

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

## When something is wrong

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

Anything else about running the server is under
[Troubleshooting](DOCUMENTATION.md#troubleshooting).
