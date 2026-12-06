# Installing Flaq

Step by step, from an empty machine to people chatting: the Flaq Server,
at its own domain. Everything runs with Docker Compose from the published
image. Day-to-day running (every setting, backups, commands, troubleshooting)
is in [DOCUMENTATION.md](DOCUMENTATION.md).

## Which parts you need

| Part | Who runs it | You need it when |
| --- | --- | --- |
| **Flaq Server** (`hyprlab/flaq`) | Anyone hosting a group | Always: it is where accounts and the encrypted messages live |

Flaq Connect, for servers at home without a domain, and Flaq Relay are
paused and not released; how to run them is kept in
[CONNECT.md](CONNECT.md#running-connect-and-the-relay).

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
- For the Flaq Server: one CPU and 1 GB of memory carry a group of a
  few hundred; disk for the files people send.
- For a relay or a Connect: a rented server (VPS) with a public IPv4 address,
  a domain name you control, and TCP port 80 free for the certificate.

Each part lives in a directory of its own, with its `docker-compose.yml` and
a `.env` beside it. The commands below assume a shell in that directory.

## The Flaq Server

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

### 2. Give it a domain and HTTPS

People add the server by its address, such as `chat.example.com`, or by an
invite link it makes. Point the domain's DNS at the machine, and put a reverse proxy with HTTPS in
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

### Calls: the ports to open

Voice, video and screen sharing reach the server straight, not through the
reverse proxy or Cloudflare, which carry neither. Open and forward these to
the machine, each on the same number outside and in:

| Port | For |
| --- | --- |
| 7882/udp | Calls' media (`CALL_UDP_PORT`) |
| 7881/tcp | Calls' media where UDP is blocked (`CALL_TCP_PORT`) |

The server looks up its public address by itself; behind NAT, such as at
home, set it in `.env` as `CALL_PUBLIC_IP` (your public IP), or the LAN
address for calls only on your network. `FLAQ_CALLS=0` turns calls off.
Joining a call goes through the server's own address (`/rtc`), so the proxy
needs nothing new.

### 3. The setup wizard

The first visit opens the setup wizard. It creates the admin account (there
is no default account or password), the #general and #random channels, and
asks whether anyone may create an account from the app. It ends in the admin
console at `/admin`.

### 4. The first people

1. Download `Flaq-<version>-x86_64.AppImage` from the
   [releases page](https://github.com/hyprlab/flaq/releases), make it
   executable (`chmod +x Flaq-*.AppImage`) and open it.
2. **The admin signs in to the app once**, with the account the wizard made:
   that is when their encryption keys are made. Until then, nobody can share
   a conversation's keys with them.
3. Everyone else pastes the server's address or an invite link where the app
   asks for one, then creates an account, or signs in to one the admin made
   (People, in the console). **Invite links**, made under Invite links on the
   People page, let people create an account even with sign-up off; each can
   run out after a time or a number of uses, and be revoked. With sign-up off
   and no invite link, only the admin adds people.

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

Anything about running the server day to day is under
[Troubleshooting](DOCUMENTATION.md#troubleshooting).
