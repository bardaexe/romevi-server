# Owner-hosted relays

A server's owner can host a relay (`romevi-relay`, crate `crates/romevi-relay`) on a machine
with a public address. Players connect to the relay; the game server connects out to it from
its game socket, so the home needs no open port and its address is never listed or sent to a
player. The relay forwards players' UDP datagrams opaquely in sealed frames beside the QUIC link,
carrying each player's real address; it runs no QUIC for players and holds none of their keys.
The session protocol is unchanged, so one relay build works across protocol versions.

Where the parts are:

- `romevi-quic` (feature `server`): `tunnel/` (the frame, the replay window, the routes),
  `endpoint/tunnel.rs` (the server's side), `endpoint/outer.rs` (the relay's side),
  `Limits::direct` with `endpoint/address.rs::is_local`, `Endpoint::connect_as`,
  `Connection::via`.
- `romevi-relay`: `secret.rs`, `link/` (lines, dial, accept, stats), `flows.rs`, `budget.rs`,
  `quic_look.rs`, `forward.rs`, `config.rs` (relay.cfg), `run.rs`, `log.rs`, the program.
- `romevi-server`: `net/owner_relay.rs` (settings and start rules), `app/owner_relay/` (the
  hub's state and each relay's link thread), `app/reach.rs` (`Hub::reached`, the workers
  skipped behind relays), the portal guard (`portal/client.rs`, `portal/lease.rs`), the
  `relays` console command.
- The portal: migration 0027 (`server_leases.relayed`), `relayed` in the session and `relay` in
  the heartbeat; a relayed server's request address is never stored.

What the implementation settled beyond the plan:

- The link's QUIC connection on the server side uses the game endpoint's transport (5 s idle,
  2 s keep-alive), which is tighter than the relay endpoint's 15 s and 5 s; QUIC takes the
  smaller idle timeout of the two.
- Loopback players pass a tunnel only from a relay that is itself on this PC (its link address
  is loopback): only such a relay can see a player on this PC.
- Behind relays with `sv_relay_direct off`, `sv_upnp on` warns and the router is not asked.
- The relay sweeps idle flows from its players' thread once a second (no thread of its own).
- `ServerOptions` is unchanged; `Server::bind_accounts_with` takes the `Direct` setting.

## 1. The link protocol (version 1)

Independent of `romevi_session::VERSION`.

### 1.1 The secret

- Text form: `romevi_rs_` followed by 43 base64url characters (32 random bytes). Only this
  form is accepted on both sides, so a weak hand-typed secret cannot be set (the relay's
  certificate is derived from it and is public, which would allow guessing offline).
- Derived with HKDF-SHA256 from the 32 bytes (`romevi-relay/src/secret.rs`):

| Value | `info` | Salt |
|---|---|---|
| The relay's Ed25519 seed (`Identity::from_seed`) | `romevi relay identity 1` | none |
| The proof key | `romevi relay proof 1` | none |
| Tunnel key, frames to the server | `romevi relay tunnel 1 to server` | `server_nonce ‖ relay_nonce` |
| Tunnel key, frames to the players | `romevi relay tunnel 1 to players` | `server_nonce ‖ relay_nonce` |

- Never logged, never printed after `init`/`secret`, never sent, held in `Zeroizing`. Not a
  convar: scripts and the console cannot read it (declared and taken out of the variables the
  way `license_key` is, `portal/lease.rs:20`, `config/values.rs:58`).

### 1.2 The handshake

The server dials with `Endpoint::connect_as(relay, Trust::Key(fingerprint of the derived
identity), b"romevi-relay/1")`. A relay with another secret fails TLS (`Reason::Identity`); the
log says "the relay at {address} did not prove the secret: `sv_relay_secret` and relay.cfg's
`relay_secret` must be the same". Then, on one bidirectional stream, lines of at most 512
bytes:

