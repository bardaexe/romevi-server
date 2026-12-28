# The game's own network layer: can ROME VI use it?

Status: research, for the owner. It answers question 14 of [SERVER-AUTHORITY.md](SERVER-AUTHORITY.md)
("study the game's own network layer?"). Nothing was built or changed.

Studied: `game_scarlett_master.exe`, the Xbox Series build the runtime plays (game build 1.0.2.1,
PE timestamp 1794606036, SHA-256 `e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993`,
the build `crates/romevi-natives/data/natives.tsv` was generated from). It lives in the game folder
the launcher's settings name (`game_dir`); it was only read. Addresses below are offsets from the
image base (`0x140000000`), as in [GAME.md](../framework/GAME.md).

## Answer in one paragraph

**No.** This build is the single-player game. Its multiplayer layer is not there to borrow: every
script native that touches entity networking or ownership is a stub that returns a fixed
single-player answer, the native table has none of the network-id, session or network-event
natives an online mode needs, the player manager knows one player (index 0), there are no memory
pools for network objects, sync data or network events, and the Xbox Live services it uses are
the ones a single-player game uses (achievements, presence, privacy, recent players). What is
present is RAGE's low-level network core (a UDP socket layer and its send/receive paths) and the
online-services code, with no game-level replication on top that we could find. The OneSync model
(each game serialises its entities with the engine's own sync trees, the server routes the bytes)
has nothing to route here. ROME VI writes its own synchronisation, as SERVER-AUTHORITY.md assumes,
and uses the parts of the game that exist (entity natives, spawn search, resurrect, events,
population controls) plus hooks on a few engine functions.

## How this was studied, and its limits

- The executable keeps almost no names. RTTI exists only for 209 Microsoft library types; game
  classes have none. About 7,600 strings remain; RAGE's diagnostic messages and channel names are
  replaced by hashes (the log call at `+0x2675A0` takes a channel record and a message hash, and
  keeps only source line numbers).
- The REA tools were tried first. The IDA provider opened the image but timed out on every query
  while it analysed the 120 MB image, and it does not offer naming or comments, so nothing could
  be annotated in a database. The work was done with direct scans of the mapped image (PE parser,
  a disassembler, `.pdata` for function bounds, searches for call, RIP-relative and absolute
  references). The address table at the end is the annotation record.
- Identification therefore rests on facts that survive stripping: native handlers (each identifies
  itself by its hash), constants, pool-size lookups keyed by name hashes, imports, and the
  remaining strings.
- A dormant piece of network code without names cannot be ruled out by name searches alone. Every
  independent test below points the same way, and section 6 explains why even a dormant layer
  would not change the recommendation.

## 1. Is there a working entity replication layer?

No, not one that can be reached or used. The evidence:

### 1.1 The entity networking natives are fixed answers

All natives share one shape (`cmp dword [rcx+10h], 0`; when the argument count is negative the
handler writes its own hash, which is how the framework identifies them). The body takes the
global native lock at `+0xAAD44E0` (`+0x4B40` enter, `+0x4D9DAB0` leave) and does the work. In
these handlers the work is a constant:

```text
NETWORK_HAS_CONTROL_OF_NETWORK_ID  +0x4C14EE0:  lock; *result = 1;    unlock
NETWORK_REQUEST_CONTROL_OF_NETWORK_ID +0x4C152B0: lock;                unlock
_NETWORK_GET_PLAYER_OWNER_OF_NETWORK_ID +0x4C14AC0: lock; *result = 0xFF; unlock
```

The complete list of constant handlers among the 101 natives in the NETWORK namespace (26 of
them), with what they return:

| Native | Returns |
| --- | --- |
| `NETWORK_GET_ENTITY_IS_NETWORKED` | 0 (nothing is networked) |
| `NETWORK_HAS_CONTROL_OF_NETWORK_ID`, `_HAS_CONTROL_OF_REPLICATED_OBJECT` | 1 (the local game controls everything) |
| `_IS_REPLICATED_OBJECT_LOCAL` | 1 |
| `_IS_REPLICATED_OBJECT_REGISTERED`, `_GET_LOCAL_ID_OF_REPLICATED_OBJECT` | 0 |
| `_NETWORK_GET_PLAYER_OWNER_OF_NETWORK_ID`, `_GET_PHYSICAL_ENTITY_OWNER_PLAYER`, `NETWORK_GET_PLAYER_FROM_GAMER_HANDLE` | 255 (no player) |
| `NETWORK_IS_HOST_OF_THIS_SCRIPT` | 1 |
| `NETWORK_IS_SIGNED_ONLINE`, `NETWORK_IS_IN_TUTORIAL_SESSION`, `NETWORK_GET_THIS_SCRIPT_IS_NETWORK_SCRIPT`, `NETWORK_CAN_BAIL`, `NETWORK_CHECK_ACCESS_AND_ALERT_IF_FAIL`, `_NETWORK_GET_GLOBAL_ENTITY_FLAGS`, `_CAN_ACCESS_MULTIPLAYER` | 0 |
| `NETWORK_REQUEST_CONTROL_OF_NETWORK_ID`, `NETWORK_UNREGISTER_NETWORKED_ENTITY`, `SET_NETWORK_ID_EXISTS_ON_ALL_MACHINES`, `_NETWORK_SET_REPLICATED_OBJECT_FLAGS`, `_UNREGISTER_REPLICATED_OBJECT`, `_SET_LOCAL_PED_NETWORK_VISIBLE`, `NETWORK_BAIL`, `NETWORK_HANDLE_FROM_FRIEND`, `REMOVE_ALL_STICKY_BOMBS_FROM_ENTITY` | nothing (no-op) |

Outside that namespace the same pattern covers the other multiplayer-only natives:
`SET_ENTITY_CAN_ONLY_BE_DAMAGED_BY_SCRIPT_PARTICIPANTS`, `_SET_ENTITY_GHOSTED_FOR_TEAM`,
`SET_VEHICLE_DOORS_LOCKED_FOR_PLAYER`, `SET_VEHICLE_DOORS_LOCKED_FOR_ALL_PLAYERS` are no-ops. Of the
6,829 named natives, 109 are constant stubs; a quarter of those are in NETWORK and most of the rest are
multiplayer, debug or other-platform switches (`IS_PROSPERO_VERSION` = 0).

These are the answers single-player code needs: "you own it", "nobody else does", "it is not
networked". `_REGISTER_REPLICATED_OBJECT_ASYNC` (`+0x4C161B0`) is real code, but it only looks up a
per-script table (`+0x4C1CD20`) and returns a local id.

### 1.2 The online script API is absent

The build has 6,889 natives; the table names 6,829 of them, and every native in the NETWORK
handler block (`+0x4C13550` to `+0x4C18100`) is named. The namespace has 101 natives: tunables,
privileges, gamer handles, a spawn-point search, resurrect, time. It has none of the network-id
family (`NETWORK_GET_NETWORK_ID_FROM_ENTITY`, `NET_TO_ENT`...), no sessions, no script host, no
participants, no network events. An online mode's scripts could not be written against this table.

### 1.3 One player

- `NETWORK_IS_PLAYER_ACTIVE` calls `+0x6382F0`, which is `return player == 0`.
- `NETWORK_IS_PLAYER_INDEX_VALID` calls `+0x4C1DD70`, `return player < 32`: the 32-slot limit
  survives as a constant, with nothing behind it.
- `NETWORK_GET_PLAYER_INDEX_FROM_PED` (`+0x4C1DF30`) reads a ped field (`+0x9C`) and maps it
  through `+0x4E52850`: a playable-character index (the build has two protagonists), not a
  network player.
- `PLAYER_ID` returns an object pointer from `+0x18343E0`, not a slot number.

### 1.4 No network object pools

RAGE sizes each pool by name hash: `fwConfigManager::GetSizeOfPool(hash, default)` is `+0x50CEF40`,
called from 1,326 places with 1,172 distinct hashes (for example `+0x1D811A0` passes `0x8DA12117`,
joaat "Peds"). Known RAGE pool names resolve: `Peds`, `Vehicles`, `Object`, `CTask`, `CEvent`,
`CEventNetwork` (the script event queue, which single-player scripts also use), `CWeapon`,
`CTacticalAnalysis`, `CBoatChaseDirector`, `CDefaultCrimeInfo`, `ExplosionType`,
`CPickupPlacement` and 50 more. None of the network ones resolve: no `CNetObjPedBase`,
`CNetObjVehicle`, `CNetObjObject`, `CNetObjPickup`, `CNetObjDoor`, `CNetObjPlayer`, `CNetBlender*`,
`CNetworkDamageTracker`, `CNetworkSyncDataULBase`, `netGameEvent`, and no hit for several
hundred generated variants (`CNetObj`, `netObject`, `CReplicated`, `CSync`, `CClone`... times
ped, vehicle, object, player, event, tree, node...).

### 1.5 Single-player online services

- Xbox Live (statically linked XSAPI): achievements, presence, privacy checks, string
  verification, MultiplayerActivity (recent players). No `XblMultiplayer*` session API, no
  matchmaking.
- Rockstar's services: `{RosEnv}`, `%s-%s.ros.rockstargames.com`, `ros.ticket.renew`,
  `ros-SessionTicket`, entitlement and cloud-file change notifications: sign-in, entitlements,
  cloud saves, telemetry.
- `XNetworkingQueryPreferredLocalUdpMultiplayerPortAsync` is asked for; the GDK asks titles that
  use UDP to ask it, so this says little about multiplayer.

### 1.6 What networking code is present

- A RAGE network core: `+0x41E6680` opens a UDP socket (`socket(AF_INET, SOCK_DGRAM,
  IPPROTO_UDP)`), sets an option and binds the port at `+0x82` of its object, falling back to any
  port; `+0x41E7530` wraps `sendto` and `+0x41E8050` wraps `recvfrom`. Its diagnostic channel
  family (record `+0x6DD5B58`, 24 sub-channels) has about 1,160 log sites, mostly in
  `+0x41C0000`..`+0x4200000`. The callers we traced stay inside that core and the startup and
  update code; we found no game-level user.
- The online-services code (channel family `+0x6CB4B08`, mostly `+0x3D00000`..`+0x3EFFFFF`).
- A third-party socket user at `+0x21588B9`..`+0x2158DE6` (receive timeouts, buffers: an HTTP or
  TLS library) and a developer TCP listener and connector at `+0x28C7320` and `+0x58AAF80`
  (listen backlog 1).

**So the entity types covered are: none.** Players, peds, vehicles, objects, pickups, doors,
projectiles, explosions and fire all exist only in the local game.

## 2. Could it run without the online services?

The question presupposes a layer to run. For completeness, the environment the game sees today:

- The runtime presents one offline local user, signed in, never a guest, with every privilege
  (`romevi-client-artifacts/crates/larp-hle/src/modules/xuser.rs`).
- XNetworking answers as an offline console: the stack is up, nothing is reachable, the UDP
  multiplayer port is a fixed value (`modules/xnetworking.rs`).
- Winsock and WinHTTP are confined to loopback: connects and datagram sends to anything else fail
  with `WSAENETUNREACH`, name lookups other than `localhost` fail, and binds to all interfaces are
  narrowed to loopback (`modules/net.rs`). That is deliberate ("a console without a network
  cable").

The single-player game runs this way today. An online layer, had it been present, would also
have needed what this build lacks entirely: a session, a peer list, player slots and identities,
and a transport. ROME VI would have had to provide all four, and the runtime's loopback rule
would have had to change for the game's own sockets.

## 3. Where would ROME VI take and feed entity bytes?

There are no per-entity bytes: the game never serialises an entity for the network, so there is
nothing to intercept and nothing to feed, and the server has no sync nodes to parse.

What takes their place, all in ROME VI's own code:

- **Reading** what the local game simulates: the framework's per-update hook (`+0x2362D70`) and
  natives (`GET_ENTITY_COORDS`, velocity, health, vehicle state...), or direct reads where a
  native is too slow (the local player pointer `+0xAB56E38` already is one).
- **Applying** what another game simulates: stand-in entities created and moved by natives
  (create, set coordinates and velocity, tasks, health), as SERVER-AUTHORITY.md phase 0 plans.
- **Telemetry**: since ROME VI defines the wire format, the server reads it directly (the
  `motion.rs` frames already carry position, velocity, health, vehicle). That is easier than
  parsing an engine's opaque sync trees would have been.

### The way into and out of a vehicle

A stand-in is seated with natives too, but the server's seat comes long before the game's own way
ends: a game asks for its seat as soon as its player starts getting in, and a seat stays the
player's until their game shows them out. So a player's action flags carry
`BOARDING` (`romevi-session/src/motion.rs`): set on foot while the game says the player is getting
into a vehicle (`IS_PED_GETTING_INTO_A_VEHICLE`), and in a vehicle once they sat in it and the game
no longer has them sitting (`IS_PED_SITTING_IN_ANY_VEHICLE`); a failed read sets nothing
(`romevi-client/src/game/boarding.rs`). A watching game that sees the bit for a player the server
seats sends the stand-in on the game's own way (`TASK_ENTER_VEHICLE` into that seat, or
`TASK_LEAVE_VEHICLE`), only on a copy that stands, for a stand-in near it, alive and not limp,
into a seat that is free or its own, and for a bounded time; whenever one of these fails it puts
the stand-in in the seat at once, as a game without the bit does
(`romevi-client/src/world/vehicles/ways.rs`). It does so only with the developer switch
`ROMEVI_SEAT_WAYS=1`, until it was seen in the game. While the way plays, the stand-in shows none of its
player's body pose (as after a hit), since the game's way moves the body itself. The bit is
cosmetic: the seat stays the server's decision, and a watcher is sent nothing it was not sent
before. Still to see in the game: that the stand-in walks to the right door and sits at about the
time its player does, rear seats, and whether `IN_VEHICLE` (read without the getting-out state)
still holds while the player gets out; if it does not, the way out is never sent and the stand-in
leaves its seat as before.

## 4. Ownership and migration

The game has no ownership: every entity belongs to the local game (`HAS_CONTROL` is always 1,
the owner is always 255, requests for control do nothing). There is no migration to take over.

The server dictates ownership entirely with ROME VI's own mechanism: the simulating game runs the
real entity; every other game holds a copy it does not simulate (no AI, physics driven by the
snapshots, or kinematic), and a hand-over turns a copy into the real one and the old real one into
a copy, with the generation number SERVER-AUTHORITY.md describes. The game's own code will not
fight this, because nothing in it believes another machine owns anything.

## 5. Network events (damage, explosions, fire, control requests)

There are none to see, allow or refuse: no network event manager, no event pool, no control
requests. In this build damage, explosions and fire are direct calls inside the one game.

What exists and is useful:

- The script event system is real and has a pool (`CEventNetwork`, `CEvent`): the EVENT
  natives (`GET_EVENT_DATA`, `_REGISTER_ENTITY_EVENT_HANDLER`, `_UNTRACK_ENTITY_DAMAGE_EVENTS`,
  `_RECORD_VEHICLE_DAMAGE_EVENT`) let ROME VI observe damage in the local game, the raw material
  for hit claims (SERVER-AUTHORITY.md H1).
- To **refuse** an effect (a stand-in's bullet hurting the local player, an explosion a cheater
  creates locally reaching a copy), ROME VI hooks the engine functions themselves: damage
  application, explosion creation, projectile creation, fire start. Because the build is frozen,
  these are found once and hooked by address, the way `larp-game/src/hooks.rs` finds and hooks the
  population density getters. They were not located in this study; finding them is the follow-up
  study in section 7.

## 6. What stops the OneSync route, and the risks of the alternative

What stops it:

- The layer is not in the build (section 1). This is not a gap to fill: there is no session, no
  player manager beyond the local player, no object manager, no sync trees, no events. Building
  the missing pieces around a dormant remnant, if one existed without names, would mean writing a
  multiplayer layer for a foreign engine from disassembly, which is more work and more risk than
  ROME VI's own sync.
- The build is frozen, so a later game update will not add the layer. A future online release of
  the game would be a different executable, which ROME VI does not support.

Risks of the alternative (ROME VI's own sync with engine hooks):

| Risk | Assessment |
| --- | --- |
| Anti-tamper or integrity checks | None observed. The framework already patches three sites (GAME.md) and the runtime hooks many more (population, first person, aim vignette); the game runs with them |
| Checks against the real online backend | Not triggered: the runtime presents an offline, signed-in user, and the game is built to run without Rockstar's or Microsoft's services. Natives that would need them return their offline answers |
| Crashes from a missing session | None from the networking natives: they are constants and safe to call. The framework's native table can still refuse them, since they do nothing useful |
| Engine hooks found by hand | Each hook site needs careful reverse-engineering without names; once found, the frozen build keeps it valid. The framework's practice (check the entry bytes before hooking, refuse any other build) applies |
| Copies colliding and fighting their simulator | Copies must be made non-simulating (frozen physics or kinematic, no AI); this is SERVER-AUTHORITY.md's first in-game study |

## 7. Recommendation

**Use ROME VI's own synchronisation for everything shared**, as SERVER-AUTHORITY.md lays out, and
drop the OneSync-style idea. From the game, use what exists:

| From the game | For |
| --- | --- |
| Entity, ped, vehicle, task and physics natives | Stand-ins for other players, copies of entities another game simulates, applying server orders |
| The per-update hook and direct reads (GAME.md) | Sampling what the local game simulates each frame |
| Population density getters (the hooks in `romevi-game/src/hooks/`) | Empty or reduced streets (P0) without script work |
| `_NETWORK_SPAWN_CONFIG_*`, `_NETWORK_SPAWN_SEARCH_*` (real code, `+0x4C1D100` and neighbours) | Finding safe spawn points for server-ordered respawns |
| `NETWORK_RESURRECT_LOCAL_PLAYER` (handler `+0x4C15360`, worker `+0x4C1DAD0`), `NETWORK_SET_LOCAL_PLAYER_INVINCIBLE_TIME` | Respawn and spawn protection on the server's order |
| `_SET_ENTITY_GHOSTED` (real, `+0x3C13AC0`) | Candidate for the no-contact option (question 13), to be tried |
| Script event natives | Observing local damage to build hit claims |
| Engine functions for damage, explosions, projectiles and fire (to be located) | Making stand-ins harmless, capturing and refusing local effects: the server's gate in place of the network events the game lacks |

Order to build in (no change to SERVER-AUTHORITY.md's phases, one study added):

1. Phase 0 as planned: full motion, stand-ins, clock and weather.
2. **Engine hook study** (replaces the network-layer study): locate, in this build, the functions
   that apply weapon damage to a ped or vehicle, create an explosion, launch a projectile and start
   a fire, and confirm a hook can drop or redirect each. Record them in `romevi-game/src/hooks/` and GAME.md with
   expected entry bytes. This answers SERVER-AUTHORITY.md's open in-game questions (stand-ins
   harmless, damage by order) with hooks instead of per-frame natives.
3. Phase 1 (fight) on those hooks: hit claims from local damage, damage and death as orders.
4. Phase 2 (drive): the registry, copies made non-simulating, hand-over by generation.
5. Phase 3 (explosions, projectiles, fire) through the hooked creators.
6. Phases 4 and 5 as planned.

Question 14 of SERVER-AUTHORITY.md is answered: the study was done, and the layer is not usable.

**ROME VI's own wire, for contrast.** This page is about the game's netcode, which ROME VI does not
use. ROME VI's session (protocol 20, `romevi-session`) carries the server's word to a game as
typed orders: each is a packet (`ToClient::Order`, `romevi-session/src/order/`) in the push
stream's `DATA` frames (`spawn`, `damage`, `explosion`, `world`...), read by the framework and
carried out with the natives and hooks above; the answer to a spawn is the packet `spawned`. None
of it goes through the game's script events.

The join is ROME VI's own too, on the control stream: the game writes `JOIN <version> guest
<name> <key> [ticket] [lease]`; the server answers `JOINED <id> <token>` or `ERROR <word> [text]`.
Since protocol 27, while a resource holds the join (`Player.OnConnecting`), the server writes
`HELD <progress> <message>` lines first (progress in thousandths, or `-` for no bar; the
message percent-escaped to the line's end) when the hold begins, when what it shows changes, and
every 5 s unchanged, which keeps the stream alive and tells the server when the game left. A
refusal is `ERROR refused <text>`, and a kick's text rides the QUIC close reason as `kicked
<text>` (and `ERROR kicked <text>` on a request after it).

## Address list

Offsets from the image base of the build above. "Name" is the name this study gives; the game
ships none.

| Offset | Name | What it is (evidence) |
| --- | --- | --- |
| `+0x4B40` | `ScriptNativeLock_Enter` | Recursive lock enter (thread id in TEB, `lock cmpxchg`); every native handler calls it |
| `+0x4D9DAB0` | `ScriptNativeLock_Leave` | Matching leave; handlers tail-jump to it |
| `+0xAAD44E0` | `g_ScriptNativeLock` | The lock object every handler passes |
| `+0x2675A0` | `diagLogf` | Logger: channel record, level, source line, message hash; strings stripped |
| `+0x9A437A8` | `g_DiagChannelList` | Head of the diagnostic channel records (`{hash, level, parent, link}`, 24 bytes) |
| `+0x6DD5B58` | `chan_NetCore` | Channel family of the RAGE network core (24 sub-channels, about 1,160 log sites) |
| `+0x6CB48A0` | `chan_NetCore_Socket` | Sub-channel used by the UDP socket code |
| `+0x6CB4B08` | `chan_OnlineServices` | Channel family of the online-services code (47 sub-channels) |
| `+0x41E6680` | `netSocket_Bind` | `socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP)`, `setsockopt`, `bind` to port at `+0x82`, fallback to any port |
| `+0x41E7530` | `netSocket_SendTo` | The only game-side `sendto` wrapper of the core |
| `+0x41E8050` | `netSocket_RecvFrom` | The core's `recvfrom` wrapper |
| `+0x41E64E0`, `+0x1DEC210` | `netSocket_Open_callers` | The two callers of the bind |
| `+0x21588B9`, `+0x2158D39` | `thirdparty_sock_recv`, `thirdparty_sock_send` | Third-party library socket code (HTTP/TLS-like), not RAGE net |
| `+0x28C7320`, `+0x58AAF80` | `devTcp_Listen`, `devTcp_Connect` | Small TCP listener (backlog 1) and connector: a developer channel |
| `+0x50CEF40` | `fwConfigManager_GetSizeOfPool` | Pool size by name hash; 1,326 callers, 1,172 hashes, no network pools |
| `+0x1D811A0` | `PedPoolSize_Lookup` | Example: `GetSizeOfPool(0x8DA12117 "Peds", 1)` |
| `+0x4C14A70` | `native_NETWORK_GET_ENTITY_IS_NETWORKED` | Returns 0 |
| `+0x4C14EE0` | `native_NETWORK_HAS_CONTROL_OF_NETWORK_ID` | Returns 1 |
| `+0x4C152B0` | `native_NETWORK_REQUEST_CONTROL_OF_NETWORK_ID` | No-op |
| `+0x4C14AC0` | `native__NETWORK_GET_PLAYER_OWNER_OF_NETWORK_ID` | Returns 255 |
| `+0x3C0BFE0` | `native__GET_PHYSICAL_ENTITY_OWNER_PLAYER` | Returns 255 |
| `+0x4C15EC0` | `native_NETWORK_UNREGISTER_NETWORKED_ENTITY` | No-op |
| `+0x4C16F00` | `native_SET_NETWORK_ID_EXISTS_ON_ALL_MACHINES` | No-op |
| `+0x4C15040` | `native_NETWORK_IS_HOST_OF_THIS_SCRIPT` | Returns 1 |
| `+0x4C15260` | `native_NETWORK_IS_SIGNED_ONLINE` | Returns 0 |
| `+0x4C13E90` | `native__HAS_CONTROL_OF_REPLICATED_OBJECT` | Returns 1 |
| `+0x4C14390` | `native__IS_REPLICATED_OBJECT_LOCAL` | Returns 1 |
| `+0x4C143E0` | `native__IS_REPLICATED_OBJECT_REGISTERED` | Returns 0 |
| `+0x4C161B0` | `native__REGISTER_REPLICATED_OBJECT_ASYNC` | Calls `+0x4C1CD20`: a per-script table lookup returning a local id |
| `+0x4C180E0` | `native__UNREGISTER_REPLICATED_OBJECT` | No-op |
| `+0x3C133D0` | `native_SET_ENTITY_CAN_ONLY_BE_DAMAGED_BY_SCRIPT_PARTICIPANTS` | No-op |
| `+0x4C15140` | `native_NETWORK_IS_PLAYER_ACTIVE` | Calls `+0x6382F0` |
| `+0x6382F0` | `IsPlayerActive_LocalOnly` | `return player == 0` |
| `+0x4C1DD70` | `IsPlayerIndexValid` | `return player < 32` |
| `+0x4C1DF30` | `GetPlayerIndexFromPed` | Ped `+0x9C` mapped by `+0x4E52850`, minus one: a playable-character index |
| `+0x18343E0` | `GetLocalPlayerObject` | What `PLAYER_ID` (`+0x22D3120`) returns: a pointer |
| `+0x4C1DAD0` | `ResurrectLocalPlayer` | Real code behind `NETWORK_RESURRECT_LOCAL_PLAYER`; its only caller is the handler `+0x4C15360` (the address `natives.tsv` gives and the framework calls) |
| `+0x4C1D100` | `SpawnSearchStart` | Real code behind `_NETWORK_SPAWN_SEARCH_START` |
| `+0x3C13AC0` | `native__SET_ENTITY_GHOSTED` | Real: calls `+0x5DAA970` |
| `+0x5F2EF0` | `GetGameTimeForNetwork` | `GET_NETWORK_TIME`'s helper `+0x21469C0` jumps here: the game clock, no network time sync |
