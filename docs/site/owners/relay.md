---
title: Hosting behind a relay
description: Host a server at home with no open port and a hidden address, through a small relay you run on a machine with a public address.
audience: owners
order: 5
section: Getting started
---

# Hosting behind a relay

A relay is a small program, `romevi-relay`, that you run on a machine with a public address (a
small rented server, say). Players connect to the relay; your game server connects **out** to
the relay from its own UDP port and keeps that link open. So:

- your home router needs **no forwarded port**, and UPnP can stay off;
- the server list, the players and their games see **the relay's address, never yours**;
- floods and junk aimed at your server hit the relay, which keeps them off your home line.

What a relay is not:

- **Not a ROME VI service.** You host it yourself; nothing of yours passes through ROME VI's
  machines on the way.
- **Not protection beyond its own line.** An attack larger than the relay's connection still
  takes the relay down. Rent the relay from a provider that filters large attacks if you expect
  them; the relay keeps the attack away from your home and your address out of sight.

## How it works

The relay listens on two UDP ports: the **players' port** (46060), where games and launchers
connect as they would to any server, and the **link port** (46070), where your game server
connects. Each player's datagram is wrapped, unchanged, in a sealed frame and sent along the
link; your server unwraps it and answers the player through the same relay. The players' games
still check your server's key end to end: the relay cannot read or change what they say, and it
cannot stand in for your server. Your server still sees each player's real address, so its
limits, bans and logs work as on a direct server: nothing to set for the limit per address
(see [Behind a proxy or DDoS protection](server-toml.md#behind-a-proxy-or-ddos-protection)).

The relay and the server share one **secret**. The relay's identity comes from it (your server
checks it when it connects), and your server proves it holds the secret too, so nobody else can
link a server to your relay or pose as it.

## What you need

- A machine with a public address: any small Linux or Windows machine works. One core and a
  little memory carry several hundred players.
- Two UDP ports open on it (and in the provider's firewall): 46060 and 46070, or the ones you
  choose.
- The `romevi-relay` program, which comes in the server package beside `romevi-server`.

## Step by step

**1. On the relay's machine**, in an empty folder with the program (on Linux, run
`chmod +x romevi-relay` once first):

```sh
./romevi-relay init
```

This writes `relay.toml` with a new secret and prints what your server needs:

```text
Then, in the game server's server.toml, under [network]:

relays = ["<this machine's public address>:46070"]

and in its secrets.toml, under [network]:

relay_secret = "romevi_rs_..."
```

Open UDP 46060 and 46070 in the machine's firewall, then start the relay:

```sh
./romevi-relay
```

Its log says `relay started · players connect to 0.0.0.0:46060 · the game server links to 0.0.0.0:46070`.

**2. On your game server**, write them in `server.toml` (with the relay machine's real
address) and `secrets.toml`, and let the server take players from the relay:

```toml
[network]
listen = "0.0.0.0:46060"
relays = ["203.0.113.5:46070"]
```

```toml
# secrets.toml
[network]
relay_secret = "romevi_rs_..."
```

Forward nothing on your router. Start the server. Its log says
`relay 203.0.113.5:46070 linked · players connect to 203.0.113.5:46060 · 18 ms`, and the
relay's log says `server ... linked`.

**3. Check it.** On the server's console, `relays` shows each relay, where players connect, the
round trip and how many players come through it. `reach` says `behind a relay`. On the portal,
your server's card says **Through your relay at 203.0.113.5:46060**, and the server list shows
that address once the portal reached your server through it.

Players on your home network and on the server's own PC still find and join the server
directly, without the relay.

## Running the relay as a service on Linux

```ini
# /etc/systemd/system/romevi-relay.service
[Unit]
Description=ROME VI relay
After=network-online.target
Wants=network-online.target

[Service]
WorkingDirectory=/opt/romevi-relay
ExecStart=/opt/romevi-relay/romevi-relay
Restart=on-failure
User=romevi
# The relay closes its link cleanly on SIGINT or SIGTERM, so the server says "the relay
# stopped" and links again when it is back.

[Install]
WantedBy=multi-user.target
```

`sudo systemctl enable --now romevi-relay` starts it now and at every boot;
`journalctl -u romevi-relay -f` shows its log.

## relay.toml

Written in TOML like `server.toml`. Change a value and restart the relay. Its first line,
`#:schema https://docs.romevi.net/schema/relay.json`, lets an editor with TOML support complete and
check it. A key the relay does not know, or a wrong value, stops it with the line.

```toml
# relay.toml
[relay]
players = "0.0.0.0:46060"
link = "0.0.0.0:46070"
secret = "romevi_rs_..."

[limits]
flows_per_ip = 64
```

Under `[relay]`:

| Key | Default | What it does |
| --- | --- | --- |
| `players` | `"0.0.0.0:46060"` | Where players connect. Open this UDP port |
| `link` | `"0.0.0.0:46070"` | Where your game server connects. Open this UDP port too |
| `secret` | made by `init` | The secret, the same as `relay_secret` in the server's `secrets.toml`. `romevi-relay secret` prints a new one |
| `public` | not set | The address players are sent to (`"host:port"`), when it is not this machine's own (a front address your provider protects, say) |
| `verbosity` | `"info"` | How much the log shows: `"error"`, `"warn"`, `"info"` or `"debug"` |

Under `[limits]`:

| Key | Default | What it does |
| --- | --- | --- |
| `new_flows_per_second` | 100 | New players' connections a second, from all addresses together. Raise it for a server that many players join at once |
| `new_flows_per_ip` | 8 | New connections a second from one address (an IPv6 /64), with a burst of twice that |
| `flows_per_ip` | 32 | Connections at once from one address. One join takes up to three (the launcher's look, its download, the game), so a household fits; raise it for players behind one shared address (a school, a café) |
| `max_flows` | 8192 | Connections at once in all. When it is full, the oldest connection whose handshake has not finished makes room; players who are in are never pushed out |
| `unverified_packets_per_second` | 30 | Packets a second from a connection whose handshake has not finished |
| `packets_per_second` | 2000 | Packets a second from a player who is in |
| `to_server_mbit` | 0 (no cap) | Megabits a second the relay sends on to your server, all players together. Set it a little below your home connection's download speed to keep a flood from filling your line; connections that are not in yet may use a tenth of it |

A connection counts as **in** once your server finished its handshake: the relay learns it from
the server, so a flood of made-up first packets never gets the full rate. The relay also never
sends anything to an address that did not send to it first.

## Several relays

`relays` takes up to four addresses:

```toml
[network]
relays = ["203.0.113.5:46070", "198.51.100.9:46070"]
```

The server links to every relay and takes players through any of them. The server list shows
the first relay that is up, in this order; when it goes down, the list moves to the next one
at the server's next heartbeat, and players on the dead relay reconnect through the list. Each
relay runs its own `romevi-relay` with the same secret. One relay serves one game server: a
second server needs a second relay process on other ports.

## Latency and where to put the relay

A relay adds the detour: the way from the player to the relay plus the way from the relay to
your server, less the direct way. Sealing and unsealing cost well under a millisecond. Nothing
is held back or sent twice. Put the relay close to your server, or between your server and most
of your players: a relay in the same country as your server adds a few milliseconds.

## Traffic

Everything your players send and receive passes the relay twice (in and out), streamed assets
and resource pages included. Mind your relay machine's monthly traffic allowance: a busy server
with large streamed files moves a lot.

## What still shows your home address

Players and the server list never see it. These still do, as they would for any program you run
at home:

- the ROME VI portal's web layer, as every website you visit does (it stores and lists only the
  relay's address);
- every website a resource on your server calls over HTTP;
- the machine the relay runs on (its provider sees both sides).

## Keeping the secret

Anyone with the secret can link a server to your relay. Keep `relay.toml` and `secrets.toml` to
yourself, and never post the secret in a chat or a screenshot. The server never writes it to
its log, shows it on the console or gives it to resources. If it leaks, run `romevi-relay
secret`, put the new secret in both files and restart both.

## Updating

A relay carries players of any game version, so it does not need replacing with every server
build. When the server says the relay `speaks another link version`, or the patch notes name
the relay, copy `romevi-relay` from the newest server package over the old one and restart it.
The server's own updates (`automatic` under `[updates]`) do not touch the relay.

## Moving from a forwarded port

If players reached your server directly before:

1. Take the port forward off your router, and remove `upnp = true` if you have
   it. Behind a relay the server does not ask the router anyway, and says so.
2. Add `relays` and `relay_secret` and restart.
3. Your home address was public while the port was open, and players who joined then may still
   know it. Behind relays the server drops everything from the internet that does not come
   through a relay, without an answer, so a known address no longer leads anywhere; a new home
   address (many routers get one when restarted) leaves no trace at all.

`relay_direct = true` under `[network]` keeps direct joins from the internet open beside the relays, if you want
both for a while.
