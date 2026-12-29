---
title: Install and run a server
description: Download the server, get a license key, open your ports and start it on Windows or Linux.
audience: owners
order: 2
section: Getting started
---

# Install and run a server

This page takes you from nothing to a server in the launcher's server list. It covers
Windows and Linux. The steps are the same on both; only the commands differ.

To run the server on a hosting panel, see [Pterodactyl](pterodactyl.md) or [AMP](amp.md).
To run it in Docker instead, see [Run it in Docker](docker.md): steps 3, 4 and 6 below
are the same there.

## 1. Download the server

1. Open **Downloads** on the portal: `https://portal.romevi.net/downloads`. You need no account to download;
   to play you need one.
2. Look for **Dedicated server** there.
3. Download the build for your system: Windows or Linux. Server
   builds are numbered: Build 1, Build 2, and so on.
4. Unpack it into a folder of its own, for example `C:\romevi-server` or
   `/home/romevi/server`.

The folder then holds:

| File or folder | What it is |
| --- | --- |
| `romevi-server.exe` (Windows) or `romevi-server` (Linux) | The server program |
| `server.example.toml`, `permissions.example.toml`, `secrets.example.toml`, `mods.example.toml` | Starter configuration |
| `natives/` | The list of the game's natives |
| `resources/[examples]/` | Example resources, not started unless you ask for them |
| `server-mcp`, inside `tools` | A tool that lets an AI assistant drive a development server: see [Driving a dev server from an AI assistant](../developers/ai-dev-server.md) |

The package also holds a few notes for offline reading. These pages say everything you need:
[server.toml](server-toml.md), [Resources](resources.md), [Permissions](permissions.md) and
[The console](console.md).

On Windows, the server needs Microsoft's **Visual C++ Redistributable** (x64): it uses `MSVCP140.dll`,
`VCRUNTIME140.dll` and `VCRUNTIME140_1.dll`. A PC that runs the game has it; on a fresh Windows
Server, install it from Microsoft first. Linux needs nothing more.

On Linux, make the program executable:

```sh
chmod +x romevi-server
```

## 2. Write the starter files

Run `init` once in the server's folder. It writes `server.toml`, `permissions.toml`,
`secrets.toml` and `mods.toml` from the examples, and the resource `resources/spawnmanager`, which puts
players into the world. It never overwrites what is already there.

```powershell
# Windows (PowerShell, in the server's folder)
.\romevi-server.exe init
```

```sh
# Linux
./romevi-server init --directory .
```

You now have a `server.toml` with every setting in it, at its default, grouped by topic and
explained in a comment above each. Secrets have a file of their own, `secrets.toml`, so you can show
`server.toml` to anyone who helps you. The lines that matter first:

```toml
[server]
name = "My ROME VI server"
max_players = 8

[network]
listen = "127.0.0.1:46060"
```

```toml
# secrets.toml
[server]
license_key = ""
```