```
server → relay   LINK 1 <server_nonce: 64 hex>
relay  → server  RELAY 1 <relay_nonce: 64 hex> <players' port> <public host:port, or ->
server → relay   PROOF <64 hex: HMAC-SHA256(proof key, "romevi-relay-link-1" ‖ server_nonce ‖ relay_nonce)>
relay  → server  LINKED          or   REFUSED <secret|version>
relay  → server  STATS <flows> <verified> <refused_new> <refused_rate> <bytes_to_server> <bytes_to_players>     every 5 s
```

- The relay is proven by its TLS key (pinned), the server by `PROOF` (compared in constant
  time; `relay_nonce` is fresh, so a recorded proof is useless). No man in the middle: the
  server refuses any other key.
- After `LINKED` both sides install the tunnel keys for the pair (server's socket address as
  the relay sees it, relay's link address). Counters start at 1.
- The link's QUIC config: idle timeout 15 s, keep-alive 5 s, 1 stream, no datagrams, at most 4
  connections at the relay's link endpoint (named constants in `link/mod.rs`).
- Link lost (timeout, close, relay restart): the server closes the tunnel, logs once, and
  redials after 1, 2, 4 ... 30 s, re-resolving the host each time. Players through that relay
  time out as they would on any broken path; their games reconnect as they do today.

### 1.3 The tunnel frame

One UDP datagram between the server's game socket and the relay's link socket:

```
0     1   MARK = 0x06   (QUIC's long-header and fixed bits clear; a knock is 0x05, STUN 0x00/0x01)
1     8   counter, big-endian
9     …   sealed: ChaCha20-Poly1305, the direction's key, nonce = 4 zero bytes ‖ counter, AAD = bytes 0..9
            flags  1   bits 0-1 kind: 0 packet, 1 ping, 2 pong · bit 2 the address is IPv6
                       bit 3 verified (to the players' side only) · any other bit set: dropped
            address 4 or 16, port 2 (big-endian): the player's (zero for ping and pong)
            the QUIC packet exactly as it was on the wire (ping and pong: 8-byte id, then padding)
last  16  tag
```

- Overhead 32 bytes (IPv4 player), 44 (IPv6). The largest inner packet is
  `MAX_UDP_PAYLOAD − overhead` (1440 / 1428); a larger one is dropped by whoever would wrap it
  (it can only be a path-MTU probe, and losing a probe is how discovery learns the limit).
- **Replay:** a sliding window of 1024 counters per direction; older or repeated frames are
  dropped. A relink makes new keys.
- **Accepted from** a registered link address only (the server: its relays; the relay: the
  linked server). The relay follows the server's address when an authentic frame with a newer
  counter comes from a new one (the home IP changed); QUIC migrates the control link itself.
- **The verified bit:** the server sets it on packets of a connection whose handshake finished
  (`Entry::connected`). Stateless answers (Retry, resets) and handshakes in progress go without
  it. It is how the relay tells real players from first packets (2.2).
- **Ping:** at link time the server sends a ping padded so the frame is as large as a
  1200-byte IPv6 player's packet makes it (1244 bytes) and waits for the pong; no pong within
  3 s refuses the link with "the path to the relay does not carry 1244-byte datagrams". Then a
  small ping every 5 s gives the round trip shown by `relays`; three missed pongs mark the
  link down (it is redialled).
- **Addresses the server refuses inside a frame:** unspecified, multicast, broadcast, port 0,
  and loopback (loopback only on a development server, 3.3). They would otherwise get the
  privileges of a local connection.


## 2. Forwarding and limits at the relay

### 2.1 The two directions

- **Player → server** (players' thread): read a datagram; `flows.admit(now, from, bytes)`; when
  admitted and a link is up, seal and send from the link socket
  (`Endpoint::tunnel_send`). No link: dropped and counted.
- **Server → player** (the link endpoint's I/O thread, through the handler given to
  `Endpoint::tunnel_serve`): open the frame; **only when the address has a flow**, send the
  inner packet from the players' socket; the verified bit marks the flow verified. The server
  cannot make the relay send to an address that did not send first, so a leaked secret or a
  broken server cannot turn the relay into a reflector.

### 2.2 The flow table (`flows.rs`, pure, the time is an argument)

A flow is one player socket address. It is **unverified** until a frame for it carries the
verified bit.

| Check | Default | relay.cfg |
|---|---|---|
| First packet of a new flow must look like QUIC version 1 (fixed bit set; a long-header Initial at least 1200 bytes) | fixed | |
| New flows a second, all addresses | 100 | `relay_new_flows_per_second` |
| New flows a second from one IP (IPv6: its /64), burst of twice that | 8 | `relay_new_flows_per_ip` |
| Flows at once from one IP | 32 | `relay_flows_per_ip` |
| Flows at once | 8192 | `relay_max_flows` |
| Packets a second of an unverified flow | 30 | `relay_unverified_packets_per_second` |
| Packets a second of a verified flow, from the player | 2000 | `relay_packets_per_second` |
| Megabits a second to the game server, all flows; `0` no cap | 0 | `relay_to_server_mbit` |

- When the table is full, the oldest unverified flow makes room; verified flows are never
  evicted for a new one. With `relay_to_server_mbit` set, unverified flows are dropped first
  (they may use at most a tenth of the cap).
- A flow ends after 30 s without a packet either way (QUIC's idle timeout is 5 s).
- One join is up to three flows from one IP (the launcher's look, its asset download, the
  game), plus the portal's probe every 50 s: the per-IP defaults leave room for a household.
- A player whose router changes its port mid-session arrives as a new flow with a short
  header: admitted by the same budgets, and verified as soon as the server validated the new
  path.

### 2.3 What this stops, and what it does not

- Junk and non-QUIC floods die at the relay and make no state. Spoofed first packets reach the
  home line at 100 a second at most (about 1 Mbit/s) and get one small Retry each from the
  server (QUIC's address validation, unchanged), so nothing is amplified. Real players keep
  their rate during such a flood; only new joins compete for the new-flow budget.
- The home address is not in the list, not in any packet a player receives, and does not
  answer strangers (3.2).
- **Not stopped:** an attack larger than the relay's own line. The guide says so: rent the
  relay where the provider filters volumetric attacks; the relay keeps the attack off the home
  line and the home address out of sight.
- **Several relays:** `sv_relay` names up to four; the server links to all and accepts players
  through any. The portal is told the first one that is up (the portal), so a dead relay is replaced in
  the list at the next heartbeat. Players on the dead one reconnect through the list.

### 2.4 Latency and cost

- Added delay = the detour (player→relay plus relay→server, less player→server) plus two
  seal/open steps and one extra send (well under a millisecond). No added retransmission or
  queueing: frames are unreliable datagrams and are dropped, never held.
- Packets are at most 32 or 44 bytes smaller than on a direct path; `MAX_DATAGRAM` and voice
  are untouched because the inner 1200-byte packet still fits.
- All traffic passes the relay twice (in and out), streamed assets included: the guide tells
  owners to mind the VPS's traffic allowance.
- The guide's advice: put the relay near the server, or between the server and most players.


## 3. The game server

### 3.1 Settings (server.cfg; all read at start; all off or unset by default)

| Line | Takes | Default | Meaning |
|---|---|---|---|
| `set sv_relay "host:port ..."` | up to 4 link addresses, separated by spaces | unset: no relay | The relays' link ports the server connects out to |
| `set sv_relay_secret "romevi_rs_..."` | the secret `romevi-relay init` made | unset | Shared with relay.cfg's `relay_secret`. Required with `sv_relay` |
| `set sv_relay_direct on\|off` | switch | `off` | Also accept players from the internet on the server's own port. Off: only this PC and the home network connect directly |

Existing names are reused where the thing is the same: `endpoint_add_udp` stays the server's
socket (it must not be a loopback address when a relay is elsewhere: the start is refused with
that text), and in relay.cfg it is the players' address. Nothing else existing fits.

Start rules (`bin/romevi-server/serve.rs`, `development.rs`), each a refusal with its reason:

- `sv_relay` without `sv_relay_secret`, or a secret in another form.
- `development_mode` with a relay that is not on this PC (a development server lets in players
  without accounts: a public relay in front of it would expose that).
- With `sv_relay` set and `sv_relay_direct off`: the STUN and punch workers do not start and
  no `outside_port` is reported; `sv_upnp on` only warns ("not needed behind a relay").

### 3.2 The endpoint (`romevi-quic`, behind its `server` feature except where noted)

| Addition | What |
|---|---|
| `Endpoint::connect_as(server, trust, alpn)` (all builds) | `connect` with another ALPN; `connect` calls it |
| `Limits::direct: Direct` (`All` default, `Local`) | `Local`: a datagram from a source that is not loopback, private, link-local, shared (100.64/10), unique-local IPv6, or a registered link address is dropped before QUIC and before the beside queue. `address.rs::is_local` |
| `Endpoint::direct_peer(address)` | A link address that may always reach QUIC (set before dialling) |
| `tunnel` module: `Keys`, `seal`, `open`, `Window`, `Frame`, `Kind`, `MARK`, overhead constants | The frame of 1.3; pure, no socket |
| `Endpoint::tunnel_open(relay, keys, loopback_players)` / `tunnel_close(relay)` | Server side: frames from `relay` are opened and given to QUIC with the inner address as the source; a route (player address → relay, heard when) is kept; `send_transmit` wraps what goes to a routed address, one frame per segment, with the verified bit from the connection |
| `Endpoint::tunnel_ping(relay, bytes, deadline) -> Duration` | The ping of 1.3 |
| `Endpoint::tunnel_serve(server, keys, handler)` / `tunnel_send(frame)` / `tunnel_stop()` | Relay side: authentic frames go to `handler` on the I/O thread (not queued); `tunnel_send` seals to the server's current address |
| `Connection::via() -> Option<SocketAddr>` | The relay a connection's packets last came through |

Rules inside `State::datagram`, in this order: a `MARK` datagram from a tunnel peer is opened
(bad tag, replay, refused address: dropped and counted); another datagram beside QUIC goes to
the beside queue (subject to `Direct`); a QUIC datagram from an address that has a live route
is dropped (a routed address never arrives directly, so nobody who learns the home address can
cut a player off by spoofing); `Direct::Local` filters the rest. Routes end after 30 s unheard;
at most four times `max_connections`. A tunnelled packet that would block the socket is lost,
as a full socket loses any packet; the blocked-send slot stays for direct packets.

### 3.3 The server's side of the link (`romevi-server`)

- `net/owner_relay.rs`: the settings above and `RelaySettings::read` (as `net/reach.rs`).
  Named `owner_relay` because `net/voice/relay.rs` is the voice fan-out, another thing.
- `app/owner_relay.rs`: `Relays` on the hub (each relay's state: dialling, linked, refused and
  why, the players' address, round trip, the relay's last `STATS`), and one thread per relay
  (`romevi-relay-link`): resolve, `direct_peer`, `romevi_relay::link::dial`, `tunnel_open`,
  ping, read `STATS`, redial on loss. `Relays::primary()`: the first linked relay in
  server.cfg's order whose pings are answered; a change wakes the lease worker.
- The players' address of a relay: `RELAY`'s public `host:port` when relay.cfg names one
  (resolved by the server), else the IP the server dialled with the players' port.
- Log lines (never the secret): linked (`relay {address} linked · players connect to
  {players' address} · {rtt} ms`), lost, refused, and a join's line gains `via {relay}`.
- Console: `relays` (group Server, `When::Console`) lists each relay with state, players'
  address, round trip, flows, verified flows and what the relay refused; `reach`'s line says
  "behind a relay" and whether direct joins are on.
- A development server may link a relay on this PC, and then takes loopback players through
  it (`loopback_players`): this is what the loopback tests and a try-out with `romevi-server
  bot --server 127.0.0.1:<players' port>` use.

### 3.4 What a relayed server still gives away

For the guide, stated plainly: the portal's HTTP layer sees the server's address like any
website does (it stores and lists only the relay's, the portal); every site a resource calls over HTTP
sees it; so does the relay's host. Players and the server list do not.


