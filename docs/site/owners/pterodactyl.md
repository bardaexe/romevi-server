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
and writes your server's name, player slots and license key into `server.cfg`. This page takes
you from importing the egg to a server in the launcher's server list.

You need a working panel with at least one node (Wings), and a license key from the portal (see
[Get a license key](install.md#3-get-a-license-key)). The node's machine must be 64-bit Linux
(x86-64) and must be able to reach `https://portal.romevi.net` to install the server.

## 1. Import the egg

1. In the panel's admin area, open **Nests**. Use a nest of your own for ROME VI, or an existing one.
2. Press **Import Egg**, choose the nest, and upload the file `egg-romevi-server.json`.
   You can also paste its text into a new egg. To fetch the file, download it from:

   ```text
   https://raw.githubusercontent.com/bardaexe/romevi-server/main/tools/pterodactyl/egg-romevi-server.json
   ```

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
| **Server name** | `sv_hostname`: the server's name on its console and on its page in the portal. Up to 64 characters, no quotes or backslashes. What players see in the list is set on the portal |
| **Max players** | `sv_maxclients`: player slots, 1 to 2048 |
| **License key** | `set license_key`: the key from the portal's **Servers** page. The server does not start without it |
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
else. The server asks no router for anything (UPnP is off unless you add `set sv_upnp on` to
`server.cfg`), and a server on a node with a public address needs no forwarding.

## 5. Start it

Press **Start**. The panel's console shows the log, and the server is ready when it prints:

```text
ready · type help for commands, quit to stop
```

Then it holds a lease with the portal, and appears under **Servers** on the portal as
**Online**, and in the launcher's server list once the portal can reach the port (see
[Check the listing](install.md#6-check-the-listing)). Type commands such as `status` or
`help` into the panel's console: [The console](console.md) lists them.

## What the panel writes into server.cfg

On every start the panel sets exactly four lines in `server.cfg` and leaves everything else as
you wrote it:

| Line | From |
| --- | --- |
| `endpoint_add_udp "0.0.0.0:<port>"` | The server's allocation |
| `sv_hostname "<name>"` | **Server name** |
| `sv_maxclients <number>` | **Max players** |
| `set license_key "<key>"` | **License key** |

So change those four through the panel's variables: a different value typed into these lines in
the file manager is replaced at the next start. Everything else is yours to edit in the file
manager, or on the console: [server.cfg explained](server-cfg.md) goes through every setting.
The panel only replaces a line that is there, so do not delete these four lines.

The first install writes `server.cfg` and `permissions.cfg` from the package's examples, and
never overwrites a file that exists.

## Resources and data

The server's folder holds `resources/` and `db/`. Upload a resource into `resources/` with the
panel's file manager or SFTP, then start it from `server.cfg` (`ensure my-resource`) or the
console. [Resources](resources.md) explains how they work. The `db` folder holds the server
key, the players' profiles, the world and their money; the panel's backups include it, and
keeping it keeps the server key the same.

## Updating

Server builds are numbered (Build 1, 2, ...) and the egg installs release builds. The server
does not replace itself in the panel: leave `sv_autoupdate` off (its default). It tells you in
its log when a newer build is out. To update:

1. Make a backup in the panel, if you want one.
2. Set **Server build** to `latest`, or to the number you want. To go back to an older build,
   enter its number.
3. Stop the server, open **Settings** and press **Reinstall Server**, then start it.

A reinstall puts the new program and the example resources in place and keeps `server.cfg`,
`permissions.cfg`, your resources and `db`. [Updating, builds and channels](updating.md) says
what a build changes and how players' games and servers must match.

## If it does not start

- **`server.cfg has no license_key`**: enter the key in **License key**, and restart.
- **The server's page on the portal says Not reachable**: the UDP port is not open all the
  way to the node. Check the node's firewall and your provider's, then see
  [Troubleshooting](troubleshooting.md).
- **The install fails with `No ROME VI server build`**: **Server build** names a number that
  does not exist; use `latest`.
- **The install cannot download**: the node's machine cannot reach `portal.romevi.net` over
  https.
- **A server.cfg error on start**: the console names the file and line; the setting's name and
  values are in [server.cfg explained](server-cfg.md).
