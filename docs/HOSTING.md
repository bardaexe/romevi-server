# Hosting a ROME VI server

ROME VI is a multiplayer mod with one mode, free roam: players join a server,
up to its player limit, and go around the map using the resources the server
owner adds. Each server owns a separate world and player database. Server Lua
runs on the host. Only files declared
as client/shared scripts or client assets are downloaded by joining players;
server scripts and databases are excluded. Client cache entries are checked
against server-provided content hashes.

## Start a host

Download the server for your system (Windows or Linux) from the Downloads page of the
ROME VI portal (https://portal.romevi.net/downloads) and unpack it. On Linux, run
`chmod +x romevi-server`. New versions appear there; to update, stop the server, replace
the `romevi-server` program with the new one and start it again (your `server.cfg`,
resources and databases stay as they are).
Run `romevi-server init --directory .` (Windows: `./romevi-server.exe init`).
Existing `server.cfg` and `permissions.cfg` files are preserved.
Create a server on the portal (Servers > New server) and put its license key in
`server.cfg` (`set license_key "romevi_sk_..."`): a server does not start without
one. Then start `romevi-server` (Windows: open `romevi-server.exe`). It reads
`server.cfg` from the folder it runs in, or else from next to the program;
`romevi-server serve --config <file>` runs another.

The example binds loopback until the owner changes `endpoint_add_tcp` and
`endpoint_add_udp`. Open both configured ports on the host and provider firewall.
Online access always requires a ROME VI portal account and a live launcher
session. No shared password is needed.
Players sign in on the portal (its own OAuth 2.0 server); the launcher then asks
the portal for a one-minute join ticket for this server, signed by the portal and
naming this server's sign-in key, and the server checks it against the portal's
published keys (`/api/v1/oauth/jwks`). The server never sees a password or a
token that works on the portal, and a ticket for another server is refused. The
keys are fetched on start and kept in the account database, so the server still
signs players in if it restarts while the portal is down. Players come from
`https://portal.romevi.net`.
`romevi-server auth-key` prints the sign-in key (the
launcher also reads it from the server); run it while the service is stopped.

Account registration never grants administrator privileges.

Only one process may open an account database at a time. To run more than one
server, give each its own folder (its own `server.cfg`, `resources` and `db`) and
endpoint; each signs players
in through the portal, and a player's profile id is the same on each.

`sv_maxclients` sets the player limit (2 to 128 in this build, 8 when not set; the
license's plan may allow fewer). What more players cost is measured under
[Shared streets](#shared-streets); every setting is listed under [Settings](#settings).

## What the server does and what resources do

The server has no gamemode or framework built in: chat, characters, jobs, money and
spawn points are all resources. It gives them these:

- **Free roam.** The game's own story never runs on a server. Once a player is in
  control, their game ends every game script but ROME VI's, and keeps doing so; only
  then does it tell the server, and only then does the server put the player in its
  world (others see them, resources can spawn them). A game that has not reached free
  roam within 5 minutes of joining is removed and its slot freed (the console logs it).

- **Spawning.** Players are hidden until a resource spawns them:
  `SpawnPlayer(source, x, y, z, heading)` (heading in radians). The server orders the
  player's game to put the player there; the game does, and confirms with the spawn's
  one-time token. Only then is the player shown, and resources get
  `romevi:playerSpawned`. A wrong, old or reused token is refused; reconnecting needs a
  new spawn. `DespawnPlayer(source)` hides the player again.
- **Permissions.** FiveM's ACEs and principals: see [Permissions](#permissions-aces-and-principals).
  The server's owner (the portal account holding the license) is always in `group.admin`,
  which may run every command; `permissions.cfg` adds others with
  `add_principal identifier.account:<portal account id> group.admin`.
  `IsPlayerAdmin(source)` tells resources whether a player is in `group.admin`.
- **Commands.** The server's own commands (`kick`, `ban`, `stop`...) and the ones
  resources register run from the console, and for players through a resource: there is
  no built-in chat. A chat resource's page sends what the player typed to its server
  script, which runs it as that player with `ExecuteCommand(line, player)`. See
  [Commands of your own](#commands-of-your-own).
- **Variables.** `GetConvar(name, default)` and `GetConvarInt(name, default)` read
  `set name "value"` lines from server.cfg and the console's `set`.
- **Teleports.** `SetEntityCoords(source, x, y, z)` moves a player: the server orders
  their game to, and it does.
- **Other players.** Each game sends its player's state 20 times a second (place,
  movement, model, vehicle and seat, weapon, health, aim) and is sent the players within
  250 m, as compact binary deltas. Each player near you appears in your game as a
  stand-in that the game cannot hurt or push around on its own.
- **Vehicles.** Vehicles are shared: everyone sees the same car in the same place, its
  driver's game drives it, and the server decides who sits where. Resources create, delete,
  lock and move them, and may refuse a seat or a car. See [Vehicles](#vehicles).
- **The world.** Every game follows the server's clock and weather, has no police, and
  has as many people and cars in the streets as you set:
  `set population_crowd 0.5` and `set population_traffic 0.5` (0 to 1.5; 1, the
  default, is the game's own density). On your server these replace each player's own
  density setting. A change reaches every game within a few seconds. The streets are
  shared: every player sees the same pedestrians and traffic ([Shared streets](#shared-streets)).
- **Telemetry.** Each player's game records what they do (positions, actions, shots, the
  server's orders) and sends it straight to the ROME VI portal, where it is kept 90 days
  for future anti-cheat work; it never passes through your server and you cannot read it.
  `set telemetry off` turns it off on your server, and each player can turn it off for
  themselves in their launcher; it needs both.
- **Pages (NUI).** A resource's HTML page is drawn over each player's game, and its
  server script talks to it: `SendNUIMessage(player, data)`,
  `SetNuiFocus(player, hasFocus, hasCursor)`, `RegisterNUICallback(name, handler)`.
  See [Pages over the game (NUI)](#pages-over-the-game-nui).
- **Game natives.** A server script runs any of the game's script natives in a player's
  game: `InvokeNative(player, 'SET_ENTITY_HEADING', ped, 90.0)`. See
  [Game natives](#game-natives).
- **In-game functions.** Lua the server script writes and runs in a player's game, frame
  by frame, for what must happen there (a HUD, a marker, a key):
  `local Hud = InGameFunction(function(...) ... end)`, then `Hud:run(player, ...)`. See
  [In-game functions](#in-game-functions).
- **Discord.** The `SetRichPresence` family sets what a player's Discord profile shows
  while they play here. See [Discord Rich Presence](#discord-rich-presence).

Event names starting `romevi:` belong to the server.

### Fights between players

The server is the referee. A player's game reports each shot or blow with what it hit; the
server judges the hit against where the target was when the shooter saw it, looking back at
most `hit_rewind_ms` (200 by default, at most 1000), so a shooter on a slow connection is not
punished for it within that limit. It takes the damage from its weapon table, applies your
rules, lowers the health it keeps and orders every game concerned to show it. At zero the
player is dead until a resource spawns them again (`SpawnPlayer`). A game never names an amount,
and a stand-in cannot be hurt in the game that shows it.

```cfg
set hit_rewind_ms 200
```

The weapon table gives each hit points of a 100-point health bar (scaled to the victim's own
maximum): unarmed 8, melee 20, pistol 25, revolver 45, SMG 18, shotgun 60, assault rifle 25,
tactical rifle 30, sniper 90, machine gun 22, launcher 100, thrown 50, special 30, and 20 for a
weapon it does not know. Fists and melee weapons reach 3.5 m.

What resources set, from a server script:

| Function | Does |
|---|---|
| `SetWeaponDamage(weapon, points)` | A weapon's damage in points of 100 (0 to 1000); `nil` goes back to the table. `weapon` is its key or its `WEAPONSPEC_` name |
| `SetFriendlyFire(enabled)` | Whether players on the same team hurt each other (on by default) |
| `SetPlayerTeam(player, team)` | A player's team (a name); `nil` for none |
| `AddSafeZone(name, x, y, z, radius)` | A circle on the ground (any height) where no one is hurt by a player and no one hurts one |
| `RemoveSafeZone(name)` | Removes it |
| `GetPlayerHealth(player)` | The health the server keeps, in the game's units |
| `SetPlayerHealth(player, health)` | Sets it (the game's units, at most the player's maximum), at once and past the regeneration limit; ordered to the games as damage is. At 0 the player dies (nobody's kill, `romevi:playerDied` follows); a dead player is refused (`SpawnPlayer` brings them back). There is no armour for players yet |

A rule belongs to the resource that set it last, and goes back to the default when that resource
stops (a weapon's damage to the table, friendly fire on, its teams and zones removed); rules its
`onResourceStop` handler sets are not taken.

And what they hear, with `source` the player hurt:

| Event | Data |
|---|---|
| `romevi:playerDamaged` | `{attacker, weapon, damage, health, bone}` |
| `romevi:playerDied` | `{killer, weapon}`; `killer` is `nil` when the player's own world killed them (a fall, drowning), or the last player who hit them in the 10 seconds before |

`examples/resources/[examples]/arena` is a team deathmatch on these: two teams, a safe zone at
each spawn, friendly fire off, a stronger revolver, and respawns five seconds after a death.

The checks are sanity, not anti-cheat: the hit point must be near the target then, the shot's
ray must pass near it and leave near the shooter, a blow must land within reach, and no game
may shoot more than 30 times a second. Walls are not checked.

**Game hooks.** A game reports its player's hits, and the explosions, launches and fires that
start in it, only with its engine hooks on (the launcher sets `ROMEVI_GAME_HOOKS=1`; they are
off by default while they are tried in the game). Each game tells the server whether its hooks
are on.

- **Hooks on:** the game reports what its player hit and what went off there; a stand-in cannot
  be hurt in the game that shows it, nor hurt anyone there; a copy of a shared vehicle takes no
  damage there; and the game withholds the explosion and fire damage it would do its own
  player, whose harm from them is the server's orders.
- **Hooks off:** the game reports nothing, so its player hurts no other player and what goes off
  in its world stays there. Its player is still hurt by the hits and explosions other games
  report (the server's orders), and by their own world: falls, drowning, and fire, which the
  game burns them with itself, so the server adds no burn damage for them. Explosions the
  server orders there are shown without damage; the server's damage is their harm.

### Vehicles

Vehicles are shared. The server keeps each one: an id (from 1048576, so never a player's), its
model, where it is and how it is, who sits in which seat, and which player's game simulates it.
The driver's game simulates it and the others show a copy that follows it; once the driver gets
out, their game keeps it until they are 200 m away or gone, then the nearest player within
150 m takes it, or nobody and it rests where it is. Each game hears of the vehicles within
250 m of its player, and a vehicle at rest costs nothing on the network.

A vehicle comes into the world two ways: a resource creates it (`CreateVehicle`), or a player
drives off in a car from the streets and their game proposes it, which the server accepts
unless a resource refuses (a player brings in at most 4 at a time; the server keeps at most
4096). A seat is asked for by the player's game and given by the server: it must be free, the
doors unlocked, the player within 10 m, and no resource may refuse it. Collisions are the
game's: shared cars crash into each other and into players. `_SET_ENTITY_GHOSTED` turns that
off for one vehicle (see below).

A vehicle's health, and whether it is a wreck, are its simulating game's word: that game's
physics damages it, and its reports carry the result. When it explodes there, that game
reports the explosion (see below) and the vehicle is a wreck for every game (a game without
hooks keeps showing its copy whole); the server computes no damage to vehicles itself. The other
games' copies cannot be hurt there (they are invincible, and with the hooks on the hooks keep
damage and fire off them too), but still crash into what they meet.

A vehicle nobody sits in, with no player within 300 m, is abandoned; after
`vehicle_abandon_seconds` (600 by default, `0` never) it leaves the world.
`SetEntityOrphanMode` changes that per vehicle: `0` as just said (the default), `1` also when
the player who brought it in leaves the server, `2` never (until a resource deletes it). The
server keeps no vehicle across a restart: keeping them is the resources' business (the
example below saves its parked cars in its own storage). A server-side save is not built.

```cfg
set vehicle_abandon_seconds 600
```

What resources call, from a server script. A vehicle is its id; a player's ped is the player's
id (`GetPlayerPed(source)` is `source`), so `GetEntityCoords` and `SetEntityCoords` take either:

| Function | Does |
|---|---|
| `CreateVehicle(model, x, y, z, heading)` | Brings a vehicle into the world at rest; returns its id. `model` is the model's name (`'airbus'`) or its 64-bit model key (`GetModelKey(name)`, what `romevi:entityCreated` reports for cars players bring in), never `GetHashKey` of the name; an error when the server is full or the state is not one |
| `DeleteEntity(vehicle)` | Takes it out of the world; whoever sat in it is out. `false` if there was none |
| `DoesEntityExist(id)` | Whether the vehicle (or player) exists |
| `GetAllVehicles()` | Every vehicle's id |
| `GetEntityType(id)` | `2` a vehicle, `1` a player, `0` nothing |
| `GetEntityModel(vehicle)` | Its 64-bit model key (`== GetModelKey('airbus')`), as every event's `model` gives it |
| `GetEntityCoords(id)`, `SetEntityCoords(id, x, y, z)` | Where it is, as a `vector3`; moving a vehicle puts it there in every game, its driver's included |
| `GetEntityHeading`, `SetEntityHeading(vehicle, degrees)` | Its heading |
| `GetEntityVelocity`, `SetEntityVelocity(vehicle, x, y, z)`, `GetEntitySpeed` | Its velocity in metres a second |
| `GetVehicleEngineHealth`, `SetVehicleEngineHealth` | Engine health, -4000 to 1000 |
| `GetVehicleBodyHealth`, `SetVehicleBodyHealth` | Body health, 0 to 1000 |
| `GetIsVehicleEngineRunning`, `SetVehicleEngineOn(vehicle, on)` | Its engine |
| `WreckVehicle(vehicle)`, `IsVehicleDestroyed(vehicle)` | Wrecks it (no health left, engine off); resources hear `romevi:vehicleDestroyed` |
| `SetVehicleDoorsLocked(vehicle, status)`, `GetVehicleDoorLockStatus` | `2` locked, `1` (or `0`) unlocked. A locked vehicle's seats are refused to anyone outside it |
| `GetPedInVehicleSeat(vehicle, seat)` | The player in that seat (`-1` the driver's, `0` up the passengers'), or `0` |
| `GetVehiclePedIsIn(player)`, `GetPedVehicleSeat(player)` | The vehicle the player sits in (`0` none), and the seat |
| `SetPedIntoVehicle(player, vehicle, seat)` | Seats the player there (whoever had the seat is put out); their game does it |
| `TaskLeaveVehicle(player, vehicle)` | Takes them out; their game does it |
| `NetworkGetEntityOwner(vehicle)` | The player whose game simulates it, or `-1` |
| `GetEntityCreator(vehicle)` | The player who brought it in, or the name of the resource that created it (`nil` for one of the [shared streets](#shared-streets)' own) |
| `GetEntityPopulationType(entity)` | FiveM's numbers: `5` one of the streets' own, `7` made on purpose (by a resource or brought in by a player), `0` no such entity |
| `SetEntityOrphanMode(vehicle, mode)` | `0`, `1` or `2`, as above |

Every change a resource makes is the server's word: the simulating game takes it up, and
reports it had before the change are dropped.

What resources hear. `CancelEvent()` in a handler refuses the first two; the player's game is
told why:

| Event | `source` | Data |
|---|---|---|
| `romevi:vehicleProposed` | the player | `{model, position, heading}`: a car from the streets their game wants to share |
| `romevi:enteringVehicle` | the player | `{vehicle, seat}`: they ask for that seat |
| `romevi:entityCreated` | the player who brought it in, or `0` | `{entity, kind, model, creator}` |
| `romevi:enteredVehicle` | the player | `{vehicle, seat, from}`; `from` the seat they moved from in the same vehicle, if any |
| `romevi:leftVehicle` | the player | `{vehicle, seat}` |
| `romevi:entitySimulatorChanged` | the new simulator, or `0` | `{entity, simulator, previous, generation}` |
| `romevi:vehicleDestroyed` | `0` | `{vehicle}` |
| `romevi:entityRemoved` | `0` | `{entity, reason}`: `deleted`, `abandoned` or `owner-left` |

A native call may name a vehicle by its id, and each game runs it on its own copy of that
vehicle (a game that has no copy, because the vehicle is far from its player, refuses the call).
Ghosting is one native in every game:

```lua
InvokeNative(-1, '_SET_ENTITY_GHOSTED', vehicle, true)
```

A game that comes near the vehicle later makes its copy then; call it again for it.
`examples/resources/[examples]/valet` does: `/park` keeps a car across restarts in the
resource's storage, `/lock` locks it to its owner (a refused `romevi:enteringVehicle`),
`/ghost` ghosts it, and no cars may be brought in near the spawn (a refused
`romevi:vehicleProposed`).

### Explosions, projectiles and fire

The server decides these too. The game where something explodes (a grenade, a rocket, a car, a
gas pump, a legacy client script), where a player launches a rocket or throws a grenade, or
where a fire starts, reports it. The server checks it (the player is in the world, the place is
near them, a detonation is no farther from its launch than the projectile could fly, at most 20
reports a second), applies your rules, and orders every other game in range to show it:
explosions within 400 m, launches to the games near the projectile's path (which fly a copy),
fires within 250 m. Each game spreads its own fire. Only games with their hooks on report
(see [Fights between players](#fights-between-players)).

**Damage is the server's, from distance.** Each explosion type has a damage at its centre (in
points of a 100-point bar, scaled to the victim's maximum), done in full within an inner radius
and falling to nothing at its outer radius: a grenade 100 within 2 m and nothing past 8, a
rocket 100 within 3 m and nothing past 10, a car 80 within 2.5 m and nothing past 9, a molotov
15 within 1 m and nothing past 4; smoke, flares and extinguishers none. A type the table does
not know does 50 within 2 m and nothing past 8. Distances are judged where each player was when
the reporting game saw the explosion (within `hit_rewind_ms`), and walls do not count: a
player behind cover near a blast is still hurt. A fire is kept 20 s; a player who comes within
3.5 m of one catches fire and burns for 6 s, 12 points a second. A player's game also says when
they start and stop burning, which covers fire that spread in their game and the server never
saw: they burn, blamed on nobody, while it lasts (a burn of the server's own still runs its
6 s). A player whose game runs without hooks takes no burn damage from the server: their game
burns them itself. The player whose grenade, rocket or fire it was is blamed for the damage;
nobody is for a car or gas pump going off by itself. Safe zones protect the players in them from all of it, and with friendly fire off
teammates spare each other (a player's own grenade still hurts them). The damage goes out as
the same orders and events as a hit, with `cause` `explosion` or `fire`.

The types are numbered as the previous game's `explosionType` (0 grenade, 1 grenade launcher, 2
sticky bomb, 3 molotov, 4 rocket, 5 tank shell, 7 car, 9 petrol pump, 21 tear gas, 23 gas
canister, ...): this build's own list has not been checked yet.

What resources set and do, from a server script:

| Function | Does |
|---|---|
| `SetExplosionAllowed(type, allowed)` | An explosion type allowed or not; `'all'` for every type (and forgets each type's own setting) |
| `SetExplosionDamage(type, points, radius)` | A type's damage at the centre (0 to 1000 points) and the radius it reaches (0.5 to 100 m, `nil` keeps the table's); `nil` points goes back to the table |
| `SetProjectileAllowed(weapon, allowed)` | A launcher or thrown weapon (its key or `WEAPONSPEC_` name, or `'all'`) allowed or not |
| `SetFireAllowed(allowed)` | Fires players' games start, and their word that their player burns |
| `AddNoBlastZone(name, x, y, z, radius)` | A circle on the ground (any height) where no explosion, launch or fire is taken |
| `RemoveNoBlastZone(name)` | Removes it |
| `AddExplosion(x, y, z, type[, scale[, owner]])` | An explosion of the server's (scale 0 to 4, 1 by default), shown in every game in range and hurting as any other; `owner` is the player blamed |
| `StartFire(x, y, z[, owner])` | A fire on the ground |
| `SetPlayerOnFire(player[, owner])` | Sets a player alight |

As for fights, a rule belongs to the resource that set it last and goes back to the default when
that resource stops; an explosion or fire it ordered stays.

A report that is refused is shown only in the game that made it, and hurts no player. What
resources hear, with `source` the player whose game reported it (0 for the server's own):

| Event | Data |
|---|---|
| `romevi:explosion` | `{type, x, y, z, scale, owner, weapon, projectile, vehicle}`; `owner` the player blamed or `nil`; `projectile` true when it was a launch's detonation |
| `romevi:projectile` | `{id, weapon, x, y, z, vx, vy, vz}`: the launch, its place and velocity |
| `romevi:fire` | `{x, y, z, owner, player, vehicle, weapon}`; `player` the player set alight, or `nil` for a fire on the ground |

`romevi:playerDamaged` carries `cause` (`explosion` or `fire`; absent for a hit), and its
`attacker` is `nil` when nobody is blamed. The arena example keeps its spawns free of all of
it, weakens grenades, forbids tear gas, and drops a rocket in the middle every two minutes.

A report may name a shared vehicle: only the game that simulates it may report its explosion or
its fire (others are refused). Its explosion makes it a wreck, and resources hear
`romevi:vehicleDestroyed` as for `WreckVehicle`; `romevi:explosion` and `romevi:fire` carry its
id as `vehicle`. A vehicle that is wrecked in its simulating game without a reported explosion
(its game's reports show it wrecked) raises `romevi:vehicleDestroyed` too.

**Which games and servers talk.** A game and a server talk only when both speak the same
protocol: this server speaks protocol 15 (players' state and shared vehicles, peds and objects
as binary views, `romevi:world` schema 2, fights, explosions, projectiles and fire). Protocols 12, 13 and 14
never shipped; a game of protocol 14 or older is refused at the join with `ERROR version`, and
so is a newer one.

### Peds and objects

Resources create peds (NPCs) and objects (props, doors, pickups) on the server, and every player
shares them: they live in the same registry as vehicles, with ids from 1048576, a simulating
game, generations and removal. The streets' own pedestrians and cars are shared too, but they
come from the players' games, not from resources ("Shared streets" below).

**Peds.** The game of the nearest player within 150 m simulates a ped and keeps it until that
player is 80 m away; a ped in a vehicle goes with the vehicle's game. That game moves it, runs
the task its resource gave, and reports where it is, its health and its death; the other games
show a copy that cannot be hurt there. Each game hears of the peds within 200 m (objects within
150 m, vehicles 250 m); when more change than one view can carry, each kind keeps its share
(vehicles 40 %, peds 35 %, objects 25 %).

The server keeps a ped's health (its simulating game's reports can only lower it). A player's
hit on a ped, and a ped's hit on a player or another shared ped (claimed by the game that
simulates the ped), are judged as hits between players are (see
[Fights between players](#fights-between-players)), against where the ped was: the weapon
table's points of a 100-point bar, scaled to the ped's maximum health. Safe zones, friendly fire
and the shot rate apply; an invincible ped refuses every hit (code 10). Its death, by a hit, in
its own game (a fall, a fight between peds) or by `SetEntityHealth(ped, 0)`, is told to
resources. A dead ped lies there for `ped_dead_remove_seconds` (60 by default, `0` for ever),
then leaves the world (`romevi:entityRemoved` with reason `dead`); a resource keeps one with
`SetEntityOrphanMode(ped, 2)`. A ped's own game decides how it fights
(aim, cover, when to shoot); the server decides what its hits do.

**Objects.** A prop is physical (the nearest game simulates it) or frozen
(`FreezeEntityPosition`; nobody simulates it). Doors work as FiveM's door system: a resource
adds a door of the map with a hash of its own choosing, the door's model and where it is
(`AddDoorToSystem(hash, model, x, y, z)`), and names it by that hash from then on; the server
keeps whether it is locked and every game near it applies that. A
pickup is an object a player takes by walking to it: their game claims it, the server checks
they are in the world, alive and within 3 m, puts it to the resources (`romevi:pickingUp`,
refused with `CancelEvent()`), and the first player it accepts has it. It is hidden for everyone
and comes back after its respawn time, or leaves the world without one. What a pickup gives is
the resource's to decide (`romevi:pickupCollected`).

**Limits.** A resource has at most `resource_entity_limit` entities (vehicles, peds and objects;
1024 by default) and `resource_ped_limit` peds (128) at once; the server at most 4096 in all.
Peds and objects stay until a resource deletes them (`SetEntityOrphanMode` works on them as on
vehicles). When a resource stops, everything it made leaves the world, its vehicles too, except
what it keeps by its orphan mode: an entity it set to `2` with `SetEntityOrphanMode` stays
(until another resource deletes it).

```cfg
set resource_entity_limit 1024
set resource_ped_limit 128
set ped_dead_remove_seconds 60
```

| Function | Does |
|---|---|
| `CreatePed(type, model, x, y, z, heading)` | A ped with all its health; its id (`type`, `isNetwork` and the rest are ignored). `model` here and in `CreatePedInsideVehicle`, `CreateObject`, `AddDoorToSystem` and `CreatePickup` is the model's name or its 64-bit key (`GetModelKey(name)`), never `GetHashKey` of the name |
| `CreatePedInsideVehicle(vehicle, type, model, seat)` | A ped seated in a shared vehicle |
| `GetAllPeds()` / `GetAllObjects()` | The ids of every shared ped / object |
| `GetEntityType(entity)` | 1 a ped, 2 a vehicle, 3 an object |
| `GetEntityHealth(entity)` / `SetEntityHealth(ped, health)` | A ped's health (a player's for a player's id); setting it is the server's word, 0 kills (nobody's kill), above 0 brings a dead ped back |
| `GetEntityMaxHealth(ped)` / `SetPedMaxHealth(ped, max)` | Its maximum (200 by default, at most 1000) |
| `GetPedArmour(ped)` / `SetPedArmour(ped, armour)` | Its armour (0 to 1000) |
| `SetEntityInvincible(ped, on)` / `GetEntityInvincible(ped)` | No hit is taken on it |
| `IsPedDeadOrDying(entity)` / `IsEntityDead(entity)` | Dead (a ped, or a player by id) |
| `GiveWeaponToPed(ped, weapon)` / `RemoveAllPedWeapons(ped)` / `RemoveWeaponFromPed(ped, weapon)` / `GetSelectedPedWeapon(ped)` | The weapon it holds (one; ammunition arguments are ignored). The game knows a weapon by its `WEAPONSPEC_` name's hash (`GetHashKey('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')`), not by GTA V's `WEAPON_` names; a weapon taken away stays with the ped in the games |
| `FreezeEntityPosition(entity, on)` / `IsEntityPositionFrozen(entity)` | A ped that does not move, or a prop nobody simulates |
| `AddRelationshipGroup(name)` | `true` and the group's hash (`GetHashKey(name)`) |
| `SetRelationshipBetweenGroups(relation, group, other)` / `ClearRelationshipBetweenGroups(relation, group, other)` / `GetRelationshipBetweenGroups(group, other)` | How `group` feels about `other`: 0 companion, 1 respect, 2 like, 3 neutral, 4 dislike, 5 hate (255 none); players are in `GetHashKey('PLAYER')` |
| `SetPedRelationshipGroupHash(ped, group)` / `GetPedRelationshipGroupHash(ped)` | Its group |
| `ClearPedTasks(ped)` / `TaskStandStill(ped, time)` | It stands |
| `TaskWanderStandard(ped)` | It wanders |
| `TaskGoToCoordAnyMeans(ped, x, y, z, speed)` (also `TaskGoStraightToCoord`, `TaskFollowNavMeshToCoord`) | It goes to a point (speed 1 walks, 2 runs) |
| `TaskFollowToOffsetOfEntity(ped, entity, x, y, z, speed)` / `TaskGoToEntity(ped, entity, duration, distance, speed)` | It follows a player (by id), a ped or a vehicle |
| `TaskEnterVehicle(ped, vehicle, timeout, seat)` | The seat is its at once (refused when taken); it gets in |
| `TaskLeaveVehicle(ped, vehicle, flags)` | It gives the seat up and gets out (a player's id: as for vehicles) |
| `SetPedIntoVehicle(ped, vehicle, seat)` | Seated at once (a player's id: as for vehicles) |
| `TaskPlayAnim(ped, dictionary, name, blendIn, blendOut, duration, flags, aiFlags)` | An animation of the game's: dictionary and clip names, the game's own animation flags (`eAnimFlags`: looping 1, hold the last frame 2, not interruptable 4, additive 8; GTA V's values are not translated), a duration in ms (-1: the clip's own length), and the game's second flag set, the animation task's (`eTaskAnimationAiFlags`; 1 plays it as the secondary task; 0 if left out). The blends are the game's own |
| `TaskCombatPed(ped, target)` | It fights a player (by id) or a ped |
| `GetPedTask(ped)` | Its task's name, number, and whether it ended |
| `CreateObject(model, x, y, z)` / `CreateObjectNoOffset(...)` | A physical prop |
| `AddDoorToSystem(doorHash, model, x, y, z)` | Adds the map's door of that model near that point to the door system, unlocked, as `doorHash` (a hash the resource picks, as with FiveM; the other arguments are ignored). Adding a hash the resource already added moves that door; another resource's hash is refused |
| `RemoveDoorFromSystem(doorHash)` / `IsDoorRegisteredWithSystem(doorHash)` | Takes it out of the door system (the game's door stays as the map has it) / whether it is in it |
| `DoorSystemSetDoorState(doorHash, state)` / `DoorSystemGetDoorState(doorHash)` | 1 locked, 0 unlocked (`nil` for a hash not in the system) |
| `CreatePickup(model, x, y, z, respawnSeconds)` | A pickup; without a respawn (or 0) it goes once taken |
| `IsPickupAvailable(pickup)` | It is there to take |

`DeleteEntity`, `DoesEntityExist`, `GetEntityModel`, `GetEntityCoords`, `GetEntityHeading`,
`SetEntityCoords`, `SetEntityHeading`, `GetPedInVehicleSeat`, `NetworkGetEntityOwner` and
`GetEntityCreator` take peds and objects as they take vehicles. A task's end is said by the
ped's simulating game for the tasks that end (going to a point, getting in or out); standing,
wandering, following and fighting go on until another task. A new simulator starts the task
again unless it ended.

| Event | `source` | Data |
|---|---|---|
| `romevi:entityCreated` | `0` | `{entity, kind, model, creator}`; `kind` `ped` or `object` |
| `romevi:pedDamaged` | the player who hit it, or `0` (a ped) | `{ped, attacker, weapon, damage, health, bone}`; `attacker` a player's id or a ped's |
| `romevi:pedDied` | the killer if a player, else `0` | `{ped, killer, weapon}`; `killer` a player's id, a ped's, or `nil` |
| `romevi:pedTaskEnded` | `0` | `{ped, task, number}`; `task` `goTo`, `enterVehicle`, `leaveVehicle`, `animation`... |
| `romevi:pedLeftVehicle` | `0` | `{ped, vehicle, seat}` |
| `romevi:pickingUp` | the player | `{pickup, model}`: cancellable |
| `romevi:pickupCollected` | the player | `{pickup, model}` |
| `romevi:pickupRespawned` | `0` | `{pickup}` |
| `romevi:entityRemoved` | `0` | `{entity, reason}`; also `resource-stopped`, `dead` for a ped dead for `ped_dead_remove_seconds`, `collected` for a pickup without a respawn, and `bucket-closed` for one of a closed routing bucket |
| `romevi:entitySimulatorChanged` | the new simulator, or `0` | as for vehicles |

`examples/resources/[examples]/compound` puts three guards on patrol in their own group (they
hate players), a door locked until the last guard falls, and two pickups nobody can take while
a guard stands; `/compound` sets it up again. Its coordinates and all its models (the guards',
the gate's and the pickups') are placeholders: set the coordinates for a place in the map and
each model to a GTA VI model name. Nothing translates GTA V's names.

**What is not done in the game yet.** A ped's weapon is given with the game's own give task
and an animation played with its one animation native, whose argument block is mapped from the
game's code (docs/design/NATIVES-TRACED.md). Relationship groups are applied between
existing groups only (the game's `ADD_RELATIONSHIP_GROUP` takes its name in a form the framework
cannot pass). This build of the game has no door system of its own (`ADD_DOOR_TO_SYSTEM`): a
game finds a door by its model and place (`GET_CLOSEST_OBJECT_OF_TYPE`, then
`_GET_DOOR_FROM_ENTITY`), as `docs/design/NATIVES-TRACED.md` describes. None of this has been
tried in the game.

### Shared streets

Every player sees the same pedestrians and traffic. They come from the players' own games:
each game's population makes them, at your `population_crowd` and `population_traffic`, and the
server shares them, so two players standing together see one crowd, not two.

- **Who populates where.** The map is cut into squares of 128 m (cells). Every cell within
  160 m of a player has one player whose game populates it: the nearest when it was given, kept
  while that player is within 240 m (so players walking together do not trade cells at every
  step). A game deletes what its own population makes in cells another game populates, and shows
  that game's instead.
- **What is taken.** A game proposes what its population made in its own cells, within 150 m of
  its player; the server takes it unless another of its kind is within 2 m (a double), the cell
  or the game is full, or the server holds 2048 of them already (half the world's entities, so
  resources keep room). How full: `street_cell_peds` (12) and `street_cell_vehicles` (8) a cell,
  scaled by `population_crowd` and `population_traffic`; `street_player_peds` (48) and
  `street_player_vehicles` (32) for what one game simulates of them. Both cell limits at 0 turns
  the sharing off: each game's streets are its own again, as before.
- **Who simulates them.** The game that proposed one at first. Where players stand together,
  the server spreads them over the crowd's games: one goes to a game within 150 m that
  simulates at least 4 fewer entities, still under its `street_player_*` limits, 16 at most
  every 100 ms, so each game of a crowd simulates about as many as the others and nothing flips
  back and forth. One whose game went away (or more than 80 m from a pedestrian, 200 m from a
  car) goes to the least-loaded game near it, the cell's populator first when as loaded. Cars
  come with their drivers, and the simulating game has a driver drive about.
- **Gone.** One of them leaves the world 5 seconds after no player in the world is within 250 m
  (pedestrians) or 300 m (cars), and a dead pedestrian or a wreck after `ped_dead_remove_seconds`.
- **Players and the streets.** A player who takes a street car's wheel pulls its driver out, and
  the car becomes theirs, as one they brought in (it counts among their 4).
- **Resources** hear of the streets' own only when a player deals with one (seats, deaths,
  wrecks), not of their coming and going: there are many. `GetEntityPopulationType(entity)` is
  `5` for one of them.
- **Keeping models out.** `SetStreetModelAllowed(model, false)` keeps a model (its name, or
  the game's 64-bit model key) out of the streets, `SetStreetModelAllowed(model, true)` lets it back; the
  refusal lasts while the resource runs (any resource refusing a model keeps it out). For a finer rule, handle
  `romevi:streetEntity` and call `CancelEvent()`: it is raised for each pedestrian and car a
  game proposes (`source` is that player), unless its model is refused already, with
  `{model, kind = 'ped' | 'vehicle', position = {x, y, z}}`. It runs on the resources' thread
  for every proposal, so keep the handler short, and leave it out when the model list is
  enough: with no handler the event is not raised. A refused car takes its people with it, and
  a refused driver or passenger its car. The proposing game deletes what was refused, so
  nobody sees it.

```lua
-- A model the server's owner does not want in the streets: its name, or its 64-bit model key
-- (GetModelKey('bus2')), as romevi:entityCreated and GetEntityModel report it.
SetStreetModelAllowed('bus2', false)

-- No traffic on the airfield.
AddEventHandler('romevi:streetEntity', function(entity)
  local x, y = entity.position[1], entity.position[2]
  if entity.kind == 'vehicle' and x > 1000.0 and x < 1600.0 and y > -3300.0 and y < -2900.0 then
    CancelEvent()
  end
end)
```

```cfg
set street_cell_peds 12
set street_cell_vehicles 8
set street_player_peds 48
set street_player_vehicles 32
```

**What it costs.** Measured on loopback with headless games syncing every 50 ms as the game
does, each walking, proposing what "its population" made and reporting what it simulates
(`romevi-server` `streets/load.rs`; release build, one desktop CPU core counted):

| Players | Where | Syncs a second | Server time a sync | Of it under the world's lock | Of one core | Lock held | In, a player | Out, a player | Street entities | Entities a view |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 8 | groups of 4, 600 m apart | 160 | 170 µs | 64 µs | 2.7 % | 1.0 % | 11.6 KB/s | 16.3 KB/s | 269 | 135 |
| 32 | groups of 4 | 640 | 201 µs | 88 µs | 12.8 % | 5.6 % | 11.6 KB/s | 17.5 KB/s | 1340 | 168 |
| 64 | groups of 4 | 1280 | 178 µs | 81 µs | 22.8 % | 10.4 % | 11.6 KB/s | 17.1 KB/s | 2048 (the cap) | 128 |
| 128 | groups of 4 | 2560 | 152 µs | 56 µs | 39.0 % | 14.3 % | 10.0 KB/s | 14.4 KB/s | 2048 (the cap) | 64 |
| 8 | all within 100 m | 160 | 183 µs | 48 µs | 2.9 % | 0.8 % | 10.0 KB/s | 19.8 KB/s | 118 | 116 |
| 32 | all within 100 m | 640 | 165 µs | 34 µs | 10.6 % | 2.2 % | 3.2 KB/s | 19.9 KB/s | 103 | 101 |
| 64 | all within 100 m | 1280 | 159 µs | 30 µs | 20.3 % | 3.9 % | 2.8 KB/s | 21.8 KB/s | 108 | 107 |
| 128 | all within 100 m | 2560 | 164 µs | 31 µs | 41.9 % | 8.0 % | 1.5 KB/s | 21.9 KB/s | 103 | 100 |

The time is measured inside the server's sync handler and includes waiting for the world's
lock (the test drives the games from several threads on the same 8-thread desktop CPU); the
bytes are the syncs and views on the wire (TCP; UDP carries the same bytes in datagrams), not the
push stream's events. A view is at most about one datagram (1000 bytes) of entities and lists at
most the 64 nearest players, so what a player receives levels off near 21 KB/s however many are
near; what a player sends is its own state and up to 16 reports of what its game simulates.
Limits seen: the streets' 2048 entities fill at 16 separate groups of players (more groups each
get fewer); a crowd's streets are as full as one game's population, since one game populates the
cells around it. One sync at a time holds the world's lock, so its share of the time ("lock
held") is the ceiling: at 128 players it is held 8 to 14 % of the time. A view is made after
the lock is let go, so the rest of a sync runs side by side on the CPU's cores.

The console's `status` shows what syncs cost on your server, and how much of it is under the
world's lock.

**Not tried in the game.** How the game is asked for its own pedestrians and cars (it gives no
list of them: a game looks around its player with `GET_CLOSEST_PED` and `GET_CLOSEST_VEHICLE`),
whether that finds them all, and how the deletions in other players' cells look.

### Routing buckets

Resources keep worlds side by side on one server, as FiveM's routing buckets. Bucket 0 is the
default world: every player starts there, every entity a resource makes is there, its time and
weather are the server's (`world_weather`), and it never closes. Any other bucket (1 to
4294967295) opens when a player or entity is put in it or a resource sets one of its settings,
starting with bucket 0's time and weather of that moment. In each bucket, separately: the
players a game is sent, voice, vehicles, peds, objects and pickups (seen, simulated, sat in and
taken only by its players), the street population, time and weather, and hits, explosions,
fire and peds' targets. An entity a player's game brings in is in that player's bucket.

A player moved to another bucket leaves their seat, hands what their game simulated to the old
bucket's games and stops burning; their game is sent the new bucket's `romevi:world` at once
and drops the old bucket's players and entities. A bucket nobody has been in for
`routing_bucket_idle_seconds` (300; 0 never) closes as `DeleteRoutingBucket` closes it: its
players go to bucket 0 and its entities leave the world.

```cfg
set routing_bucket_idle_seconds 300
```

| Function | Does |
|---|---|
| `SetPlayerRoutingBucket(player, bucket)` / `GetPlayerRoutingBucket(player)` | The player's bucket |
| `SetEntityRoutingBucket(entity, bucket)` / `GetEntityRoutingBucket(entity)` | A vehicle's, ped's or object's (a player's id: the player's) |
| `SetRoutingBucketPopulationEnabled(bucket, on)` | Street population on (the default) or off; off, its street entities leave at once and its games' crowd and traffic are 0 |
| `SetRoutingBucketEntityLockdownMode(bucket, mode)` | `inactive` (the default), `relaxed` (no car a game drives in from traffic), `strict` (nor its street population) |
| `SetRoutingBucketWeather(bucket, hash)` / `GetRoutingBucketWeather(bucket)` | Its weather (not for bucket 0) |
| `SetRoutingBucketTime(bucket, hour, minute)` / `GetRoutingBucketTime(bucket)` | Its time of day, which runs on at 30 times real time (not for bucket 0) |
| `FreezeRoutingBucketTime(bucket, frozen)` | Stops or starts its clock (not for bucket 0) |
| `DeleteRoutingBucket(bucket)` | Closes it (not bucket 0); `false` when it was not open |
| `GetRoutingBuckets()` / `GetPlayersInRoutingBucket(bucket)` | The open buckets, 0 first / its players |

| Event | `source` | Data |
|---|---|---|
| `routingBucketClosed` | `0` | the bucket's number: deleted, or closed with nobody in it |
| `romevi:entityRemoved` | `0` | `{entity, reason}`; `bucket-closed` for an entity of a closed bucket |

The console's `status` lists the open buckets with their players, and `players` each player's
bucket. **Not tried in the game.** How a game looks when its player changes bucket.

## On a Linux machine (systemd)

Run the server as its own user from its folder (here `/home/romevi/server`), and
let systemd start it at boot and restart it after a crash. Save as
`/etc/systemd/system/romevi.service`:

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

Then `sudo systemctl daemon-reload && sudo systemctl enable --now romevi`;
`journalctl -u romevi -f` follows the log. Without a terminal the console reads one
command per line from standard input and prints the log without colours. Stop the service before
`auth-key` or a backup: only one process may open the account database.

Releases: each push to `main` that changes the server builds the Windows and Linux packages
and publishes each on the portal as the next server build: builds are numbered 1, 2, 3, ...
(`scripts/next-build.py`, `.github/workflows/release.yml`). Each platform publishes on its own
under the same number, so a build can have one or both; **Run workflow** on GitHub can build
just one, and running it again for the same commit publishes only what that build lacks. It needs the
repository secret `PORTAL_RELEASE_TOKEN`. The game client (the runtime, with this repository's
in-game framework) is released from romevi-client-artifacts.

## Resources and configuration

`ensure resource_name` or `start resource_name` selects resources.

Resource folders can be grouped in **category folders**, as on FiveM: a folder in
`resources` whose name is in square brackets is not a resource but holds resources,
and categories can hold categories.

```text
resources/
  [core]/
    spawn/          ensure spawn
    chat/
  [gameplay]/
    [jobs]/
      taxi/         ensure taxi
    shops/
  loading/          ensure loading
```

A resource is named after its own folder, wherever that is (`ensure taxi`, not
`ensure [gameplay]/[jobs]/taxi`), so two folders of one name anywhere in `resources`
are refused, naming both, until one is renamed. `ensure [core]` starts every resource
inside `[core]`, its nested categories included, in dependency order; the same works
for `start`, `stop` and `restart` on the console (`stop [gameplay]` stops dependants
first; a resource another running resource still needs keeps running and is reported).
A category that does not exist is an error naming it. Two categories of one name
(`[a]/[misc]` and `[b]/[misc]`) count as one. New folders are found by `refresh` and the
console's resource commands without a restart; Tab completes categories too.

Each resource folder has a `manifest.lua` naming its scripts, files and dependencies, in FiveM's
words:

```lua
fx_version 'cerulean'            -- read and ignored, like game, author, version, lua54
server_scripts { 'server/main.lua', 'server/db.lua' }
shared_script 'config.lua'       -- runs before the server scripts
files { 'data/items.json' }      -- data the scripts read: .lua, .json and .txt only
dependency 'base'
ui_page 'ui/index.html'          -- a page over the game: `files` may then be of any kind
ui_sites { 'https://cdn.jsdelivr.net' } -- the sites on the web the page may reach (none by default)
```

A resource runs on the server and nowhere else. Its scripts decide what happens and tell
each player's game what to do: natives with [`InvokeNative(player, ...)`](#game-natives),
pages with [`SendNUIMessage(player, ...)`](#pages-over-the-game-nui), and the server owns
the entities. Players are sent a resource's page and nothing more: not its scripts, not its
`files`. So `client_script` is refused:

```text
resource  error: hud did not start: manifest.lua line 4: `client_scripts` lists `client/main.lua`, but ROME VI resources have no client scripts: a resource runs on the server, which tells each player's game what to do (game natives with `InvokeNative(player, ...)`, pages with `SendNUIMessage(player, ...)`, what must run every frame with in-game functions). Move the script's work to a server script (docs/PORTING.md shows how). To run it in players' games as FiveM does meanwhile, add `legacy_client_scripts 'yes'` to the manifest (compatibility mode)
```

[docs/PORTING.md](PORTING.md) shows how a FiveM resource becomes a ROME VI one.

### Legacy client scripts

`legacy_client_scripts 'yes'` in a manifest lets the resource run FiveM-style client
scripts in players' games while it is being ported:

```lua
legacy_client_scripts 'yes'
client_scripts { 'client/main.lua', 'client/hud.lua' }
shared_script 'config.lua'       -- now runs in the game too
files { 'data/items.json' }      -- now sent to players too
```

The server says so each time such a resource starts:

```text
resource  warning: hud runs 2 client scripts in players' games (legacy_client_scripts): compatibility mode for FiveM resources. ROME VI resources run on the server; docs/PORTING.md shows how to move them
```

It is a compatibility mode, not the way to build a resource: what runs in a player's game
can be read and changed by that player, so nothing there can be trusted, and it is not what
ROME VI is built around. What a legacy client script finds in the game:

| | |
| --- | --- |
| Natives | Every native of the [table](natives/README.md) as a global under its name in either spelling (`GetEntityCoords`, `GET_ENTITY_COORDS`), and `Citizen.InvokeNative(hash, ...)`. They run at once in that game and return their results; arguments are checked as the server's are. A name that is no native of GTA VI is `nil`, and calling it is the script's error |
| Vectors | `vector2`, `vector3`, `vector4`, `vec2`, `vec3`, `vec4`, `vec`, `quat`, `norm`: `+ - * /`, `==`, `#v` for the length (`#(a - b)` is a distance), `.x .y .z .w`, `.xy`, `.xyz`. Natives return coordinates as `vector3`. (Server scripts have them as well) |
| Threads | `CreateThread`, `Wait`, `SetTimeout` and the same under `Citizen.` (`Citizen.CreateThread`, `Citizen.Wait`, `Citizen.SetTimeout`, `Citizen.Trace`) |
| Events | `RegisterNetEvent`, `AddEventHandler`, `TriggerEvent`, `TriggerServerEvent`; the server's `TriggerClientEvent(name, player, ...)` reaches them |
| Page | `SendNUIMessage(data)`, `SetNuiFocus(hasFocus, hasCursor)`, `RegisterNUICallback(name, function(data, cb) ... end)`: the resource's page in that game, as on FiveM. A callback a legacy script registers is answered in the game and never reaches the server |
| Other | `GetHashKey`, `GetModelKey`, `json`, `exports`, `LoadResourceFile` for the resource's own files, `print`, `GetCurrentResourceName`, `ExecuteCommand('/name args')` to run a command as the player |
| CfxLua syntax | In every script of a legacy resource, server scripts included: `` `adder` `` (a hash), `a += b` and the other compound assignments, `a?.b` and `a?[k]`. Rewritten into standard Lua 5.4 before the script is compiled; line numbers stay the same |

What it does not find: FiveM's other functions that are not game natives
(`RegisterCommand` and `RegisterKeyMapping` are the server's here), state bags, and GTA V
natives that GTA VI does not have.

A player's game does not trust a server, so these scripts run in a sandbox: no `os`,
`io`, `debug`, `package`, `require`, `load`, `loadfile`, `dofile` or `string.dump`;
16 MiB of memory a resource (running out stops the thread, even inside `pcall`);
100,000 instructions a run of a thread or handler, after which it is stopped; 2 ms a frame
for all of them together; string patterns count their steps against the same 100,000, so
any pattern works and none can hang the game. Natives are the named ones of the
[reference](natives/README.md) only. [The framework's security page](framework/SECURITY.md)
has the whole list. The legacy scripts' Lua runtime is loaded in a player's game only when
the server has a legacy resource.

The server ignores other lines. Those that would do something in FiveM but not here
(`loadscreen`, `data_file`, `provide`, `export`...) and unknown keys (a typo such as
`server_scirpt`) are logged as warnings with their line. Dependencies start first,
exactly once. Paths are written out in full: no wildcards (`client/*.lua`; only a page's
`files` may be patterns, see [Pages over the game (NUI)](#pages-over-the-game-nui)) and no other
resource's files (`@ox_lib/init.lua`; depend on the resource and use its exports). A
FiveM resource's `fxmanifest.lua` is not read: [docs/PORTING.md](PORTING.md) shows how to
port the resource, and [`tools/convert-fivem.py`](../tools/README.md) writes its
`manifest.lua`.

Resources never stop the server. A resource that cannot load (missing folder or
file, broken manifest, a dependency that failed, the 8 MiB download limit) or
whose script fails on start is reported on the console and left out; the others
start normally, and players are never sent a resource that is not running.
`refresh` loads the list again the same way. The report says what is wrong, in which
file and on which line, for example:

```text
resource  error: chat did not start: manifest.lua line 9: in `files`, `html/index.html` is not a .lua, .json or .txt file; scripts and their data are only those. A page's files (HTML, CSS, JavaScript, images, fonts) go in `files` of a resource with `ui_page`
resource  error: jobs did not start: server.lua line 42: attempt to index a nil value (local 'job')
resource  error: shops did not start: it depends on `money`, which did not load: `server_scripts` names money.lua, which does not exist in resources/[core]/money
```

`resources` on the console lists each resource with the same reason.

`exec file.cfg` includes another file under the configuration directory; cycles,
escaping includes and unknown directives fail startup with a file and line
number. On the console (and from a resource's `ExecuteCommand`, with `command.exec`
allowed), `exec file.cfg` runs a file in server.cfg's folder line by line as console
commands, while the server runs: `set`, `ensure`, `add_ace`, `exec` of further files and
the rest take effect at once, and each line is shown as it runs. Lines only read at
start (`endpoint_add_tcp`, `set license_key`...) are refused with a note; a file cannot
leave server.cfg's folder or nest more than 8 deep. Settings come only from server.cfg and the
console; the program takes none. server.cfg is the only start list; a
server with no `ensure` lines starts without resources. The `resources/` folder
is yours and is not tracked by git.

## License key and the server list

Create a server in the ROME VI portal to get its license key (shown once),
then add to server.cfg:

```cfg
set license_key "romevi_sk_..."
```

On start the server opens a lease on the key and renews it every 30 seconds with
its player count. However it closes (`quit`, Ctrl+C, the window's close button, a
service stop) it stops its resources and releases the lease, so the portal lists it
as offline and its players' friends see them leave straight away. One key runs one
server at a time: if the last run crashed without releasing it, a new server on the
same key waits up to 90 seconds for the lease to end; a server whose lease is taken
over stops.
While licensed and listed, the server appears in the launcher's server list at
the address it connects from, on the `endpoint_add_tcp` port. Player slots are capped by
the owner's plan.

Assets assigned to the server in the portal are downloaded, checked against
their SHA-256 and kept in memory only; `ensure <asset name>` starts one like any
resource. New asset versions load on the next server start.

## The server's page

Players click a server in the list to open its page. Its owner sets everything
on it in the portal, under Manage servers: the name in the list, description,
tags, country, extra details (such as a Discord invite), logo and banner.
Nothing in server.cfg changes it; `sv_hostname` only names the server for its
owner. The `sv_description`, `sv_tags`, `sv_region`, `sv_icon`, `sv_banner` and
`sets` lines of older configurations are skipped with a note.

Players count, the 24-hour peak and which server each player is on (for their
friends) come from the license heartbeat; nothing else needs setting.

Resources store data in `db/framework.sqlite` (SQLite), not a MySQL
server. Scripts are standard Lua 5.4. A FiveM resource does not run as it is:
[PORTING.md](PORTING.md) shows what each FiveM idea becomes here.

## Settings

Everything is set in server.cfg, a command a line, and nothing else: no environment variables,
no other files. The console takes the same commands while the server runs, where noted.

| Command | What it sets | Console |
| --- | --- | --- |
| `sv_hostname "name"` | The server's name, up to 64 characters | `hostname` |
| `sv_maxclients n` | Player slots, 2 to 128 (8 when not set); the license's plan may allow fewer | `maxclients` |
| `endpoint_add_tcp "ip:port"`, `endpoint_add_udp "ip:port"` | Where the server listens | restart |
| `ensure name`, `start name` | Resources to start, in order | yes |
| `exec file.cfg` | Another file in server.cfg's folder, line by line | yes |
| `add_ace`, `remove_ace`, `add_principal`, `remove_principal` | [Permissions](#permissions-aces-and-principals) | yes |
| `set license_key "romevi_sk_..."` | The key from the portal | restart |
| `set directory_endpoint "ip:port"` | A server list to advertise to | restart |
| `set world_weather hash` | The weather at start | restart |
| `set voice_radius m` | How far voices carry, 1 to 100 metres (off when not set) | `voice_radius` |
| `add_blocked_name word` | A word player names may not contain, besides the built-in ones; a line each | restart |
| `set verbosity level` | How much the log shows | `verbosity` |
| `set population_crowd n`, `set population_traffic n` | The streets' pedestrians and traffic, 0 to 1.5 (1) | `set` |
| `set telemetry on\|off` | Players' telemetry to the portal (on) | `set` |
| `set hit_rewind_ms n` | How far back a shot is judged, 0 to 1000 ms (200) | `set` |
| `set vehicle_abandon_seconds n` | An abandoned vehicle stays, 0 (for ever) to 604800 s (600) | `set` |
| `set ped_dead_remove_seconds n` | A dead ped or street wreck stays, 0 (for ever) to 604800 s (60) | `set` |
| `set resource_entity_limit n`, `set resource_ped_limit n` | Entities and peds one resource may have, 0 to 4096 (1024, 128) | `set` |
| `set street_cell_peds n`, `set street_cell_vehicles n` | Shared streets: a cell's pedestrians and cars, 0 to 64 (12, 8) | `set` |
| `set street_player_peds n`, `set street_player_vehicles n` | Shared streets: what one game simulates of them, 0 to 256 (48, 32) | `set` |
| `set name "value"` | Any other name is a variable for resources (`GetConvar`) | `set` |

A value out of its range stops the server at start with the line and what the setting takes
(`hit_rewind_ms must be a whole number, 0 to 1000 milliseconds`); on the console it is refused
the same way and the old value stays. `unset name` puts one back to its default.

The program itself takes no settings. `romevi-server` (or `romevi-server serve`) runs
server.cfg from the folder it runs in, else from next to the program; `romevi-server serve
--config <file>` runs another .cfg file instead (FiveM's `+exec <file>`), and that file's folder holds `resources`
and `db`. Besides that, `--help` and `--version`, and the tools: `init [--directory <folder>]`
writes starter files, `auth-key` and `profiles` read the account database, `inspect --server
<ip:port>` lists who is on a server. Earlier builds also took `--listen`,
`--udp-listen`, `--capacity`, `--name`, `--voice-radius`, `--world-weather`, `--directory` and
`--blocked-names`: they are gone, and each is the server.cfg command above (`endpoint_add_tcp`,
`endpoint_add_udp`, `sv_maxclients`, `sv_hostname`, `set voice_radius`, `set world_weather`,
`set directory_endpoint`, `add_blocked_name`). The central host's `--master-directory`,
`--launcher-files` and `--game-files`, and the `directory` tool, are gone with no replacement:
see [Discovery](#discovery).

## The console

The server's window is its console. The log prints above a `romevi ›` prompt, one line
each, with the time, the topic and what happened: players joining and leaving,
resources starting and stopping, settings changing, the portal link, and (at `debug`
and `trace`) hooks, commands and every event resources handle.

- **Tab** opens the completions with a description of each: commands, then whatever
  the command takes next (players by id and name, resources, settings, levels,
  topics, a resource command's `--options`). Tab again moves through them.
- The **grey hint** after the cursor shows what a command takes; **→** accepts the
  rest of a command's name.
- **↑** and **Ctrl+R** go back through earlier commands (kept in
  `db/console_history.txt`). A known command shows green, an unknown one red.
- **Ctrl+C** twice, **Ctrl+D** or `quit` stops the server cleanly.

| Command | What it does |
| --- | --- |
| `help [command]` | Every command, or one command's arguments and options |
| `status` | Name, address, players, resources, voice, uptime |
| `players` | Who is on, their ids, admins and reconnecting players |
| `kick <player> [reason]`, `ban <player> [reason]`, `unban <account>` | Moderation |
| `admins`, `admin add\|remove <account>` | Admins; `admin` lasts until a restart (use permissions.cfg to keep one) |
| `add_ace`, `remove_ace`, `add_principal`, `remove_principal` | Permissions, until a restart ([Permissions](#permissions-aces-and-principals)) |
| `list_aces`, `list_principals`, `test_ace <principal> <object>` | What the permissions are, and whether one is allowed |
| `resources` | Every resource: running, stopped, or why it failed |
| `start`, `stop`, `restart`, `ensure <resource or [category]>`, `refresh` | Resources from their files; dependencies are checked |
| `hostname [name]`, `maxclients [slots]`, `voice_radius [metres]` | The server.cfg settings, changed live |
| `set [name] [value]`, `unset <name>` | List, show or set a setting or a variable for `GetConvar` |
| `verbosity [level] [topic]` | How much the log shows: `error`, `warn`, `info` (default), `debug`, `trace` |
| `exec <file.cfg>` | Run a .cfg file in server.cfg's folder, line by line, as console commands |
| `clear`, `quit` | Clear the screen; stop the server |

`verbosity debug resource` shows more for one topic only; `verbosity default resource`
puts it back. Topics: `server`, `portal`, `player`, `admin`, `resource`, `script`,
`hook`, `event`, `command`, `setting`. `set verbosity debug` in server.cfg sets the
level at start. `license_key`, endpoints, the directory and the world settings are
read at start only: change them in server.cfg and restart. A variable whose name
contains `key`, `secret`, `token`, `password` or `connection_string` is never shown.

### Commands of your own

`RegisterCommand(name, handler, restricted, spec)` adds a command the console and
players can run. The optional `spec` describes it, so the console
completes it, `help` explains it and wrong input is refused with its usage before
the handler runs:

```lua
RegisterCommand("heal", function(source, args, raw, options)
  local target = tonumber(args[1])
  local amount = tonumber(args[2] or "100")
  -- options.silent is true when --silent was given; options.reason is its text
end, true, {
  help = "Heal a player",
  params = {
    { name = "player", type = "player", help = "Who to heal" },
    { name = "amount", type = "number", optional = true, help = "Health to give (100)" },
  },
  options = {
    { name = "silent", help = "Do not tell them" },
    { name = "reason", value = "text", help = "Logged with the heal" },
  },
})
```

A param's `type` is `string` (the default), `number`, `player` (an id on the
server), `resource`, `boolean` or `text` (the rest of the line; last only).
`optional` params come after the required ones, and `choices = { "a", "b" }` limits
a param to those words. Options are `--name` flags, or `--name value` /
`--name=value` when they have a `value`. Names are letters, digits, `_` and `-`.
`source` is `0` when the console runs the command.

## Permissions: ACEs and principals

Who may do what works as on FiveM. An **ACE** allows or denies a **principal** an
**object**; a principal can **inherit** from others.

```cfg
# permissions.cfg (server.cfg runs it with `exec permissions.cfg`)
add_principal identifier.account:3f2a-77 group.admin     # a portal account joins group.admin
add_principal group.admin group.mod                       # admins get everything mods get
add_ace group.mod command.kick allow                      # mods may /kick
add_ace group.admin command.quit deny                     # nobody in group.admin may quit
add_ace resource.ox_lib command.add_ace allow             # ox_lib may change ACEs itself
add_ace resource.ox_lib command.remove_ace allow
add_ace resource.ox_lib command.add_principal allow
add_ace resource.ox_lib command.remove_principal allow
```

- **Principals:** `player.<id>` (a player's server id), `identifier.account:<portal account id>`
  and `identifier.romevi:<profile>` (a player's identifiers, as
  `GetPlayerIdentifiers` returns them, with `identifier.` in front), `resource.<name>`
  (a resource), `group.<name>` (any group you make up) and `builtin.everyone`
  (everyone). The server's owner is always in `group.admin`.
- **Objects** are dotted names, and an object covers those below it: `command` covers
  `command.kick` and every other command, `vehicle` covers `vehicle.spawn`. Make up
  your own for your resources.
- **Deny wins:** if any ACE a principal has (directly or through its parents) denies
  an object, it is denied, whatever else allows it. An object no ACE allows is denied.
- **Commands** are guarded by `command.<name>`. A player may run a command when they
  are allowed `command.<name>`; a command its resource did not restrict
  (`RegisterCommand(name, handler, false)`) runs for anyone unless an ACE denies it.
  Every server starts with `add_ace group.admin command allow`; `remove_ace group.admin
  command allow` takes it away. The console may always run everything.
- **Where:** `add_ace`, `remove_ace`, `add_principal` and `remove_principal` work in
  server.cfg (and the files it `exec`s), on the console, and from a server resource's
  `ExecuteCommand("add_ace ...")` when that resource is allowed `command.add_ace`
  (and so on), exactly like the example above. Changes made on the console or by
  resources last until the server stops; put lines in permissions.cfg to keep them.

A server resource's `ExecuteCommand("name args")` runs as `resource.<its name>`: the
server's own commands (`stop`, `kick`, `set`...) and restricted commands need
`command.<name>` allowed; other resource commands run unless denied. A refused one is
logged with the line to add.

`ExecuteCommand(line, player)` runs the line as that player instead: their ACEs decide,
`source` in the handler is the player, and the resource's own ACEs play no part. This is
how players run commands. ROME VI has no chat of its own; a chat is a resource with a
page:

```lua
-- The page calls fetch(`https://${GetParentResourceName()}/say`, { body: JSON.stringify({ text }) })
RegisterNUICallback('say', function(data, cb)
    local player, text = source, tostring(data.text or '')
    if text:sub(1, 1) == '/' then
        ExecuteCommand(text, player)             -- /kick 3 spamming
    else
        SendNUIMessage(-1, { action = 'line', from = GetPlayerName(player), text = text })
    end
    cb('ok')
end)

-- What the server answers to a player's command (refused, usage, a moderation result).
AddEventHandler('romevi:commandReply', function(player, text)
    SendNUIMessage(player, { action = 'line', from = 'server', text = text })
end)
``` Resources ask with FiveM's functions:

| Function | Answers |
|---|---|
| `IsPlayerAceAllowed(player, object)` | The player (server id) is allowed `object` |
| `IsPrincipalAceAllowed(principal, object)` | `principal` is allowed `object` |
| `IsAceAllowed(object)` | This resource (`resource.<name>`) is allowed `object` |
| `IsPlayerAdmin(player)` | The player is in `group.admin` |

On the console: `list_aces`, `list_principals`, and `test_ace <principal> <object>`
(whether it is allowed, and through which principals).

## Pages over the game (NUI)

A resource can show an HTML page over each player's game: a HUD, a menu, a shop. It is
FiveM's NUI with one difference: the page's other end is the resource's **server**
script. ROME VI resources have no client scripts; the server tells every player's game
what to show.

```lua
-- manifest.lua
server_script 'server.lua'
ui_page 'ui/index.html'
files {
    'ui/index.html',
    'ui/style.css',
    'ui/app.js',
    'ui/assets/**/*',          -- patterns: * inside one folder name, ** across folders
}
```

With `ui_page`, `files` may name files of any kind (HTML, CSS, JavaScript, images,
fonts, sounds) and patterns; the page itself need not be listed again. Server scripts
and the manifest are never sent, whatever a pattern matches, and `node_modules` and
dot-folders are skipped. A page built by a bundler (Vite, webpack) ships its **built**
folder (`ui/dist/index.html`, `ui/dist/**/*`). Limits: 16 MiB a file, 64 MiB and 2048
files a page, 256 MiB for all running pages together. Players download each file once:
files are kept by content, so a restart or an unchanged file costs nothing, and a
changed page only its changed files.

The server script, with the player first in every call:

| Function | Does |
|---|---|
| `SendNUIMessage(player, data)` | The page gets `data` (a table) as a `message` event. `-1`: every player |
| `SetNuiFocus(player, hasFocus, hasCursor)` | The page gets the player's keyboard (the game gets none); with `hasCursor`, the mouse too, with a cursor |
| `RegisterNUICallback(name, function(data, cb) ... end)` | What the page calls; `source` is the player, `cb(value)` answers (once; from a thread later is fine) |

```lua
-- server.lua
RegisterNUICallback('ready', function(_, cb)       -- the page has loaded
    cb({ name = GetPlayerName(source) })
    SendNUIMessage(source, { action = 'open' })
    SetNuiFocus(source, true, true)
end)
RegisterNUICallback('close', function(_, cb)
    SetNuiFocus(source, false, false)
    cb('ok')
end)
```

The page is written as for FiveM:

```js
window.addEventListener('message', (event) => {
  if (event.data.action === 'open') document.body.hidden = false;
});
fetch(`https://${GetParentResourceName()}/ready`, { method: 'POST', body: '{}' })
  .then((response) => response.json())
  .then((answer) => console.log(answer.name));
```

`GetParentResourceName()`, `fetch` and `XMLHttpRequest` (jQuery's `$.post`) to
`https://<resource>/<callback>` or `https://cfx-nui-<resource>/<callback>`, and
`nui://game/ui/jquery.js` work as on FiveM. A page hears messages only once it has
loaded: have it call a `ready` callback, as above, and send from there. A callback
nobody registered answers 404, one whose handler fails 500, and a call is refused while
the resource is not running. A message is at most 256 KiB as JSON; a player's game that
stops taking them loses the oldest. Callbacks are for what a player does (a click, a
form): at most 60 a second from one player.

What to know:

- Every page's background is transparent: leave `html` and `body` without one, and the
  game shows through. A page that shows nothing costs nothing to draw.
- A page with the focus keeps it until the server takes it back. Always give players a
  way out (a Close button, Escape) that calls the server, and release it there.
- A page cannot reach another resource's files or callbacks, and a player can change
  their own page: treat what a callback sends as a player's word, and check it on the
  server (the price, the permission, the distance) like any net event.
- A page reaches nothing on the web unless its manifest lists the site. Pages that load a
  library, a font or an image from elsewhere list where from:

  ```lua
  ui_sites {
      'https://cdn.jsdelivr.net',
      'https://fonts.googleapis.com',
      'https://fonts.gstatic.com',
      'https://*.example.com',     -- example.com and every name under it
  }
  ```

  Each entry is `https://` and a host name, with a port if not 443; no path, no `http://`
  (a page's traffic is encrypted or not sent), no address in digits, nothing on the
  player's own network. WebSockets (`wss://`) to a listed site work too. A request to
  anywhere else fails as if the site were down, and the player's `framework.log` says
  `a page may not reach https://...`. Better still, ship the file with the resource: it
  then costs players nothing after the first download, and tells no third party who
  plays on your server.
- A page cannot open a window or popup, leave for another address, download a file, use
  the camera, the microphone or the player's position, or read the player's clipboard
  (copy and paste work between pages: they have a clipboard of their own). `alert()` and
  `confirm()` show nothing.
- A page's storage (`localStorage`, cookies, IndexedDB) is its own: one per server and
  resource, kept while the game runs, not on the player's disk.
- The engine is [Servo](https://servo.org), not Chromium. Modern HTML, CSS and
  JavaScript work (Vue and jQuery pages do), and a page that needs a Chromium-only
  feature may look different. Test in game; a page's script errors are in the player's
  `framework.log`.
- Sound and video play (`<audio>`, `<video>`, WebAudio), at the volume of the player's
  game and muted with it (also when the game goes silent in the background). A page's
  sound stops when its resource stops. Formats:

  | Kind | Plays |
  |---|---|
  | Video | WebM or MKV with VP8, VP9 or AV1, and Opus or Vorbis sound |
  | Video, by Windows | MP4 with H.264 (8-bit 4:2:0, up to 4096 wide) and AAC sound |
  | Sound | MP3, Ogg (Opus or Vorbis), Opus, FLAC, WAV, AAC (`.m4a`, `.aac`) |

  H.264 and AAC are decoded by Windows' own decoders (ROME VI ships no patented codec);
  H.264 on the graphics card when it can. A Windows without them (an N edition without the
  Media Feature Pack, some Wine and Proton setups) shows no MP4 picture, and
  `canPlayType('video/mp4; codecs="avc1.64001F"')` answers `""` there. WebM plays
  everywhere: convert to it, for example
  `ffmpeg -i in.mp4 -c:v libvpx-vp9 -b:v 0 -crf 32 -c:a libopus out.webm`, or offer
  both with `<source>` elements (WebM first, or MP4 first with WebM after it): `canPlayType`
  answers truthfully, so the page picks one that plays. A video costs the player CPU time,
  most of it drawing the page (on an 8-thread PC: a 720p video about 40% of one core, 1080p
  60 to 80%): keep them short and small.
- `loop`, and `play()` after `ended`, work for every format: the framework does them
  itself, as the engine plays an element only once (and an MP3 with `loop` would end the
  page program).

`examples/resources/[examples]/nui-demo` in the server's source (and in the package's
`resources/[examples]`) is a complete small resource: `ensure nui-demo`, join, and run
`nui-demo <player id>` on the console.

## Game natives

The game's own script functions (natives: `SET_ENTITY_HEALTH`, `GET_ENTITY_COORDS`, the
6,829 of the supported build) run in a player's game, never on the server. On FiveM a client
script calls them; on ROME VI the **server** script does, naming the player whose game runs
it:

| Function | Does |
|---|---|
| `InvokeNative(player, native, ...)` | Runs it in that player's game. Nothing comes back. `-1`: in every player's game |
| `InvokeNative(player, native, ..., function(ok, ...) end)` | Runs it and calls the function with what it returned (`ok` true), or with why it could not run (`ok` false, then the reason) |
| `AwaitNative(player, native, ...)` | Runs it and returns what it returned. Inside `CreateThread` only (it waits); an error when the game could not run it |
| `NativeOut(kind)` | An argument for a parameter the native writes into (`'int'`, `'float'`, `'bool'`, `'vector3'`, `'entity'`, or a number of cells); what it wrote comes back after the native's own result |
| `GetHashKey(name)` | The game's 32-bit hash of a name (`GetHashKey('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')`): weapons, relationship groups, controls. Not a model key |
| `GetModelKey(name)` | The game's 64-bit key of a vehicle, ped or object model (`GetModelKey('airbus')` is `0xEEBAE6AD3830E800`): what model natives, `CreateVehicle` and the like take and `GetEntityModel` gives. A Lua integer with all 64 bits |

```lua
RegisterCommand('heal', function(player)
    CreateThread(function()
        local ped = AwaitNative(player, 'PLAYER_PED_ID')
        local coords = AwaitNative(player, 'GET_ENTITY_COORDS', ped, true)
        print(('%s is at %.1f %.1f %.1f'):format(GetPlayerName(player), coords.x, coords.y, coords.z))
        InvokeNative(player, 'SET_ENTITY_HEALTH', ped, 200)
    end)
end, false)
```

- **Names.** Any name [the reference](natives/README.md) lists, in either spelling
  (`SET_ENTITY_HEALTH` or FiveM's `SetEntityHealth`), or the hash as a string
  (`'0x742054EA53D89812'`). A hash only stands for the named native it belongs to: a native
  runs only if the reference lists it under a name. A name that starts with `_` was
  proposed by somebody without proof and counts; the 11 natives nobody has named
  (`_0x…`) and hashes the reference does not know are refused. These are GTA VI's natives:
  many share a name with GTA V's, and some of those take other arguments. The reference
  gives each one's parameters as far as they are known.
- **Arguments** are checked against the reference before anything is sent, and a mistake is
  an error in your script naming the parameter. Numbers, `true`/`false`, strings. A `Vector3`
  is three numbers in a row or a table with `x`, `y`, `z`; a `Hash` may be its name
  (`'WEAPONSPEC_PISTOL_SERVICE_DEFAULT'`, hashed as `GetHashKey` hashes it); a model key
  (`Hash64 modelKey`) may be the model's name (`'airbus'`, turned into its key as
  `GetModelKey` turns it; `GetHashKey` of a model's name is not its key); arguments left off
  the end are zero.
- **Numbers are 32 bits.** For an `int`, an `Any` or a handle (`Blip`, `Cam`, …) the game
  takes the low 32 bits of the number and drops the rest (`-1` is still `-1`). A model key
  (`Hash64`: `REQUEST_MODEL`, `HAS_MODEL_LOADED` and the other 15) keeps all 64 bits, as
  `GET_ENTITY_MODEL` and `GetModelKey` give it: a Lua integer, often negative. A number that the player's game finds pointing into memory in
  use is refused with an error naming the native, the parameter and your resource.
- **Entities** (`Entity`, `Ped`, `Vehicle`, `Object`) are not numbers in this game: a native
  gives you a handle (a string of 32 hex digits) that you hand to the next native, in the
  same player's game. No entity is `nil`. A handle means nothing in another player's game.
- **Results**: a `Vector3` is a `vector3` (`.x`, `.y`, `.z`; `#(a - b)` is a distance); `BOOL` is `true`/`false`; a native
  that returns nothing gives nothing.
- **Pointers.** Where a native takes a pointer, give a string, or `NativeOut(kind)` for one
  it fills (left off the end, the game makes room by itself). A script never passes an
  address, so it cannot aim a native at memory of its choosing: a number cannot be one
  either, since the game keeps the memory a 32-bit number could reach empty.
- **It is not instant.** The call travels to the player's game, runs on its next frame and
  the answer travels back: up to about half a second, and 10 seconds at most before
  `AwaitNative` gives up (the player left, or their game is still loading). Do not ask every
  frame: tell the game what to do (`InvokeNative` with no callback costs one message), and
  ask only for what the server cannot know. What the server already tracks (who is online,
  where players are: `GetEntityCoords(source)`, `GetPlayers()`) needs no native.
- **Trust.** The answer comes from the player's game, and a cheater controls their game.
  Use natives to show and to do; decide money, items and permissions from what the server
  itself knows.
- **Care.** A native runs in the player's game exactly as given. The game guards each
  call: one that faults (a wrong handle, a bad pointer inside the game) fails with an
  error naming the native, and the game goes on. That catches the common crash, not
  everything: a native that never returns, overflows the stack or damages the game's
  memory without faulting is not caught, and one stopped half-way may leave the game in
  a state it does not recover from. The two natives known to always crash are refused.
  The memory a call is given in the game is fixed and emptied after every call, so a long
  session does not wear it down; were it ever to run out (a bug in ROME VI), the player's
  game closes rather than drop calls, and the console logs which resource and native it was
  running.
  Up to 1,024 calls wait for a player whose game is not taking them; the oldest are dropped
  after that.

## In-game functions

Some things must happen in the player's game, every frame: a HUD that follows the player's
health, a marker drawn where they stand, a key that opens a menu. On FiveM a client script
does them. On ROME VI the server script writes the function, and the server runs it in the
game when it decides to:

```lua
-- server.lua
local Hud = InGameFunction(function(name, every)
    SendNUIMessage({ action = 'show', name = name })
    OnMessage(function(data) SendNUIMessage({ action = 'note', text = data.text }) end)
    local last
    while true do
        local health = GET_ENTITY_HEALTH(PLAYER_PED_ID())
        if health ~= last then
            last = health
            SendNUIMessage({ action = 'health', value = health })
            Report({ health = health })      -- the player's word, for the server to weigh
        end
        Wait(every)
    end
end)

AddEventHandler('romevi:playerSpawned', function()
    local player = source
    local task = Hud:run(player, GetPlayerName(player), 250)
    task:onReport(function(data) print(('%s has %d health'):format(GetPlayerName(player), data.health)) end)
    task:onDone(function(ok, why) if not ok then print('the HUD stopped: ' .. why) end end)
end)
```

| On the server | Does |
|---|---|
| `InGameFunction(function(...) ... end)` | Defines one; returns its handle. Only while the resource loads (at the top of a server script) |
| `fn:run(player, ...)` | Runs it in that player's game with these arguments, as a thread there; returns a task |
| `fn:run(-1, ...)` | Runs it in every player's game, and in the game of each player who joins later; returns a task for everyone (`send`, `cancel`, `onReport(function(player, data) end)`) |
| `task:await()`, `Citizen.Await(task)` | Inside `CreateThread`: waits, and returns what the function returned. An error when it failed |
| `task:onDone(function(ok, ...) end)` | Called once it ends: `true` and what it returned, or `false` and why |
| `task:onReport(function(data) end)` | Called with each `Report(data)` it makes |
| `task:send(data)` | Hands the running function `data` (its `OnMessage` handler gets it) |
| `task:cancel()` | Stops it; the task fails with `cancelled` |

| In the game, inside the function | Does |
|---|---|
| `Wait(ms)` | Waits; `Wait(0)` is the next frame |
| Natives | Every native of the [table](natives/README.md) under its name, in either spelling, run at once in that game |
| `IsKeyDown(key)`, `IsKeyJustPressed(key)`, `IsKeyJustReleased(key)` | The keyboard and mouse: `'E'`, `'F5'`, `'LSHIFT'`, `'RETURN'`, `'MOUSE_LEFT'`, or a Windows virtual key. Nothing is down while a page has the keyboard or the game is not in front |
| `SendNUIMessage(data)`, `SetNuiFocus(hasFocus, hasCursor)`, `RegisterNUICallback(name, handler)` | The resource's own page in that game, without going through the server. A callback registered here is answered here |
| `OnMessage(function(data) end)` | What `task:send(data)` sends |
| `Report(data)` | Sends `data` to the task's `onReport`. At most 16 KiB; at most 30 reports a second in a game, all functions together; past that it returns `false` and the report is dropped |
| `GetGameTimer()`, `GetHashKey`, `GetModelKey`, `json`, vectors, `print` (to the player's `framework.log`) | As in scripts |
| Other in-game functions of the resource | By the global name that holds them on the server (`Helper = InGameFunction(...)`, then `Helper(x)` inside another one) |

That is all a function has in the game: no events, no files, no network, nothing of
another resource. What it returns goes back to the server; so do arguments, messages and
reports, as JSON (tables, strings, numbers, booleans, vectors).

- **Write it in the script.** The function's text is what the game gets (never compiled
  code), so it must be written in a script of the resource. An error in it names your
  script's file and line, in the player's game and on the server console.
- **Values go in as arguments.** The function runs in the player's game, where the server
  script's variables are not. One that uses a local variable of the script is refused when
  the resource starts, naming the variable: pass the value to `run` instead. A global the
  function reads that the game will not have is a warning on the console.
- **It is a thread.** It runs like `CreateThread`, from the next frame: loop with `Wait`
  for something that lasts, return for something that ends. There are no other modes.
- **A task always ends**: with what the function returned; or failed, when the function
  errors, goes past its limits, the player leaves, the resource stops, or it is cancelled.
  Every failure that is not a leave, a stop or a cancel is on the server console.
- **Limits**, the same sandbox as legacy client scripts: 16 MiB a resource in a game,
  100,000 instructions between two `Wait`s, 2 ms a frame for all of them; a function past
  one fails, and the game goes on. A resource defines at most 256 functions (1 MiB of
  text together, 64 KiB each), has at most 64 runs going in one game and 4,096 in all.
- **Trust.** A report, and what a function returns, come from the player's game, which the
  player controls. Show and do with them; decide money, items and permissions on the
  server.

ROME VI's own in-game functions, for what most resources need:

| Function | Does |
|---|---|
| `Preload(player, { models = {...}, animDicts = {...}, collision = vector3(...), timeout = 10000 })` | Requests each and returns a task that ends when all are loaded (or fails after `timeout` ms naming what did not load). A model is its name or its 64-bit model key (`GetModelKey`) |
| `RegisterKeyMapping(command, description, 'keyboard' or 'mouse_button', key)` | In every game, a press of `key` raises the server event `command` with `source` the player. A `command` starting with `+` raises `+command` on press and `-command` on release |
| `DisableControls(player, controls, pad)` | Disables the game's controls (their hashes, or names hashed with `GetHashKey`) every frame until the task is cancelled; `-1` for everyone |

```lua
RegisterKeyMapping('+radio', 'Talk on the radio', 'keyboard', 'CAPITAL')
AddEventHandler('+radio', function() print(GetPlayerName(source) .. ' keys the radio') end)
AddEventHandler('-radio', function() print(GetPlayerName(source) .. ' lets go') end)
```

`examples/resources/[examples]/hud-demo` is a complete small resource: a HUD page fed by an
in-game function.

## Discord Rich Presence

Players who run Discord see ROME VI on their profile (the launcher's "Show what I'm
playing on Discord", on by default). On your server it shows, with no work from you,
the server's name, "Playing online" with the player count (3 of 32), how long they
have played, and a **View server** button to the server's page on the portal.
Server scripts can replace any part of it, for everyone or for one player:

| Function | Sets |
|---|---|
| `SetDiscordAppId(player, id)` | Your own Discord application: its name shows as "Playing ...", and the images name its assets |
| `SetDiscordRichPresenceDetails(player, text)` | The first line (default: the server's name) |
| `SetRichPresence(player, text)` | The second line (default: "Playing online") |
| `SetDiscordRichPresenceAsset(player, key)` | The large image: an asset key of the application, or an `https://` image address |
| `SetDiscordRichPresenceAssetText(player, text)` | The large image's hover text |
| `SetDiscordRichPresenceAssetSmall(player, key)` | The small image |
| `SetDiscordRichPresenceAssetSmallText(player, text)` | The small image's hover text |
| `SetDiscordRichPresenceAction(player, index, label, url)` | Button `0` or `1`: a label and an `https://` address; `nil, nil` removes it |
| `ClearDiscordRichPresence(player)` | Removes everything this resource set for `player` |

`player` is a player's id (`source`) or `-1` for everyone, now and later. A player's
own values win over everyone's; between resources, the later name in alphabetical
order wins a field both set. `nil` or `""` clears a field. The names follow FiveM's
client functions, with the player first because they run in server scripts.

```lua
-- Everyone: the server's own lines and a link to its Discord.
SetRichPresence(-1, "Roleplay in Vice City")
SetDiscordRichPresenceAction(-1, 0, "Join our Discord", "https://discord.gg/example")

-- One player: their job, as a small picture from your own application.
SetDiscordAppId(-1, "123456789012345678")
SetDiscordRichPresenceAsset(-1, "logo")
AddEventHandler("job:changed", function(player, job)
  SetRichPresence(player, "On duty: " .. job)
  SetDiscordRichPresenceAssetSmall(player, job)        -- an asset named like the job
  SetDiscordRichPresenceAssetSmallText(player, job)
end)
```

Rules, checked when you call (a broken one raises an error naming it):

- Texts are 2 to 128 characters, without control characters.
- An application id is the 17 to 20 digits shown at discord.com/developers/applications.
  With your own application, upload its art under Rich Presence › Art Assets; ROME VI's
  logo is not one of its assets, so set your own large image.
- Images are asset keys (letters, digits, `_`, `-`, `.`) or `https://` addresses, at most
  256 characters.
- Up to two buttons; a label is 1 to 32 characters, an address `https://` and at most
  512 characters. Discord shows buttons to others, never to the player themselves.

Setting a value costs nothing on the server; the player's launcher reads it every two
seconds and sends a change to Discord at most once every 15 seconds, the latest one
winning (Discord's own limit). A player's values go when they leave and a resource's
when it stops, and whatever is left unset is ROME VI's again.

## Persistence and shared world

Every database lives in the `db` folder beside `server.cfg`, under fixed names:

| File | Belongs to | Holds |
|---|---|---|
| `db/profiles.redb` | the server | player profiles, sign-in keys, bans |
| `db/world.sqlite` | the server | the shared world: clock and weather (vehicles are not saved: see [Vehicles](#vehicles)) |
| `db/framework.sqlite` | your resources | what Lua resources save (KVP, characters, money) |

Back up the `db` folder while the server is stopped (or use an SQLite-aware
backup). The world stores its own identity and clock/weather configuration.

The shared world's population (`set world_population`)
and the fights between players' worlds (hostiles, hits, whose game runs the
police) left with protocol 12. An old `set world_population` line is ignored
with a warning; remove it.

`endpoint_add_udp` enables authenticated, sequenced datagrams for players' state
and the shared vehicles (their games' syncs and the server's views) on the specified UDP port. The client negotiates this lane over TCP; its session
credential authenticates packets and its TCP peer IP pins the source.
Reconnect rotates the credential. Individual packets stay under 1200 bytes;
larger views are bounded fragments, and incomplete/old frames are discarded.
Sending backs off with delay/loss, and a three-second outage restores the reliable
fallback. Login, resources, events, pages, character saves and economy remain on
TCP; what the server sends a player on its own (events, page messages, natives)
comes over that player's push stream, the moment the server has it. This
authenticates datagrams; it does not add transport encryption to the legacy
TCP gameplay connection.

A successful dedicated server build is not proof of working in-game play.
Weather hash zero explicitly means unconfigured native weather.
Native character appearance/spawn and hiding the single-player missions online
are also unfinished.

What a character looks like is a ped model your resources choose; no ped (Jason,
Lucia or any other) is special to the server. Native model switching is still
being repaired.

## Discovery

The portal runs the server list and hands out the launcher and the game: a licensed server
is listed there through its license heartbeat. Set `directory_endpoint` to also advertise an
account-backed server to another directory; the directory verifies the public game endpoint
before listing it. Every server signs players in with their portal account; characters and
each server's economy remain separate.

A server no longer runs a server list for others or hands out downloads. The central host's
`set master_directory`, `set launcher_files` and `set game_files` lines are ignored with a
warning (`server.cfg: master_directory was removed ...`); remove them.