The new `server.toml` starts one resource, `spawnmanager`: players who join stand in the world, and you change
where and as whom at the top of `resources/spawnmanager/server.lua`
([The resource that spawns players](resources.md#the-resource-that-spawns-players)).

The rest (voice, population, shared streets, resource limits, logging) works as it
is. [server.toml, table by table](server-toml.md) goes through every key.

**Editing the files.** They are TOML: text in quotes, numbers and `true` or `false` without, each
`key = value` below the `[table]` it belongs to. The first line of each file
(`#:schema https://docs.romevi.net/schema/server.json`) tells your editor what the file may hold.
With the **Even Better TOML** extension in Visual Studio Code, or any editor with a TOML language
server, keys complete as you type, hovering one explains it and mistakes are underlined. After a
change, `romevi-server check` says whether the server will take the files.

## 3. Get a license key

Every server needs a license key from the portal. One key runs one server at a time.

1. On the portal, open **Servers** (under Manage). Your email must be confirmed first.
2. Press **New server** and give it a name. Leave **Show in the server list** on if you want
   players to find it.
3. The portal shows the license key **once**. Copy it now.
4. Put it in `secrets.toml`:

```toml
# secrets.toml
[server]
license_key = "romevi_sk_..."
```

Keep this key secret. Anyone who has it can run a server under your name. If it leaks, open
the server on the portal and press **Rotate key**: the old key stops working at once, and a
server still running on it drops off the list until you restart it with the new key.

## 4. Open your port

The example listens on `127.0.0.1`, which only your own PC can reach. To let players in,
listen on every address:

```toml
[network]
listen = "0.0.0.0:46060"
```

Then open **UDP** port 46060 in every firewall on the way: the system's own firewall, your
router (port forwarding, if you host at home) and your hosting provider's firewall. Nothing
listens on TCP, so no TCP port needs to be open.

That one port carries everything: players' games (sign-in, resources, pages, the server's orders,
movement and the shared world), their launchers, voice, and the portal's check that your
server can be reached. All of it is encrypted, and players' games check that they reached
your server and not another (see [The server key](#the-server-key) below).

On Windows, this opens the port in the system's firewall (PowerShell, as administrator):

```powershell
New-NetFirewallRule -DisplayName "ROME VI server" -Direction Inbound -Protocol UDP -LocalPort 46060 -Action Allow
```

On Linux with `ufw`: `sudo ufw allow 46060/udp`.

The port is yours to choose.

**No access to your router?** Three things help without port forwarding
([Reach](server-toml.md#reach) has the details):

- Players on your own PC or home network find the server in their launcher, under
  **On this network**. So do friends in the same virtual network as your PC (Radmin VPN,
  Hamachi, ZeroTier), or they join by address (see below).
- `upnp = true` under `[network]` asks your router to forward the port by itself (UPnP), if the router allows it.
- Even with no port forwarded, most home routers let players in from the server list: the
  portal introduces their game and your server, and your server sends first (hole punching).

**When no port can be opened at all.** Some providers put many homes behind one shared address
(carrier-grade NAT). You can tell by your router's page: its address on the internet starts with
`100.64.` to `100.127.`, or is another than the one a "what is my IP" website shows you. Then
neither forwarding a port nor UPnP helps, and hole punching often fails too. A friend can still join:

1. You and your friend install the same virtual network (Radmin VPN, Hamachi, ZeroTier or
   Tailscale) and join the same network in it.
2. Your server listens on every address: `listen = "0.0.0.0:46060"` under `[network]`.
3. Let the server through your PC's firewall on public networks too, as Windows often counts a
   virtual network as one. The rule above does that.
4. Tell your friend your PC's address **in the virtual network**, which its app shows (such as
   `26.x.x.x` in Radmin VPN or `100.x.x.x` in Tailscale). In the launcher they press
   **Direct connect** beside the server list's search and type it. They need no firewall rule.
5. If your server has no page on the portal, their launcher asks whether they trust it. Send them
   what `romevi-server server-key` shows: it must begin with the fingerprint the launcher shows.

For players you do not know, use a relay instead.

**Hosting at home without an open port, and without showing your address?** Run a relay on a
small machine with a public address: players connect to the relay, your server connects out
to it, and nobody sees your home address. [Hosting behind a relay](relay.md) walks through it.

## 5. Start the server

On Windows, double-click `romevi-server.exe`, or run it from PowerShell:

```powershell
.\romevi-server.exe
```

On Linux:

```sh
./romevi-server
```

The program reads `server.toml` from the folder it runs in, or else from the folder the
program is in. To run another file, name it:

```sh
./romevi-server serve --config test.toml
```

That file's folder then holds `resources` and `db`. The program takes no other
options: every setting is in the files. `--help` lists the program's commands, and
`--version` prints its version.

The server's window becomes its **console**. You see a `romevi ›` prompt, with the log above
it: the portal link, resources starting, players joining. Type `help` to see every command,
or `status` for a summary. See [The console](console.md).

## 6. Check the listing

When the server starts, it opens a **lease** on your license key with the portal and renews
it every 30 seconds with its player count. While it holds the lease, the server appears:

- on the portal, as Online, on your server's own page under **Servers**;
- in the launcher's **Server list**, and on the portal's public server list, if it is listed.

The list shows your server at the public address it connects to the portal from, on its
UDP port. If you host at home behind a router, that is your router's public address, so the
port forwarding from step 4 must be in place.

The portal also checks that players can reach it: right after the server starts, and about
once a minute after, it connects to your server's public address on its UDP port, checks that
the server shows the server key it reported, and asks for its public facts. Only a server
that answers is in the launcher's **Server list** and on the portal's public list; it leaves
the list about three minutes after the portal last reached it. If it cannot reach your server,
your server's page under **Servers** says **Not reachable** and why (`no answer on UDP`,
`timed out`, `identity mismatch`, `private address`, ...). Fix the port (step 4), and the
server is listed within a minute.

### The server key

At its first start the server makes its own **server key** and keeps it in
`db/profiles.redb`. It tells the portal this key each time it starts, the portal lists it with
your server, and every player's game checks it when it connects: a game never joins a server
that cannot prove the key the portal lists. The log shows it at start (`server key 3f9a…`), the
console's `status` shows it, and so does:

```sh
./romevi-server server-key
```

Keep the `db` folder when you move or reinstall the server: with it, the key stays the same.
Without it the server makes a new key; that works too (the portal lists the new one at the
next start), but players who were on the server when it changed join again instead of taking
their seat back.

To play on a server on your own PC without opening ports, the launcher's **Server list** shows
it under **On this PC** (port 46060) while it runs; Join connects to `127.0.0.1`. Once the
server holds its lease it tells the launcher its portal id, so if it is listed on the portal,
**On this PC** shows its logo, name, description and tags from the portal and opens its page,
and your online saves are the same as when you join it from the list.

**What players see is set on the portal, not in `server.toml`.** Open your server on the portal
to set its name in the list, description, tags, country, extra details (such as a Discord
invite), logo and banner. `sv_hostname` only names the server for you: on the console, and on your server's page in the
portal, where only you see it.

### What the portal allows

Everything on the portal is free and the same for everyone: there are no plans to buy. An
account can have **10 servers**, each with its own license key. Player slots are yours to set
with `sv_maxclients`; the portal does not lower them.

## 7. Stop the server

Type `quit` on the console, press **Ctrl+C** twice, **Ctrl+Break** or **Ctrl+D**, or close the
window (its **X**, Alt+F4, or the tab in Windows Terminal). Signing out of Windows and shutting the
PC down stop the server the same way, and on Linux so does closing its terminal or SSH session. The
server stops its resources, saves everything and releases its lease, so the portal shows it offline
at once. The log says why it stopped.

Windows gives a closing window, a sign-out or a shutdown about 5 seconds, then ends the server
whatever it is doing. That is plenty for a normal stop. If your resources take long to stop, or your
database is slow, use `quit`, which waits for the saves.

Players' games are told the server is stopping, and try to get back on for 60 seconds: if the
server is back by then (a quick restart), they join it again by themselves.

If the server crashed without releasing the lease, the next start on the same key waits up to
90 seconds for the old lease to end. See [Troubleshooting](troubleshooting.md#the-license-key-is-in-use).

## Run it as a service on Linux

On a Linux machine, let systemd start the server at boot and restart it after a crash. Run
it as its own user, from its own folder. Save this as `/etc/systemd/system/romevi.service`:

```ini
[Unit]
Description=ROME VI server
After=network-online.target
Wants=network-online.target

[Service]
User=romevi
WorkingDirectory=/home/romevi/server
ExecStart=/home/romevi/server/romevi-server
Restart=on-failure
RestartSec=5
# The server stops its resources and releases its license lease on SIGINT or SIGTERM.
KillSignal=SIGINT
TimeoutStopSec=20

[Install]
WantedBy=multi-user.target
```

The server can keep itself up to date there too: see
[Automatic updates](updating.md#automatic-updates).

Then:

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now romevi
journalctl -u romevi -f      # follow the log
```

Without a terminal, the console reads one command per line from standard input, and prints
the log without colours.

## Give the network room on Linux

The server asks the system for 2 MiB of room for packets waiting to be read and 2 MiB for
packets waiting to be sent. Linux gives no more than its limits, which are about 208 KiB on most
machines, and a busy server with too little room drops packets without a word: players see
others jump about and lag. The start's log says what the server got:

```text
14:02:11  server    UDP buffers: receive 208 KiB, send 208 KiB (asked 2048 KiB)
14:02:11  server    warning: the system gave the UDP socket less room than the 2048 KiB it asked for ...
```

Raise the limits once, as root, and keep them for the next boot:

```sh
sudo sysctl -w net.core.rmem_max=2097152 net.core.wmem_max=2097152
printf 'net.core.rmem_max=2097152\nnet.core.wmem_max=2097152\n' | sudo tee /etc/sysctl.d/90-romevi.conf
```

Then restart the server: the line reads `receive 2048 KiB, send 2048 KiB` and the warning is
gone. In Docker, on Pterodactyl or in an AMP container, set the limits on the machine that runs the containers. A
host that does not let you change them (some shared hosting) still runs the server; it is only
more likely to drop packets when it is full.

## More than one server

Only one process may open a server's account database at a time. To run several servers on
one machine, give each its own folder (its own `server.toml`, `resources` and `db`), its own
ports and its own license key. A player's ROME VI identity is the same on every server; their
characters and money are not.

## Back up

The server makes a backup of its `db` folder and your resources' tables every day, in `backups`:
[Databases and backups](databases-and-backups.md) says how to change that, and how to restore one. Copy
that folder to another PC now and then. Your `resources` folder and your
`.toml` files are yours too: keep copies, that of `secrets.toml` somewhere private.

## Next

- [server.toml, table by table](server-toml.md)
- [Resources](resources.md)
