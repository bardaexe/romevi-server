---
title: Host it on Pterodactyl
description: Import the ROME VI egg into a Pterodactyl panel, create a server, open its UDP port and keep it updated.
audience: owners
order: 4
section: Getting started
---

# Host it on Pterodactyl

If you run a game hosting panel such as Pterodactyl, the ROME VI server has an **egg**: a
ready-made server type that installs the server, starts it with the port the panel gives it,
and writes your server's name, player slots and license key into its files. This page takes
you from importing the egg to a server in the launcher's server list. For CubeCoders' AMP, see
[Host it on AMP](amp.md).

You need a working panel with at least one node (Wings), and a license key from the portal (see
[Get a license key](install.md#3-get-a-license-key)). The node's machine must be 64-bit Linux
(x86-64) and must be able to reach `https://portal.romevi.net` to install the server.

## 1. Import the egg

1. In the panel's admin area, open **Nests**. Use a nest of your own for ROME VI, or an existing one.
2. Save the text under [The egg file](#the-egg-file) below as `egg-romevi-server.json`, press
   **Import Egg**, choose the nest, and upload that file. You can also paste the text into a
   new egg.

3. Open the new egg, **ROME VI Server**, to see what it sets:

| Part | Value |
| --- | --- |
| Docker image | `ghcr.io/parkervcp/yolks:debian` (the server is a single static program, so any current Linux image runs it) |
| Start command | `./romevi-server serve` |
| Ready when the console says | `type help for commands, quit to stop` |
| Stop command | `quit` (the server stops its resources and gives up its license lease) |
| Install | Downloads the build you choose from the portal, checks its checksum, unpacks it |

## 2. Create a server

1. Open **Servers**, then **Create New**, and pick the **ROME VI Server** egg.
2. Give the server an **allocation**: an address and a port on the node. The server uses this
   one port, **UDP**, for everything: players' games, launchers, voice and the portal's check
   that your server can be reached. Port 46060 is the default for ROME VI, and any free port
   works. No other ports are needed, and no TCP port.
3. Set the resources: memory and CPU for the players and resources you expect, and disk space
   for the package, your resources, streamed assets and the `db` folder.
4. Fill in the variables below, then create the server. The panel runs the install, which ends
   with `Done. ROME VI server build N is installed.`

## 3. The variables

| Variable | What it does |
| --- | --- |
| **Server name** | The server's name on its console and on its page in the portal. Up to 64 characters, no quotes or backslashes. What players see in the list is set on the portal |
| **Max players** | Player slots, 1 to 2048 |
| **License key** | The key from the portal's **Servers** page. The server does not start without it |
| **Server build** | Which build the installer fetches: `latest`, or a build number such as `11`. Used at install and reinstall |

The server's port is not a variable: it is the allocation you gave the server.

**The license key is a secret.** Anyone who can see the **Startup** page of your server in the
panel can read it, so give Startup access only to people you would trust with the key. If it
leaks, press **Rotate key** on the portal and enter the new key here: the old key stops
working at once.

You can change the name, the slots and the key later on the server's **Startup** page. They
take effect at the next start.

## 4. Open the port

Players connect to the allocation's address and port over **UDP**. Open that UDP port in every
firewall on the way:

- the node's own firewall, for example `sudo ufw allow 46060/udp` (use your port);
- your hosting provider's firewall or security group, if it has one;
- your router (port forwarding), if the node is at home.

Pterodactyl publishes an allocation for both TCP and UDP by itself, so the panel needs nothing
else. The server asks no router for anything (UPnP is off unless you write `upnp = true` in
`server.toml`), and a server on a node with a public address needs no forwarding.

## 5. Start it

Press **Start**. The panel's console shows the log, and the server is ready when it prints:

```text
ready · type help for commands, quit to stop
```

Then it holds a lease with the portal, and appears under **Servers** on the portal as
**Online**, and in the launcher's server list once the portal can reach the port (see
[Check the listing](install.md#6-check-the-listing)). Type commands such as `status` or
`help` into the panel's console: [The console](console.md) lists them.

## What the panel writes into the server's files

On every start the panel sets exactly four lines and leaves everything else as you wrote it:

| File | Line | From |
| --- | --- | --- |
| `server.toml` | `listen = "0.0.0.0:<port>"` | The server's allocation |
| `server.toml` | `name = "<name>"` | **Server name** |
| `server.toml` | `max_players = <number>` | **Max players** |
| `secrets.toml` | `license_key = "<key>"` | **License key** |

So change those four through the panel's variables: a different value typed into these lines in
the file manager is replaced at the next start. Everything else is yours to edit in the file
manager, or on the console: [server.toml, table by table](server-toml.md) goes through every setting.
The panel only replaces a line that is there and begins with its key, so do not delete, indent or
comment out these four lines.

The first install writes `server.toml`, `permissions.toml`, `secrets.toml` and `mods.toml` from the
package's examples and the resource `resources/spawnmanager`, which puts players into the world. It never
overwrites what exists.

## Resources and data

The server's folder holds `resources/` and `db/`. Upload a resource into `resources/` with the
panel's file manager or SFTP, then add its name to `start` under `[resources]`
in `server.toml`, or start it on the console. [Resources](resources.md) explains how they work. The `db` folder holds the server
key, the players' profiles, the world and their money; the panel's backups include it, and
keeping it keeps the server key the same. The server makes [backups of its own](databases-and-backups.md) too,
in `backups/`. A database your panel gives you works as well: put its address, name and user under
`[database]` in `server.toml`, and its password in `secrets.toml`. Leave spaces before `name` there, as in
`  name = "romevi"`: the panel writes your server's name over every line that starts with `name =`.

## Updating

Server builds are numbered (Build 1, 2, ...) and the egg installs release builds. The server updates itself in
the panel too: it looks for a newer build each time it starts, and only then, so restart it now and then. See
[Automatic updates](updating.md#automatic-updates). By hand, for a server of build 14 or older or one that may not
write to its own folder:

1. Make a backup in the panel, if you want one.
2. Set **Server build** to `latest`, or to the number you want. An older build can install
   a newer one again when it starts.
3. Stop the server, open **Settings** and press **Reinstall Server**, then start it.

A reinstall puts the new program and the example resources in place and keeps your
`.toml` files, your resources and `db`. [Updating, builds and channels](updating.md) says
what a build changes and how players' games and servers must match.

## If it does not start

- **`there is no license key`**: enter the key in **License key**, and restart.
- **The server's page on the portal says Not reachable**: the UDP port is not open all the
  way to the node. Check the node's firewall and your provider's, then see
  [Troubleshooting](troubleshooting.md).
- **The install fails with `No ROME VI server build`**: **Server build** names a number that
  does not exist; use `latest`.
- **The install cannot download**: the node's machine cannot reach `portal.romevi.net` over
  https.
- **`problems in the configuration`**: the console names each file, line and column; the keys and
  their values are in [server.toml, table by table](server-toml.md).
- **Players past about a hundred cannot join, and the console says `could not start a stream's
  thread`**: the node limits the processes and threads of each container, 512 by default
  (`container_pid_limit` in the node's Wings configuration). The server uses two
  to five threads for each player and a few of its own: raise the limit on the node to at least five
  for each slot and some room (about 12000 for 2048 slots), and restart Wings.

## The egg file

Save this as `egg-romevi-server.json`, then use **Import Egg**:

```json
{
    "_comment": "Generated file: do not edit by hand.",
    "meta": {
        "version": "PTDL_v2",
        "update_url": null
    },
    "exported_at": "2026-12-21T00:00:00+00:00",
    "name": "ROME VI Server",
    "author": "noreply@romevi.net",
    "description": "The dedicated server for ROME VI, a multiplayer platform for GTA VI. Installs the newest release build (or the one you choose) from the ROME VI portal, and keeps the port, name, player slots and license key of the server's .toml files in step with the panel.",
    "features": null,
    "docker_images": {
        "Debian": "ghcr.io/parkervcp/yolks:debian"
    },
    "file_denylist": [],
    "startup": "./romevi-server serve",
    "config": {
        "files": "{\n    \"server.toml\": {\n        \"parser\": \"file\",\n        \"find\": {\n            \"listen =\": \"listen = \\\"0.0.0.0:{{server.build.default.port}}\\\"\",\n            \"name =\": \"name = \\\"{{server.build.env.SERVER_NAME}}\\\"\",\n            \"max_players =\": \"max_players = {{server.build.env.MAX_PLAYERS}}\"\n        }\n    },\n    \"secrets.toml\": {\n        \"parser\": \"file\",\n        \"find\": {\n            \"license_key =\": \"license_key = \\\"{{server.build.env.LICENSE_KEY}}\\\"\"\n        }\n    }\n}",
        "startup": "{\n    \"done\": \"type help for commands, quit to stop\"\n}",
        "logs": "{}",
        "stop": "quit"
    },
    "scripts": {
        "installation": {
            "script": "#!/bin/bash\n# Copyright (c) 2026 ROME VI and the ROME VI contributors.\n# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0\n\n# The egg's install script (kept here as a plain file to read and test; the egg holds the same text).\n# Runs in the panel's installer container with the server's folder at /mnt/server.\nset -eo pipefail\n\nPORTAL=\"${ROMEVI_PORTAL:-https://portal.romevi.net}/api/v1\"\nSERVER_FOLDER=\"${ROMEVI_SERVER_FOLDER:-/mnt/server}\"\nPLATFORM=\"linux\"\nCHANNEL=\"release\"\n\nmkdir -p \"$SERVER_FOLDER\"\ncd \"$SERVER_FOLDER\"\n\n# Which build: the newest of the release channel, or the number asked for.\nWANTED=\"${VERSION:-latest}\"\nif [ \"$WANTED\" = \"latest\" ] || [ -z \"$WANTED\" ]; then\n    LIST=$(curl -fsSL \"$PORTAL/downloads?channel=$CHANNEL\")\n    RELEASE=$(echo \"$LIST\" | jq -c --arg platform \"$PLATFORM\" \\\n        '[.[] | select(.product == \"server\" and .platform == $platform and (.version | test(\"^[0-9]+$\")))] | max_by(.version | tonumber) // empty')\nelse\n    LIST=$(curl -fsSL \"$PORTAL/downloads/history?product=server&channel=$CHANNEL&platform=$PLATFORM\")\n    RELEASE=$(echo \"$LIST\" | jq -c --arg version \"$WANTED\" '[.[] | select(.version == $version)][0] // empty')\nfi\nif [ -z \"$RELEASE\" ]; then\n    echo \"No ROME VI server build '$WANTED' for Linux on the release channel.\"\n    exit 1\nfi\nBUILD=$(echo \"$RELEASE\" | jq -r '.version')\nFILE_ID=$(echo \"$RELEASE\" | jq -r '.id')\nEXPECTED=$(echo \"$RELEASE\" | jq -r '.sha256')\necho \"Installing ROME VI server build $BUILD\"\n\n# The package: the portal gives a short-lived link to it.\nLINK=$(curl -fsSL \"$PORTAL/downloads/$FILE_ID\" | jq -r '.url')\ncase \"$LINK\" in\n    https://*) ;;\n    /*) LINK=\"${PORTAL%/api/v1}$LINK\" ;;\n    *) echo \"The portal gave no usable download link.\"; exit 1 ;;\nesac\ncurl -fsSL -o romevi-server-package.zip \"$LINK\"\nACTUAL=$(sha256sum romevi-server-package.zip | cut -d' ' -f1)\nif [ \"$ACTUAL\" != \"$EXPECTED\" ]; then\n    echo \"The download does not match its checksum; nothing was installed.\"\n    rm -f romevi-server-package.zip\n    exit 1\nfi\n\n# The package holds the program, its licenses, the starter files and the example resources.\n# It holds none of the owner's .toml files and no db, so unpacking over an older install keeps those.\nunzip -o -q romevi-server-package.zip\nrm -f romevi-server-package.zip\nchmod +x romevi-server\nmkdir -p resources db\n\n# Starter files and the resource that spawns players, on the first install only: `init` never\n# writes over what is there.\nif [ ! -f server.toml ] || [ ! -f permissions.toml ] || [ ! -f secrets.toml ]; then\n    ./romevi-server init --directory .\nfi\nchmod 600 secrets.toml\n\necho \"Done. ROME VI server build $BUILD is installed.\"\n",
            "container": "ghcr.io/parkervcp/installers:debian",
            "entrypoint": "bash"
        }
    },
    "variables": [
        {
            "name": "Server name",
            "description": "The server's name on its console and on its page in the portal (name in server.toml). Players see the name set on the portal, not this one. Up to 64 characters, no quotes or backslashes.",
            "env_variable": "SERVER_NAME",
            "default_value": "My ROME VI server",
            "user_viewable": true,
            "user_editable": true,
            "rules": "required|string|max:64|regex:/^[^\"\\\\]+$/",
            "field_type": "text"
        },
        {
            "name": "Max players",
            "description": "How many players may be on at once (max_players in server.toml), 1 to 2048.",
            "env_variable": "MAX_PLAYERS",
            "default_value": "32",
            "user_viewable": true,
            "user_editable": true,
            "rules": "required|integer|between:1,2048",
            "field_type": "text"
        },
        {
            "name": "License key",
            "description": "The server's license key from the ROME VI portal (Servers > New server). Keep it secret: anyone who can see it can run a server under your name. Only people you give Startup access can see this field. The server does not start without a key.",
            "env_variable": "LICENSE_KEY",
            "default_value": "",
            "user_viewable": true,
            "user_editable": true,
            "rules": "nullable|string|max:200|regex:/^[A-Za-z0-9_-]+$/",
            "field_type": "text"
        },
        {
            "name": "Server build",
            "description": "Which server build the installer fetches: latest, or a build number such as 11. Used when the server is installed or reinstalled; changing it does not update a server that is already installed.",
            "env_variable": "VERSION",
            "default_value": "latest",
            "user_viewable": true,
            "user_editable": true,
            "rules": "required|string|max:10|regex:/^[a-z0-9]{1,10}$/",
            "field_type": "text"
        }
    ]
}
```
