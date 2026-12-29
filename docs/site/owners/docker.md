---
title: Run it in Docker
description: Run the server from its container image with Docker Compose, keep its data in volumes and update it by pulling the new image.
audience: owners
order: 3
section: Getting started
---

# Run it in Docker

Every server build is also published as a container image for Linux (x86-64):

```text
ghcr.io/bardaexe/romevi-server
```

The image holds the same files as the Linux download (the program, its license texts, the
starter files and the example resources) and nothing else: no license key, no configuration.
You give it your `.toml` files, and it keeps your resources and databases in volumes that
outlive the container.

## Tags

| Tag | What it is |
| --- | --- |
| `latest` | The newest build of the release channel |
| `release` | The same: the newest build of that channel |
| `dev` | The newest build of the dev channel, where new builds come out first; for developers (see [The Dev channel](updating.md#the-dev-channel)) |
| `42` | Build 42, for ever. Pin a number to update only when you choose |
| `sha-<commit>` | The build made from that commit of the server's source |

## What is in the container

| Path | What it is |
| --- | --- |
| `/opt/romevi/` | The program and the package's files, read-only |
| `/romevi/` | The server's folder, where it runs |
| `/romevi/server.toml` | Yours, mounted from your machine (read-only is fine) |
| `/romevi/permissions.toml`, `/romevi/secrets.toml` | Yours, mounted the same way |
| `/romevi/resources/` | A volume: your resources. A new volume starts with the example resources and `spawnmanager`, which puts players into the world |
| `/romevi/db/` | A volume: the profile store with the server key, the world, what resources save |

The server listens on **UDP port 46060** in the container: one port for everything (players'
games, launchers, voice and the portal's check). It runs as a user without rights (user id
65532), never as root.

## Start with Docker Compose

1. Make a folder for the server and write the starter files into it with the image's own
   `init`:

   ```sh
   mkdir romevi && cd romevi
   docker run --rm -u "$(id -u):$(id -g)" -v "$PWD:/out" ghcr.io/bardaexe/romevi-server init --directory /out
   ```

   It also writes the folder `resources`. You need it only when you use a folder of your own instead of
   the volume below.

2. In `server.toml`, listen on every address inside the container, and in `secrets.toml` put your
   license key from the portal (see [Get a license key](install.md#3-get-a-license-key)):

   ```toml
   [network]
   listen = "0.0.0.0:46060"
   ```

   ```toml
   # secrets.toml
   [server]
   license_key = "romevi_sk_..."
   ```

   On Linux, `init` lets only you read `secrets.toml`. Give it to the container's user:

   ```sh
   sudo chown 65532 secrets.toml
   ```

3. Save this as `docker-compose.yml` in the same folder:

   ```yaml
   services:
     server:
       image: ghcr.io/bardaexe/romevi-server:latest
       container_name: romevi-server
       restart: unless-stopped
       stdin_open: true
       tty: true
       ports:
         - "46060:46060/udp"
       volumes:
         - ./server.toml:/romevi/server.toml:ro
         - ./permissions.toml:/romevi/permissions.toml:ro
         - ./secrets.toml:/romevi/secrets.toml:ro
         - resources:/romevi/resources
         - db:/romevi/db
       stop_grace_period: 20s

   volumes:
     resources:
     db:
   ```

4. Start it, and follow its log:

   ```sh
   docker compose up -d
   docker compose logs -f server
   ```

Open UDP port 46060 in your firewalls as for any server (see
[Open your port](install.md#4-open-your-port)). To use another port outside, change the left
number only (`"47000:46060/udp"`) and open that one.

Behind a relay ([Hosting behind a relay](relay.md)) the container needs no published port: the
server connects out to the relay, and players come in through it.

`secrets.toml` holds your license key: keep it on the server's machine only, never in an image,
a repository or a shared folder.

### Many players

A player who plays needs two threads of the server (their game's requests and their launcher's
lease), up to four while their game downloads and one more while a resource records it, and there
are a few for the server
itself. A connection costs no thread until it opens a conversation. A container whose process
limit is lower than that turns players away: the log says `could not start a stream's thread`.
Docker sets no limit unless you do; if your host sets one (`pids_limit`), allow at least five
for each slot and some room:

```yaml
services:
  server:
    pids_limit: 12000   # 2048 slots
```

## The console

`stdin_open` and `tty` keep the server's console open. Attach to it to type commands:

```sh
docker attach romevi-server
```

Leave it with **Ctrl+P** then **Ctrl+Q**: **Ctrl+C** there stops the server. Everything the
console does is in [The console](console.md).

## Stopping

`docker compose stop` sends the server the same signal as **Ctrl+C**: it stops its
resources, releases its license lease and tells players' games it is stopping. Give it the
20 seconds of `stop_grace_period`; a server killed sooner leaves its lease to expire on the
portal (up to 90 seconds).

## Your resources and data

Resources live in the `resources` volume. Copy a resource in with `docker cp`, then start it
from `server.toml` or the console:

```sh
docker cp ./my-resource romevi-server:/romevi/resources/my-resource
```

To change where players spawn, copy `spawnmanager` out, edit it and copy it back:

```sh
docker cp romevi-server:/romevi/resources/spawnmanager ./spawnmanager
docker cp ./spawnmanager/. romevi-server:/romevi/resources/spawnmanager
```

You can also use folders of your own instead of the volumes. They must be writable by user
id 65532:

```yaml
    volumes:
      - ./resources:/romevi/resources
      - ./db:/romevi/db
```

```sh
mkdir -p resources db && sudo chown -R 65532:65532 resources db
```

The server's own [backups](databases-and-backups.md) go to `/romevi/backups`, which is gone with the container
unless you mount it: add a volume for it, or set `folder = "db/backups"` under `[backups]`. The `db` volume holds the server key, the players'
profiles, the world and their money. Keep it when you recreate the container, and the server
key stays the same.

## Health

The image checks itself every 30 seconds: it asks the running server who is on, over the
container's own loopback. `docker ps` shows the server as `healthy` once it answers. The check
expects port 46060 inside the container; a `server.toml` that listens on another port inside
needs its own check in `docker-compose.yml`:

```yaml
    healthcheck:
      test: ["CMD", "/opt/romevi/romevi-server", "inspect", "--server", "127.0.0.1:47000"]
```

## Updating the image

The server in the image does not replace itself. It looks for newer builds like any server
and says so in its log (`build 43 is out on release (this is build 42): pull the new image to
update`); you update the image:

```sh
docker compose pull
docker compose up -d
```

Compose stops the old container, keeps the volumes and starts the new image with them.
The setting `restart_when_empty` under `[updates]` has no effect in the image.

To update by itself, run a tool that pulls new images and recreates the container, such as
Watchtower. With Watchtower, label the server and let it watch only labelled containers:

```yaml
services:
  server:
    # ... as above ...
    labels:
      - com.centurylinklabs.watchtower.enable=true

  watchtower:
    image: containrrr/watchtower
    restart: unless-stopped
    volumes:
      - /var/run/docker.sock:/var/run/docker.sock
    command: --label-enable --cleanup --interval 21600
```

Such a tool restarts the server whenever a new image appears, even while players are on. To
choose the moment yourself, pin a build number (`ghcr.io/bardaexe/romevi-server:42`) and change
it when you update.

## Without Compose

```sh
docker volume create romevi-resources
docker volume create romevi-db
docker run -d --name romevi-server --restart unless-stopped -it \
  -p 46060:46060/udp \
  -v "$PWD/server.toml:/romevi/server.toml:ro" \
  -v "$PWD/permissions.toml:/romevi/permissions.toml:ro" \
  -v "$PWD/secrets.toml:/romevi/secrets.toml:ro" \
  -v romevi-resources:/romevi/resources \
  -v romevi-db:/romevi/db \
  --stop-timeout 20 \
  ghcr.io/bardaexe/romevi-server:latest
```

## Build the image yourself

The image is built from the server's source with its own Dockerfile, which builds the program
exactly as the Linux download is built and packages the same files. From a copy of the
server's source:

```sh
docker build -f deploy/server.Dockerfile -t romevi-server .
```

A build made this way has no build number: its server names the newest published build in
its log and installs nothing.
