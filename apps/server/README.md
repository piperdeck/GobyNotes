# Goby Server

A self-hosted server that syncs Goby between your devices, and lets people with accounts on it share notes and edit them together, live. It's built for a family or a small team (up to about 50 accounts) and runs happily on a Raspberry Pi 4 or a NAS.

Notes on the server aren't end-to-end encrypted: whoever runs the server can read them. Connections are encrypted (through the reverse proxy below), and for encryption at rest, use the host's disk encryption.

## Running it

```sh
docker run -d --name goby-server \
  -p 8080:8080 \
  -v goby-data:/data \
  -e GOBY_SERVER_NAME="Deck family notes" \
  -e GOBY_PUBLIC_URL="https://notes.example.com" \
  ghcr.io/<owner>/goby-server:0.5
```

Everything the server keeps is in the `/data` volume: an SQLite database (accounts, devices, sharing, settings and the notes themselves) and an `images/` folder.

On first start, the server prints a one-time setup link to its log (`docker logs goby-server`). Open it to make the first account, which is an admin. Everyone else joins with an invite code from the admin panel (`/admin`), or the admin makes their account for them.

### Without Docker

The server is one program that needs nothing else installed, for 64-bit Linux on ARM (a Raspberry Pi 4) and Intel or AMD. Unpack the one for your machine, and say where to keep its data:

```sh
GOBY_DATA=/srv/goby ./goby-server
```

It makes the folder if it isn't there. Settings, `backup` and `export` work as below, with `GOBY_DATA` set and without the `docker exec goby-server` in front. It still needs HTTPS in front of it.

### HTTPS

Goby only talks to the server over HTTPS, which comes from a reverse proxy in front of it. With [Caddy](https://caddyserver.com), which gets certificates by itself, this `docker-compose.yml` is all it takes:

```yaml
services:
  goby:
    image: ghcr.io/<owner>/goby-server:0.5
    restart: unless-stopped
    volumes:
      - goby-data:/data
    environment:
      GOBY_SERVER_NAME: Deck family notes
      GOBY_PUBLIC_URL: https://notes.example.com
      GOBY_TRUSTED_PROXIES: 172.16.0.0/12   # Docker's networks, where Caddy is

  caddy:
    image: caddy:2
    restart: unless-stopped
    ports:
      - "80:80"
      - "443:443"
    command: caddy reverse-proxy --from notes.example.com --to goby:8080

volumes:
  goby-data:
```

`GOBY_TRUSTED_PROXIES` lists the addresses the server believes about `X-Forwarded-Proto` and `X-Forwarded-For`, so put your proxy there and nothing else. On a home network or over Tailscale, without a domain, set `GOBY_ALLOW_HTTP=true` instead. Goby then warns once before connecting, and only connects to private addresses.

### Settings

| Variable | Default | |
| --- | --- | --- |
| `GOBY_SERVER_NAME` | `Goby Server` | Shown on devices when they connect |
| `GOBY_PUBLIC_URL` | | The server's address, for the setup link |
| `GOBY_TRUSTED_PROXIES` | | Comma-separated addresses and ranges (`10.0.0.2`, `172.16.0.0/12`) |
| `GOBY_ALLOW_HTTP` | `false` | Accept plain HTTP |
| `GOBY_MAX_IMAGE_MB` | `25` | The largest image a device can upload |
| `GOBY_USER_QUOTA_GB` | none | Each account's storage quota (the admin can set one per account) |
| `GOBY_ADVERTISE` | `true` | Advertise the server on the local network with Bonjour, which needs `--network host` |
| `PORT` | `8080` | |

### Updating

Pull the new image and restart the container. If the database needs migrating, the server first copies it to `/data/backups/`.

## Backing up

Back up the `/data` volume. You can also write a consistent snapshot while the server runs:

```sh
docker exec goby-server goby-server backup /data/backups/goby.tar
```

To restore it, stop the server, empty the volume, and unpack the tar into it.

To take one person's notes out of the server, as ordinary note files any Goby can open:

```sh
docker exec goby-server goby-server export <username> /data/export/<username>
```

## The admin panel

At `/admin`, for admins, signed in with their Goby username and password. It has every account, with their devices, storage and status, and lets you lock, delete, reset passwords, set quotas and make admins. It also has invite codes, notes left behind by deleted accounts, and the server's version and storage.

## Developing

See [CLAUDE.md](CLAUDE.md). The protocol devices speak is in [format/SyncFormat.md](../../format/SyncFormat.md), under "Protocol", and the design is in [specs/apps/server.md](../../specs/apps/server.md).
