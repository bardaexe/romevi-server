---
title: Host it on AMP
description: Add the ROME VI configuration to AMP, create an instance, enter the license key and keep the server updated.
audience: owners
order: 5
section: Getting started
---

# Host it on AMP

[AMP](https://cubecoders.com/AMP) by CubeCoders is a panel for game servers on your own machine. It runs
games it does not know through its **Generic module**, with a configuration somebody wrote for them.
ROME VI has such a configuration: it installs the server, starts it with the ports AMP gives it, and
hands it the name, the slots and the license key you enter in AMP.

> **This configuration is new, and nobody has tried it in AMP yet.** Its install scripts and the files it
> writes were tested without AMP. Expect that something may need a correction, keep a copy of anything you
> care about, and tell us in the ROME VI community what happened, with the lines from AMP's console.

You need:

- AMP on Windows or on 64-bit Linux (x86-64);
- a license key from the portal (see [Get a license key](install.md#3-get-a-license-key));
- a machine that reaches `https://portal.romevi.net` and `https://raw.githubusercontent.com`;
- on Windows, the
  [Microsoft Visual C++ Redistributable (x64)](https://aka.ms/vs/17/release/vc_redist.x64.exe).

## 1. Add the configuration

1. In AMP, open **Configuration**, then **Instance Deployment**.
2. Under **Configuration Repositories**, press **Add** and enter `bardaexe/romevi-server:amp-templates`.
3. Press **Fetch**, then refresh the page in your browser.
4. **ROME VI Server** is now in the list when you create an instance.

What it sets:

| Part | Value |
| --- | --- |
| Start command | `romevi-server serve --config amp.toml` |
| Ready when the console says | `ready · type help for commands, quit to stop` |
| Stop | A stop signal on Linux, `quit` on Windows. The server stops its resources and gives up its license lease |
| Install | Downloads the build from the portal, checks its checksum, unpacks it |

## 2. Create the instance and install

Create a **ROME VI Server** instance, open it and press **Update**. AMP downloads the server and shows:

```text
Installing ROME VI server build 20
Done. ROME VI server build 20 is installed.
```

A download that does not match the portal's checksum is deleted, and nothing is installed. The first install
also writes `server.toml`, `permissions.toml`, `secrets.toml` and `mods.toml`, and the resource
`resources/spawnmanager`, which puts players into the world. It never overwrites what exists.

## 3. The settings

| Setting in AMP | What it does |
| --- | --- |
| **Server name** | The server's name on its console and on its page in the portal. No `"` and no `\`. What players see in the list is set on the portal |
| **Max players** | Player slots, 1 to 2048 |
| **License key** | The key from the portal's **Servers** page. A server other people join does not start without it |
| **Development server** | Off by default. Only for [trying things out on this machine](#a-development-server) without a key |
| **Open RCON to other machines** | Lets tools on other machines reach the [RCON](rcon.md) port. RCON itself is off until you set its password in `secrets.toml` |
| **Server build** | What **Update** installs: `latest`, or a build number newer than 15 (older builds cannot read the files AMP writes) |
| **Install again at the next update** | **Update** puts the program in place again, also when one is installed |

The two ports are in the instance's network settings: the **Game Port** (UDP) and the **RCON Port** (TCP).
Changes count from the next start.

## The license key is a secret

Enter the key in AMP's **License key** field, not in a file: AMP writes the field over the file at each start,
and an empty field empties the line.

- AMP shows the field masked. It keeps the key with the instance's settings (`GenericModule.kvp` in the
  instance's folder) and writes it into `secrets.toml`. The key is not on the server's command line, and the
  server never writes it to its log.
- Whoever may change the instance's settings or open its files can get at the key. Give those rights only to people
  you would trust with it.
- A backup made by AMP holds `secrets.toml`: keep it as safe as the key.
- If the key leaks, press **Rotate key** on the portal and enter the new one in AMP. The old key stops working
  at once.

## 4. Open the port

Players connect to the **Game Port** over **UDP**: games, launchers, voice and the portal's check all use it.
AMP can make the rule in the machine's own firewall. Your provider's firewall and, at home, the port forwarding
of your router remain for you. The RCON port stays closed unless you use RCON from elsewhere.

## 5. Start it

Press **Start**. The server is ready when the console says:

```text
ready · type help for commands, quit to stop
```

It then appears as **Online** under **Servers** on the portal, and in the launcher's server list once the portal
can reach the port (see [Check the listing](install.md#6-check-the-listing)). Type commands such as `status` or
`help` into AMP's console: [The console](console.md) lists them.

## A development server

**Development server** starts the server without a license key, to try it or your resources on the machine
itself. It is off by default, and **a public server needs a license key**. While it is on:

- the server listens on `127.0.0.1` only, whatever address the instance has. Nobody can join over the internet or
  your home network, also with an open port;
- it lets in players without an account, but only from this machine. Others who have an account on the same machine
  can reach it too;
- it is not in the server list, has no page in the portal's panel and never updates itself;
- it does not start while a license key is entered: empty that field first.

It cannot become an open server without protection by mistake: the server itself refuses to start as a
development server on any address but this machine's own. In a container, "this machine" is the container, so no game
can join there.

## What AMP writes into the server's files

The server's folder is `romevi-server` in the instance's folder.

| File | What AMP writes at each start |
| --- | --- |
| `amp.toml` | The whole file: the name and the slots. The server starts with it, and it includes `server.toml` |
| `amp-public.toml`, `amp-development.toml` | The whole files: the addresses and ports. `amp.toml` includes one of the two |
| `secrets.toml` | The line `license_key = "..."`, nothing else |

What `amp.toml` says wins over `server.toml`. So change the name, the slots, the ports and the RCON address in AMP: the
same settings in `server.toml` count for nothing here, also when you change them in the portal's panel. Everything
else is yours to edit in `server.toml` ([table by table](server-toml.md)).

- Leave the line `license_key = "..."` in `secrets.toml` as it is, without spaces before it or a comment behind it.
- If a resource wants a secret that is called `license_key` too, under `[variables]`, put two spaces before that
  line, so it cannot be taken for the server's.
- To check your files, run `romevi-server check --config amp.toml` in the server's folder.

## Resources and data

Upload a resource into `resources/` with AMP's file manager or SFTP, then add its name to `start` under
`[resources]` in `server.toml`, or start it on the console. [Resources](resources.md) explains how they work.

The `db` folder holds the server's key, the players' profiles and the world. AMP's backups take it, but a copy made
while the server runs may catch a file in the middle of a change. The server makes whole
[backups of its own](databases-and-backups.md) in `backups/`, and AMP's take those along. Or stop the
server before AMP makes one. The folder `updates/` holds only programs and is left out.

## Updating

AMP installs the server once; after that the server updates itself. It looks for a newer build each time it starts, and
only then, so restart it now and then: a scheduled restart in AMP at a quiet hour does it. See
[Automatic updates](updating.md#automatic-updates).

**Update** in AMP then only says that the server is installed. To put a build in place by hand, stop the server, set
**Server build**, turn on **Install again at the next update**, press **Update**, and turn it off again. Your
`.toml` files, your resources and `db` stay. An older build can install a newer one again when it starts.

## AMP and the portal's panel

With a license key the server runs as two processes: a small one that AMP started, and the server itself. The
first one puts new builds in place and starts the server again after a crash, and AMP notices nothing of it.

- Stop and start the server in AMP. After **Stop** in the [portal's panel](panel.md), or after more than 5 crashes in
  10 minutes, AMP goes on showing the server as running, because the first process still is.
- **Start** in the portal's panel brings it back, and so does a restart in AMP. On Windows that takes up to 30 seconds,
  until AMP ends the waiting process.
- If only AMP is to stop and start the server, take `"power"` out of `rights` under `[portal_control]` in
  `server.toml`.

## In a container

On Linux, AMP can run the instance in a container (Podman or Docker).

- For RCON from outside the container, turn on **Open RCON to other machines**.
- If players past a certain number cannot join and the console says `could not start a stream's thread`, the
  container's process limit is too low: raise it to at least five for each slot and some room.
- Linux often gives a busy server too little network room; the limits are set on the machine itself:
  [Give the network room on Linux](install.md#give-the-network-room-on-linux).

## If it does not start

- **`there is no license key`**: enter the key in **License key**, and start again.
- **`a development server runs without a license`**: turn **Development server** off, or empty the key.
- **`amp.toml` is named with a line and column**: the server's name holds a `"` or a `\`.
- **`problems in the configuration`**: the console names each file, line and column.
- **The install says `The portal could not be reached`**: the machine cannot reach `portal.romevi.net` over https.
- **The install says that a build is `too old for AMP`**: set **Server build** to `latest`.
- **The install says that `Nothing here can unpack a zip file`** (Linux): install `unzip` and press **Update** again.
- **Windows says that `MSVCP140.dll` or `VCRUNTIME140.dll` is missing**: install the Visual C++ Redistributable from the
  top of this page, then press **Update** again.
- **The server's page on the portal says Not reachable**: the UDP port is not open all the way to the machine. See
  [Troubleshooting](troubleshooting.md).
