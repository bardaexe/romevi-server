# Hosting a ROME VI server

ROME VI is a multiplayer mod with a single mode, free roam: players join a server, up to its
player limit, and roam the map using the resources its owner adds. Every server has its own
world and its own player database. Resources' Lua runs on the host: a joining player downloads
only the files of resources' pages, while the scripts, their data files and the databases stay
on the server. The files a game keeps in its cache are checked against content hashes the
server provides.

## Start a host

Download the server for your system (Windows or Linux) from the Downloads page of the
ROME VI portal (https://portal.romevi.net/downloads) and unpack it. On Linux, run
`chmod +x romevi-server`. New versions appear there; to update, stop the server, replace
the `romevi-server` program with the new one and start it again (your `.toml` files,
resources and databases stay as they are). The server also does it by itself: it looks for a newer build
each time it starts and installs it, so one that keeps running stays on its build until you restart it
(https://docs.romevi.net/owners/updating). The server also comes as a container image,
`ghcr.io/bardaexe/romevi-server` (https://docs.romevi.net/owners/docker).
For hosting panels there are pages of their own: Pterodactyl
(https://docs.romevi.net/owners/pterodactyl) and AMP (https://docs.romevi.net/owners/amp).
Run `romevi-server init --directory .` (Windows: `./romevi-server.exe init`).
It writes `server.toml`, `permissions.toml` and `secrets.toml`, and `resources/spawnmanager`, the resource that
puts players into the world; what is already there stays as it is.
Create a server on the portal (Servers > New server) and put its license key in
`secrets.toml` (`license_key = "romevi_sk_..."` under `[server]`): a server does not start without
one. Then start `romevi-server` (Windows: open `romevi-server.exe`). It reads
`server.toml` from the folder it runs in, or else from next to the program;
`romevi-server serve --config <file.toml>` reads another, and `romevi-server check` says what is
wrong with the files without starting anything.

The example file listens on this PC only (loopback) until you change `listen` under
`[network]`. The
server listens on that one UDP port and on nothing else, no TCP: open it in the host's firewall
and in your provider's, and forward it on your router. Playing
online always takes a ROME VI portal account and a live launcher session; there is no shared
password to set.
Players sign in on the portal (its own OAuth 2.0 server); the launcher then asks
the portal for a one-minute join ticket for this server, signed by the portal and
naming this server's sign-in key, and the server checks it against the portal's
published keys (`/api/v1/oauth/jwks`). The server never sees a password or a
token that works on the portal, and a ticket for another server is refused. The
keys are fetched on start and kept in the account database, so the server still
signs players in if it restarts while the portal is down. Players come from
`https://portal.romevi.net`. `romevi-server auth-key` prints the server's sign-in key (the
launcher can also get it from the server); run it only while the server is stopped.

Registering an account never makes anyone an administrator.

Only one process at a time can open an account database. To run several servers, give each its
own folder (its own `server.toml`, `resources` and `db`) and its own address. Each signs
players in through the portal, and a player's profile id is the same on all of them.

`max_players` under `[server]` sets the player limit (1 to 2048, 8 when not set). What more players cost is measured under
[Shared streets](#shared-streets); every setting is listed under [Settings](#settings).

## What the server does and what resources do

The server has no gamemode or framework built in: chat, characters, jobs, money and
spawn points are all resources. Resources are written against ROME VI's scripting API:
classes (`Player`, `Vehicle`, `Bucket`...), groups (`World`, `Nui`, `Command`...) and hooks
(`Player.OnSpawned(fn)`). The server gives them these:

- **Free roam.** The game's own story never runs on a server. Once a player is in
  control, their game ends every game script but ROME VI's, and keeps doing so; only
  then does it tell the server, and only then does the server put the player in its
  world (others see them, resources can spawn them). A game that has not reached free
  roam within 5 minutes of joining is removed and its slot freed (the console logs it).

- **Spawning.** Players are hidden until a resource spawns them:
  `player:Spawn(position, heading)` (heading in degrees; a `Vector4`'s `w` works too). The
  server orders the player's game to put the player there; the game does, and confirms with
  the spawn's one-time token. Only then is the player shown, and resources hear
  `Player.OnSpawned`. A wrong, old or reused token is refused; reconnecting needs a new
  spawn. `player:Despawn()` hides the player again.
- **Permissions.** ACEs and principals: see [Permissions](#permissions-aces-and-principals).
  The server's owner (the portal account holding the license) is always in `group.admin`,
  which may run every command; `permissions.toml` adds others: their
  `"identifier.account:<portal account id>"` in `members` under `[permissions.group.admin]`.
  `player:IsAdmin()` tells resources whether a player is in `group.admin`.
- **Commands.** The server's own commands (`kick`, `ban`, `stop`...) and the ones
  resources register run from the console, and for players through a resource: there is
  no built-in chat. A chat resource's page sends what the player typed to its server
  script, which runs it as that player with `player:RunCommand(line)`. See
  [Commands of your own](#commands-of-your-own).
- **Variables.** `Server.GetSetting(name, default)` reads what `[variables]` in
  server.toml and the console's `set` say, and the server's own settings.
- **Teleports.** `player:SetPosition(position)` moves a player: the server orders their
  game to, and it does.
- **Other players.** Each game sends its player's state 40 times a second (`sync_rate`; place,
  movement, model, vehicle and seat, weapon, health, aim) and is sent the players within
  250 m, as compact binary deltas. Each player near you appears in your game as a
  stand-in that the game cannot hurt or push around on its own.
- **Vehicles.** Vehicles are shared: everyone sees the same car in the same place, its
  driver's game drives it, and the server decides who sits where. Resources create, delete,
  lock and move them, and may refuse a seat or a car. See [Vehicles](#vehicles).
- **The world.** Every game follows the server's clock and weather (unless you let resources
  set the main world's: `world.resources_set_weather_time = true`), has no police, and
  has as many people and cars in the streets as you set:
  `world.population_crowd = 0.5` and `world.population_traffic = 0.5` (0 to 1.5; 1, the
  default, is the game's own density). On your server these replace each player's own
  density setting. A change reaches every game within a few seconds. The streets are
  shared: every player sees the same pedestrians and traffic ([Shared streets](#shared-streets)).
- **Telemetry.** Each player's game records what they do (positions, actions, shots, the
  server's orders) and sends it straight to the ROME VI portal, where it is kept 90 days
  for future anti-cheat work; it never passes through your server and you cannot read it.
  Neither you nor your players can turn it off; players accept it in the launcher before
  their first join. A server in development mode sends none.
- **Pages.** A resource's HTML page is drawn over each player's game, and its server
  script talks to it: `Nui.Send(player, data)`, `Nui.SetFocus(player, focus, cursor)`,
  `Nui.OnCallback(name, fn)`. See [Pages over the game](#pages-over-the-game).
- **Game natives.** A server script runs any of the game's script natives in a player's
  game: `player.Native.Entity.SET_ENTITY_HEADING(player, 90.0)`. See
  [Game natives](#game-natives).
- **In-game functions.** Lua the server script writes and runs in a player's game, frame
  by frame, for what must happen there (a HUD, a marker, a key): `InGameFunction(fn)`
  defines one, and `fn:Run(player)` runs it. See [In-game functions](#in-game-functions).
- **Discord.** `Discord.SetPresence` sets what a player's Discord profile shows while
  they play here. See [Discord Rich Presence](#discord-rich-presence).

### Fights between players

The server is the referee. A player's game reports each shot or blow with what it hit; the
server judges the hit against where the target was when the shooter saw it, looking back at
most `hit_rewind_ms` (200 by default, at most 1000), so a shooter on a slow connection is not
punished for it within that limit. It takes the damage from its weapon table, applies your
rules, lowers the health it keeps and orders every game concerned to show it. At zero the
player is dead until a resource spawns them again (`player:Spawn`). A game never names an
amount, and a stand-in cannot be hurt in the game that shows it.

```toml
[combat]
hit_rewind_ms = 200
```

The weapon table gives each hit points of a 100-point health bar (scaled to the victim's own
maximum): unarmed 8, melee 20, pistol 25, revolver 45, SMG 18, shotgun 60, assault rifle 25,
tactical rifle 30, sniper 90, machine gun 22, launcher 100, thrown 50, special 30, and 20 for a
weapon it does not know. Fists and melee weapons reach 3.5 m.

What resources set, from a server script:

| Call | Does |
|---|---|
| `Fight.SetWeaponDamage(weapon, damage)` | A weapon's damage in points of 100 (0 to 1000); `nil` goes back to the table. `weapon` is its `WEAPONSPEC_` name or its 32-bit hash |
| `Fight.SetFriendlyFire(enabled)` | Whether players on the same team hurt each other (on by default) |
| `player:SetTeam(team)`, `player:GetTeam()` | A player's team (a name); `nil` for none |
| `player:GetHealth()` | The health the server keeps, in the game's units |
| `player:SetHealth(health)` | Sets it (the game's units, at most the player's maximum), at once and past the regeneration limit; ordered to the games as damage is. At 0 the player dies (nobody's kill, `Player.OnDied` follows). A dead player is refused with `false, 'dead'` (`player:Spawn` brings them back) |
| `player:SetArmour(armour)`, `player:GetArmour()` | Their armour, 0 to 100. The server keeps it and their game applies it, again after each spawn; a death takes it (0 until set again) |
| `player:GiveAmmo(weapon, rounds)`, `player:RemoveAmmo`, `player:SetAmmo`, `player:GetAmmo(weapon)`, `player:GetAllAmmo()` | Their rounds, which the server holds by kind of ammunition |
| `player:GiveWeapon(weapon)`, `player:RemoveWeapon()`, `player:GetWeapon()` | The one weapon the server gives them, again after each spawn |

A rule belongs to the resource that set it last, and goes back to the default when that resource
stops (a weapon's damage to the table, friendly fire on, its teams removed); rules its
`Resource.OnStopping` handler sets are not taken.

And what they hear:

| Hook | Handler gets |
|---|---|
| `Player.OnDamaged(fn)` | `(player, hit)`: `hit.attacker`, `hit.weapon`, `hit.damage`, `hit.health`, `hit.bone`, `hit.part`, `hit.cause` |
| `Player.OnDied(fn)` | `(player, death)`: `death.killer`, `death.weapon`, `death.bone`, `death.part`; `killer` is `nil` when the player's own world killed them (a fall, drowning), or else the last player (or ped) who hit them in the 10 seconds before |

`examples/resources/[examples]/arena` is a team deathmatch on these: two teams, no blasts at
each spawn, friendly fire off, one weapon made stronger, and respawns a few seconds after a death.

The checks are sanity, not anti-cheat: the hit point must be near the target then, the shot's
ray must pass near it and leave near the shooter, a blow must land within reach, and no game
may shoot more than 30 times a second. Walls are not checked.

**Game hooks.** A game reports its player's hits, and the explosions, launches and fires that
start in it, only with its engine hooks on (they are, unless `ROMEVI_GAME_HOOKS=0`). Each game tells the server whether its hooks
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

A vehicle comes into the world two ways: a resource creates it (`Vehicle.Create`), or a player
drives off in a car from the streets and their game proposes it, which the server accepts
unless a resource refuses (a player brings in at most 4 at a time; the server keeps at most
4096). A seat is asked for by the player's game and given by the server: it must be free, the
doors unlocked, the player within 10 m, and no resource may refuse it. Collisions are the
game's: shared cars crash into each other and into players. The native `_SET_ENTITY_GHOSTED`
turns that off for one vehicle (see below).

A vehicle's health, and whether it is a wreck, are its simulating game's word: that game's
physics damages it, and its reports carry the result. When it explodes there, that game
reports the explosion (see below) and the vehicle is a wreck for every game (a game without
hooks keeps showing its copy whole); the server computes no damage to vehicles itself. The other
games' copies cannot be hurt there (they are invincible, and with the hooks on the hooks keep
damage and fire off them too), but still crash into what they meet.

A vehicle nobody sits in, with no player within 300 m, is abandoned; after
`vehicle_abandon_seconds` (600 by default, `0` never) it leaves the world.
`vehicle:SetLifetime(mode)` changes that per vehicle: `'resource'` as just said, and also when
the resource that made it stops (the default); `'creator'` also when the player who brought it
in leaves the server; `'forever'` never (until a resource deletes it). The server keeps no
vehicle across a restart but the ones players own (`PersonalVehicle`, by portal account, in
`db/world.sqlite`; the example resource `garage`). Keeping any other is the resources' business (the
valet example below saves its parked cars in its own storage).

```toml
[world]
vehicle_abandon_seconds = 600
```

What resources call, from a server script. A vehicle is a `Vehicle` object, and every
parameter that takes one takes its id too. A `Player` is accepted wherever a ped of their game
is wanted:

| Call | Does |
|---|---|
| `Vehicle.Create(model, position, heading)` | Brings a vehicle into the world at rest; returns it. `model` is the model's name (`'airbus'`) or its 64-bit model key (`Hash.Model(name)`, what `vehicle.Model` gives), never `Hash.Of` of the name. Raises when the server or the resource is at its entity limit, or the place is off the map |
| `vehicle:Delete()` | Takes it out of the world; whoever sat in it is out. `false` if it was gone |
| `vehicle:Exists()` | Whether it is still in the world |
| `Vehicle.All()`, `Vehicle.Get(id)`, `Entity.Get(id)` | Every vehicle; the vehicle of an id (`Entity.Get` gives a vehicle, ped, object or pickup as an object of its own class) |
| `vehicle.Id`, `vehicle.Kind`, `vehicle.Model` | Its id, `'vehicle'`, and its 64-bit model key (`== Hash.Model('airbus')`) |
| `vehicle:GetPosition()`, `vehicle:SetPosition(position)` | Where it is, as a `Vector3`; moving a vehicle puts it there in every game, its driver's included |
| `vehicle:GetHeading()`, `vehicle:SetHeading(degrees)` | Its heading |
| `vehicle:GetVelocity()`, `vehicle:SetVelocity(velocity)`, `vehicle:GetSpeed()` | Its velocity in metres a second |
| `vehicle:GetEngineHealth()`, `vehicle:SetEngineHealth(health)` | Engine health, -4000 to 1000 |
| `vehicle:GetBodyHealth()`, `vehicle:SetBodyHealth(health)` | Body health, 0 to 1000 |
| `vehicle:IsEngineOn()`, `vehicle:SetEngineOn(on)` | Its engine |
| `vehicle:Destroy()`, `vehicle:IsDestroyed()` | Wrecks it (no health left, engine off); resources hear `Vehicle.OnDestroyed` |
| `vehicle:SetLocked(locked)`, `vehicle:IsLocked()` | A locked vehicle's seats are refused to anyone outside it |
| `vehicle:SetRadioStation(station)`, `vehicle:GetRadioStation()` | The station every game near plays: a station's name or hash, `'off'`, `'server'` (the server's own), or nil |
| `vehicle:GetOccupant(seat)` | The player or ped in that seat (`-1` the driver's, `0` to `15` the passengers'), or `nil` |
| `player:GetVehicle()`, `player:GetSeat()` | The vehicle the player sits in (`nil` none), and the seat |
| `player:PutInVehicle(vehicle, seat)` | Seats the player there at once (whoever had the seat is put out; no lock or distance stops it); their game does it |
| `player:LeaveVehicle()` | Takes them out; their game does it |
| `vehicle:GetSimulator()` | The player whose game simulates it, or `nil` |
| `vehicle:GetCreator()` | The player who brought it in, or the name of the resource that created it (`nil` for one of the [shared streets](#shared-streets)' own) |
| `vehicle:IsFromStreets()` | Whether it is one of the streets' own |
| `vehicle:SetLifetime(mode)` | `'resource'`, `'creator'` or `'forever'`, as above |

Every change a resource makes is the server's word: the simulating game takes it up, and
reports it had before the change are dropped.

What resources hear. A handler of the first two that returns `false` refuses; the player's game
is told:

| Hook | Handler gets |
|---|---|
| `Vehicle.OnProposed(fn)` | `(player, proposal)`: `proposal.model`, `proposal.position`, `proposal.heading`: a car from the streets their game wants to share |
| `Vehicle.OnEntering(fn)` | `(vehicle, player, seat)`: they ask for that seat |
| `Entity.OnCreated(fn)` | `(entity, creator)`: the player who brought it in, or the name of the resource that made it |
| `Vehicle.OnEntered(fn)` | `(vehicle, player, seat, fromSeat)`; `fromSeat` the seat they moved from in the same vehicle, if any |
| `Vehicle.OnLeft(fn)` | `(vehicle, player, seat)` |
| `Entity.OnSimulatorChanged(fn)` | `(entity, simulator, previous)` |
| `Vehicle.OnDestroyed(fn)` | `(vehicle)` |
| `Entity.OnRemoved(fn)` | `(entity, reason)`: `'deleted'`, `'abandoned'` or `'owner-left'` |

A native call may name a vehicle, and each game runs it on its own copy of that vehicle (a game
that has no copy, because the vehicle is far from its player, does not make the call). Ghosting
is one native, sent to every player's game:

```lua
Command.Register('ghost', function(player)
    if not player then return end
    local vehicle = player:GetVehicle()
    if not vehicle then return end
    for _, other in ipairs(Player.All()) do
        other.Native.Entity._SET_ENTITY_GHOSTED(vehicle, true)
    end
end)
```

A game that comes near the vehicle later makes its copy then; call it again for it.
`examples/resources/[examples]/valet` does: `/park` keeps a car across restarts in the
resource's storage, `/lock` locks it to its owner (a refused `Vehicle.OnEntering`),
`/ghost` ghosts it, and no cars may be brought in near the spawn (a refused
`Vehicle.OnProposed`).

### Explosions, projectiles and fire

The server decides these too. The game where something explodes (a grenade, a rocket, a car, a
gas pump), where a player launches a rocket or throws a grenade, or where a fire starts, reports
it. The server checks it (the player is in the world, the place is near them, a detonation is no
farther from its launch than the projectile could fly, at most 20 reports a second), applies
your rules, and orders every other game in range to show it: explosions within 400 m, launches
to the games near the projectile's path (which fly a copy), fires within 250 m. Each game
spreads its own fire. Only games with their hooks on report (see
[Fights between players](#fights-between-players)).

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
nobody is for a car or gas pump going off by itself. With friendly fire off teammates spare
each other (a player's own grenade
still hurts them). The damage goes out as the same orders and hooks as a hit, with `hit.cause`
`'explosion'` or `'fire'`.

The types are numbered as the previous game's `explosionType` (0 grenade, 1 grenade launcher, 2
sticky bomb, 3 molotov, 4 rocket, 5 tank shell, 7 car, 9 petrol pump, 21 tear gas, 23 gas
canister, ...): this build's own list has not been checked yet.

What resources set and do, from a server script:

| Call | Does |
|---|---|
| `World.SetExplosionAllowed(type, allowed)` | An explosion type allowed or not; `'all'` for every type (and forgets each type's own setting) |
| `World.SetExplosionDamage(type, damage, radius)` | A type's damage at the centre (0 to 1000 points) and the radius it reaches (0.5 to 100 m, `nil` keeps the table's); `nil` damage goes back to the table |
| `World.SetProjectileAllowed(weapon, allowed)` | A launcher or thrown weapon (its `WEAPONSPEC_` name or 32-bit hash, or `'all'`) allowed or not |
| `World.SetFireAllowed(allowed)` | Fires players' games start, and their word that their player burns |
| `World.AddNoBlastZone(name, position, radius)` | A circle on the ground (any height) where no explosion, launch or fire is taken |
| `World.RemoveNoBlastZone(name)` | Removes it |
| `World.CreateExplosion(position, type, { scale = 1, owner = player })` | An explosion of the server's (scale 0 to 4, 1 by default), shown in every game in range and hurting as any other; `owner` is the player blamed |
| `World.StartFire(position, owner)` | A fire on the ground |
| `player:SetOnFire(owner)` | Sets a player alight |

As for fights, a rule belongs to the resource that set it last and goes back to the default when
that resource stops; an explosion or fire it ordered stays.

A report that is refused is shown only in the game that made it, and hurts no player. What
resources hear:

| Hook | Handler gets |
|---|---|
| `World.OnExplosion(fn)` | `(explosion)`: `type`, `position`, `scale`, `owner`, `weapon`, `projectile`, `vehicle`, `reporter`; `owner` the player blamed or `nil`; `projectile` true when it was a launch's detonation; `reporter` the player whose game reported it (`nil` for the server's own) |
| `World.OnProjectile(fn)` | `(player, projectile)`: `id`, `weapon`, `position`, `velocity`: the launch, its place and velocity |
| `World.OnFire(fn)` | `(fire)`: `position`, `owner`, `player`, `vehicle`, `weapon`, `reporter`; `player` the player set alight, or `nil` for a fire on the ground |

`Player.OnDamaged`'s `hit.cause` is `'explosion'` or `'fire'` (`nil` for a hit), and its
`hit.attacker` is `nil` when nobody is blamed. The arena example keeps its spawns free of all of
it, weakens grenades, forbids tear gas, and drops a rocket in the middle now and then.

A report may name a shared vehicle: only the game that simulates it may report its explosion or
its fire (others are refused). Its explosion makes it a wreck, and resources hear
`Vehicle.OnDestroyed` as for `vehicle:Destroy()`; `World.OnExplosion` and `World.OnFire` carry
it as `vehicle`. A vehicle that is wrecked in its simulating game without a reported explosion
(its game's reports show it wrecked) raises `Vehicle.OnDestroyed` too.

**Which games and servers talk.** A game and a server talk only when both speak the same
protocol: this server speaks protocol 20 (one QUIC connection a game on the server's UDP port;
players' state and shared vehicles, peds and objects as binary views in datagrams, the server's
orders to a game as typed packets on its push stream, fights, explosions, projectiles and fire,
resources' pages, and the game's own interactions, menus and notices for resources; no script
is sent to a game). A game of protocol 16 or older cannot reach it at all (it speaks TCP), and
any other version from 17 on is refused at the join with `ERROR version`. Protocol 20 needs the
game build made from the same framework commit: a protocol 19 game cannot join this server.

### Peds and objects

Resources create peds (NPCs) and objects (props, doors, pickups) on the server, and every player
shares them: they live in the same registry as vehicles, with ids from 1048576, a simulating
game, generations and removal. The streets' own pedestrians and cars are shared too, but they
come from the players' games, not from resources ("Shared streets" below).

**Peds.** The game of the nearest player within 150 m simulates a ped and keeps it until that
player is 80 m away; a ped in a vehicle goes with the vehicle's game. That game moves it, runs
the order its resource gave, and reports where it is, its health and its death; the other games
show a copy that cannot be hurt there. Each game hears of the peds within 200 m (objects within
150 m, vehicles 250 m); when more change than one view can carry, each kind keeps its share
(vehicles 40 %, peds 35 %, objects 25 %).

The server keeps a ped's health (its simulating game's reports can only lower it). A player's
hit on a ped, and a ped's hit on a player or another shared ped (claimed by the game that
simulates the ped), are judged as hits between players are (see
[Fights between players](#fights-between-players)), against where the ped was: the weapon
table's points of a 100-point bar, scaled to the ped's maximum health. Friendly fire and the shot
rate apply; an invincible ped refuses every hit (code 10). Its death, by a hit, in
its own game (a fall, a fight between peds) or by `ped:SetHealth(0)`, is told to resources
(`Ped.OnDied`). A dead ped lies there for `ped_dead_remove_seconds` (60 by default, `0` for
ever), then leaves the world (`Entity.OnRemoved` with reason `'dead'`); a resource keeps one
with `ped:SetLifetime('forever')`. A ped's own game decides how it fights (aim, cover, when to
shoot); the server decides what its hits do.

**Objects.** A prop is physical (the nearest game simulates it) or frozen
(`object:SetFrozen(true)`; nobody simulates it). A door of the map is put under the server's
lock by name: `Door.Add(name, model, position)` takes the door of that model near that point,
and `door:SetLocked(true)` locks it for every game near it. A resource's door names are its own.
A pickup is an object a player takes by walking to it: their game claims it, the server checks
they are in the world, alive and within 3 m, puts it to the resources (`Pickup.OnPickingUp`,
refused by a handler that returns `false`), and the first player it accepts has it. It is hidden
for everyone and comes back after its respawn time, or leaves the world without one. What a
pickup gives is the resource's to decide (`Pickup.OnCollected`).

**Limits.** A resource has at most `resource_entity_limit` entities (vehicles, peds and objects;
1024 by default) and `resource_ped_limit` peds (128) at once; the server at most 4096 in all.
Peds and objects stay until a resource deletes them (`entity:SetLifetime` works on them as on
vehicles). When a resource stops, everything it made leaves the world, its vehicles too, except
what it keeps by its lifetime: an entity it set to `'forever'` stays (until another resource
deletes it).

```toml
[world]
ped_dead_remove_seconds = 60

[resources]
entity_limit = 1024
ped_limit = 128
```

| Call | Does |
|---|---|
| `Ped.Create(model, position, heading)` | A ped with all its health. `model` here and in `Ped.CreateInVehicle`, `Object.Create`, `Door.Add` and `Pickup.Create` is the model's name or its 64-bit key (`Hash.Model(name)`), never `Hash.Of` of the name |
| `Ped.CreateInVehicle(model, vehicle, seat)` | A ped seated in a shared vehicle |
| `Ped.All()`, `Object.All()`, `Pickup.All()` | Every shared ped, object (pickups among them), pickup |
| `entity.Kind` | `'vehicle'`, `'ped'`, `'object'` or `'pickup'` |
| `ped:GetHealth()`, `ped:SetHealth(health)` | Its health; setting it is the server's word, 0 kills (nobody's kill). A dead ped stays dead (`false, 'dead'`) |
| `ped:GetMaxHealth()`, `ped:SetMaxHealth(max)` | Its maximum (200 by default, 1 to 1000) |
| `ped:GetArmour()`, `ped:SetArmour(armour)` | Its armour (0 to 100) |
| `ped:SetInvincible(on)`, `ped:IsInvincible()` | No hit is taken on it |
| `ped:IsDead()` | Dead or dying |
| `ped:GiveWeapon(weapon)`, `ped:RemoveWeapon()`, `ped:GetWeapon()` | The weapon it holds (one). The game knows a weapon by its `WEAPONSPEC_` name (`'WEAPONSPEC_PISTOL_SERVICE_DEFAULT'`) or that name's hash (`Hash.Of`); a weapon taken away stays with the ped in the games |
| `ped:SetFrozen(on)`, `object:SetFrozen(on)`, `IsFrozen()` | A ped that does not move, or a prop nobody simulates |
| `RelationshipGroup.Create(name)`, `RelationshipGroup.Get(name)` | A group (`group.Name`, `group.Hash`); players are in `'PLAYER'` |
| `group:SetFeeling(other, feeling)`, `group:GetFeeling(other)`, `group:ClearFeeling(other)` | How `group` feels about `other`, one way: `'companion'`, `'respect'`, `'like'`, `'neutral'`, `'dislike'` or `'hate'` |
| `ped:SetGroup(group)`, `ped:GetGroup()` | Its group (a group's name makes one when there is none) |
| `ped:StandStill()`, `ped:ClearTask()` | It stands |
| `ped:Wander()` | It wanders |
| `ped:GoTo(position, speed)` | It goes to a point (speed 1 walks, 2 runs) |
| `ped:Follow(target, distance, speed)`, `ped:FollowAtOffset(target, offset, speed)` | It follows a player, a ped or a vehicle |
| `ped:EnterVehicle(vehicle, seat)` | The seat is its at once (refused with `'taken'` when someone has it); it gets in |
| `ped:LeaveVehicle()` | It gives the seat up and gets out |
| `ped:PutInVehicle(vehicle, seat)` | Seated at once |
| `ped:PlayAnimation(dictionary, name, { duration = 5000, flags = 1, aiFlags = 0 })` | An animation of the game's: dictionary and clip names, the game's own animation flags (`eAnimFlags`: looping 1, hold the last frame 2, not interruptable 4, additive 8; the previous game's values are not translated), a duration in ms (the clip's own length when left out), and the game's second flag set, the animation task's (`eTaskAnimationAiFlags`; 1 plays it as the secondary task; 0 if left out). The blends are the game's own |
| `ped:Attack(target)` | It fights a player or a ped |
| `ped:GetTask()` | Its task's name, number, and whether it ended |
| `Object.Create(model, position)` | A physical prop |
| `Door.Add(name, model, position)` | Puts the map's door of that model near that point under the server's lock, unlocked. Adding a name again moves that door and unlocks it |
| `Door.Get(name)`, `Door.All()`, `door:Remove()` | This resource's door of a name, all of them; gives a door back to the game (the game's door stays as the map has it) |
| `door:SetLocked(locked)`, `door:IsLocked()` | Locked or unlocked, for every game near it |
| `Pickup.Create(model, position, respawnMs)` | A pickup; without a respawn (or 0) it goes once taken. Milliseconds, at most a day |
| `pickup:IsAvailable()` | It is there to take |

`Delete`, `Exists`, `GetPosition`, `SetPosition`, `GetHeading`, `SetHeading`, `GetSimulator`,
`GetCreator`, `GetBucket`, `SetBucket` and `SetLifetime` are `Entity` methods: peds, objects and
pickups have them as vehicles do, and `vehicle:GetOccupant(seat)` gives a ped as it gives a
player. An order's end is said by the ped's simulating game for the orders that end (going to a
point, getting in or out, an animation); standing, wandering, following and fighting go on until
another order. A new simulator starts the order again unless it ended.

| Hook | Handler gets |
|---|---|
| `Entity.OnCreated(fn)` | `(entity, creator)`; `entity.Kind` `'ped'` or `'object'` |
| `Ped.OnDamaged(fn)` | `(ped, hit)`: `hit.attacker` (a player, a ped or `nil`), `weapon`, `damage`, `health`, `bone`, `part` |
| `Ped.OnDied(fn)` | `(ped, death)`: `death.killer` (a player, a ped or `nil`), `weapon`, `bone`, `part` |
| `Ped.OnTaskEnded(fn)` | `(ped, task, number)`; `task` `'goTo'`, `'enterVehicle'`, `'leaveVehicle'`, `'animation'`... |
| `Vehicle.OnPedLeft(fn)` | `(vehicle, ped, seat)` |
| `Pickup.OnPickingUp(fn)` | `(pickup, player)`: return `false` to refuse |
| `Pickup.OnCollected(fn)` | `(pickup, player)` |
| `Pickup.OnRespawned(fn)` | `(pickup)` |
| `Entity.OnRemoved(fn)` | `(entity, reason)`; also `'resource-stopped'`, `'dead'` for a ped dead for `ped_dead_remove_seconds`, `'collected'` for a pickup without a respawn, `'unseen'` for one of the streets' own with nobody near, and `'bucket-closed'` for one of a closed routing bucket |
| `Entity.OnSimulatorChanged(fn)` | `(entity, simulator, previous)`, as for vehicles |

`examples/resources/[examples]/compound` puts three guards on patrol in their own group (they
hate players), a gate locked until the last guard falls, and two pickups nobody can take while
a guard stands; `/compound` sets it up again. Its positions are around one point of the map;
move them where you want it.

**What is not done in the game yet.** A ped's weapon is given with the game's own give task
and an animation played with its one animation native, whose argument block is mapped from the
game's code (docs/design/NATIVES-TRACED.md). Relationship groups are applied between
existing groups only (the game's `ADD_RELATIONSHIP_GROUP` takes its name in a form the framework
cannot pass). This build of the game has no door system of its own: a game finds a door by its
model and place (`GET_CLOSEST_OBJECT_OF_TYPE`, then `_GET_DOOR_FROM_ENTITY`), as
`docs/design/NATIVES-TRACED.md` describes. None of this has been tried in the game.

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
  its player: pedestrians, cars on the move, and parked and empty cars, each car with everyone in
  its seats. The server takes it unless another of its kind is within 2 m (a double), the cell
  or the game is full, or the server holds 2048 of them already (half the world's entities, so
  resources keep room). How full: `street_cell_peds` (12) and `street_cell_vehicles` (8) a cell,
  scaled by `population_crowd` and `population_traffic`; `street_player_peds` (48) and
  `street_player_vehicles` (32) for what one game simulates of them. People in a car count with
  the car: the pedestrian limits count pedestrians on foot, so a full bus is taken whole, and
  only the server's 2048 counts everyone. A parked car counts as a car. Both cell limits at 0
  (`streets.cell_peds = 0` and `streets.cell_vehicles = 0`) turn the sharing off everywhere,
  whatever a resource does to a routing bucket: each game's streets are its own.
- **A routing bucket without population** (`bucket:SetPopulationEnabled(false)`) has empty
  streets: its games spawn no pedestrians or traffic (every density 0), and each removes what
  its own population had already made there. Only the game's own pedestrians and cars go: never
  a player, a stand-in, a copy of a shared entity, or anything a resource or the server made, and
  nothing the game cannot tell apart from those. Nothing is shared there, so this holds with the
  sharing on or off.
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
  wrecks), not of their coming and going: there are many. `entity:IsFromStreets()` is `true`
  for one of them.
- **Keeping models out.** `Streets.SetModelAllowed(model, false)` keeps a model (its name, or
  the game's 64-bit model key) out of the streets, `Streets.SetModelAllowed(model, true)` lets it
  back; the refusal lasts while the resource runs (any resource refusing a model keeps it out).
  For a finer rule, register `Streets.OnProposed(fn)` and return `false`: it is asked for each
  pedestrian and car a game proposes, unless its model is refused already, with
  `(player, proposal)`: `proposal.model`, `proposal.kind` (`'ped'` or `'vehicle'`),
  `proposal.position`, `proposal.parked` (a car: nobody in it, its engine off, at rest) and
  `proposal.seat` (someone in a car: -1 the driver's seat, 0 and up the passengers'). It runs for every proposal, so keep the handler short, and leave it out
  when the model list is enough: with no handler nothing is asked. A refused car takes its
  people with it, and a refused driver or passenger its car. The proposing game deletes what
  was refused, so nobody sees it.

```lua
Streets.SetModelAllowed('airbus', false)
print('no airbus in the streets while this resource runs')
```

```lua
local airfield = Vector3(-990.0, -2700.0, 20.0)

Streets.OnProposed(function(player, proposal)
    if proposal.kind == 'vehicle' and proposal.position:Distance(airfield) < 30.0 then
        return false
    end
end)
```

```toml
[streets]
cell_peds = 12
cell_vehicles = 8
player_peds = 48
player_vehicles = 32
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
| 8 | all within 100 m, car parks and full cars | 160 | 340 µs | 88 µs | 5.4 % | 1.4 % | 11.6 KB/s | 20.0 KB/s | 282 | 275 |
| 32 | all within 100 m, car parks and full cars | 640 | 253 µs | 47 µs | 16.2 % | 3.0 % | 6.5 KB/s | 19.9 KB/s | 175 | 170 |
| 64 | all within 100 m, car parks and full cars | 1280 | 237 µs | 41 µs | 30.4 % | 5.3 % | 6.6 KB/s | 21.8 KB/s | 169 | 163 |
| 128 | all within 100 m, car parks and full cars | 2560 | 284 µs | 49 µs | 72.8 % | 12.6 % | 3.4 KB/s | 22.0 KB/s | 169 | 166 |

The last four rows propose parked empty cars and cars with a driver and three passengers instead
of pedestrians and single cars (measured on 2026-12-14): seated people make a crowd's streets
fuller (a full bus counts as one car against the cell's limits), and a sync costs about half as
much again; what a player receives stays near 22 KB/s.

The time is measured inside the server's sync handler and includes waiting for the world's
lock (the test drives the games from several threads on the same 8-thread desktop CPU); the
bytes are the syncs and views on the wire (as QUIC datagrams), not the
push stream's orders. A view is at most about one datagram (1000 bytes) of entities and lists at
most the 64 nearest players, so what a player receives levels off near 21 KB/s however many are
near; what a player sends is its own state and up to 16 reports of what its game simulates.
Limits seen: the streets' 2048 entities fill at 16 separate groups of players (more groups each
get fewer); a crowd's streets are as full as one game's population, since one game populates the
cells around it. One sync at a time holds the world's lock, so its share of the time ("lock
held") is the ceiling: at 128 players it is held 8 to 14 % of the time. A view is made after
the lock is let go, so the rest of a sync runs side by side on the CPU's cores. Servers above
128 players (`sv_maxclients` goes up to 2048) have not been measured: going by these figures,
the lock would be busy all of the time somewhere between about 900 and 1600 players.

The console's `status` shows what syncs cost on your server, and how much of it is under the
world's lock.

**How a game finds its population.** A player's game reads its own lists of pedestrians and cars
from memory four times a second, checks every entry against itself, and does nothing with a
list that does not add up (its log says why, once). It deals only with what the game itself
made for its streets: never a player, a stand-in, a copy of a shared entity, the player's own
car, or anything a resource or the server made.

**How they look.** A pedestrian's outfit and a car's dirt go with what a game shares, and the
other players' games dress their copies the same. A car's colours and plate, and a pedestrian's
other looks, are each game's own for now: the game offers no way to read or set them that the
framework knows.

**Not tried in the game yet.** All of it runs only in the game, and the game was not run while
it was built: the reading of the lists, which entries are the game's own population, how
deleting in other players' cells and emptying a routing bucket look, and whether outfits carry
over (the log counts the outfits put on and the ones the game refused). The game's log
(`framework.log`) writes a `census:` line a minute that shows whether the reading is right.

### Routing buckets

Resources keep worlds side by side on one server: routing buckets. Bucket 0 is the default
world: every player starts there, every entity a resource makes is there, its time and weather
are the server's (its clock and `world_weather`) unless the owner lets resources set them
(`world.resources_set_weather_time = true`; off, those calls raise, and turning it off gives bucket 0
back to the server at once; nothing a resource set is saved across a restart), and it never
closes. Any other bucket (1 to 4294967295) opens when a player or entity is put in it or a
resource sets one of its settings, starting with bucket 0's time, weather, clock speed and
stopped or running clock of that moment. In each bucket, separately: the players a game is
sent, voice, vehicles, peds, objects and pickups (seen, simulated, sat in and taken only by its
players), the street population, time and weather, and hits, explosions, fire and peds'
targets. An entity a player's game brings in is in that player's bucket.

A player moved to another bucket leaves their seat, hands what their game simulated to the old
bucket's games and stops burning; their game is sent the new bucket's time and weather at once
and drops the old bucket's players and entities. A bucket nobody has been in for
`routing_bucket_idle_seconds` (300; 0 never) closes as `bucket:Close()` closes it: its players
go to bucket 0 and its entities leave the world.

```toml
[world]
routing_bucket_idle_seconds = 300
```

| Call | Does |
|---|---|
| `Bucket.Get(number)` | The bucket of a number, the same object every time; every parameter that takes a bucket takes its number too |
| `player:SetBucket(bucket)`, `player:GetBucket()` | The player's bucket |
| `entity:SetBucket(bucket)`, `entity:GetBucket()` | A vehicle's, ped's or object's |
| `bucket:SetPopulationEnabled(on)` | Street population on (the default) or off; off, its street entities leave at once, its games' crowd and traffic are 0 and each game removes its own pedestrians and cars there (never what a resource or the server made) |
| `bucket:SetEntityLockdown(mode)` | `'inactive'` (the default), `'relaxed'` (no car a game drives in from traffic), `'strict'` (nor its street population) |
| `bucket:SetWeather(weather, seconds)`, `bucket:GetWeather()` | Its weather, by name (`'CLEAR'`) or hash, at once or over `seconds` (0 to 600; `world.weather_change_seconds` when left out) (bucket 0 only with `resources_set_weather_time`) |
| `bucket:SetTime(hour, minute)`, `bucket:GetTime()` | Its time of day, which runs on at its clock's speed (bucket 0 only with `resources_set_weather_time`) |
| `bucket:SetTimeFrozen(frozen)`, `bucket:IsTimeFrozen()` | Stops or starts its clock (bucket 0 only with `resources_set_weather_time`) |
| `bucket:SetTimeSpeed(speed)`, `bucket:GetTimeSpeed()` | How many times faster than real time its clock runs, above 0 to 1440 (30) (bucket 0 only with `resources_set_weather_time`) |
| `bucket:Close()` | Closes it (not bucket 0); `false` when it was not open |
| `Bucket.All()`, `bucket:GetPlayers()`, `bucket:IsOpen()` | The open buckets, 0 first; its players; whether it is open |

| Hook | Handler gets |
|---|---|
| `Bucket.OnClosed(fn)` | `(bucket)`: closed by a resource, or with nobody in it |
| `Entity.OnRemoved(fn)` | `(entity, reason)`; `'bucket-closed'` for an entity of a closed bucket |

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

A build that went out on the Release channel also becomes a GitHub release, by the last job of the same
run (`scripts/github-release.py`): the tag `server-build-<number>`, the portal's notes, its files for both
systems and `SHA256SUMS.txt`. The mod's workflow (`mod.yml`) does the same under the tag
`mod-v<version>`, with `romevi.dll` alone. The mod is always this repository's "Latest" and the server never
is, so `https://github.com/bardaexe/romevi-server/releases/latest/download/romevi.dll` stays the newest
mod. Dev builds get no GitHub release. The script takes everything from the portal and checks it, so when
that job fails nothing on the portal changes: "Re-run failed jobs" makes the release, and running it again is
safe. For a version published earlier: `python scripts/github-release.py <product> <version> <commit>`
(`--dry-run` shows what it would do).

## Resources and configuration

Resources run when `start` under `[resources]` in server.toml names them.

Resource folders can be grouped in **category folders**: a folder in `resources` whose name
is in square brackets is not a resource but holds resources, and categories can hold
categories.

```text
resources/
  [core]/
    spawnmanager/   "spawnmanager"
    chat/
  [gameplay]/
    [jobs]/
      taxi/         "taxi"
    shops/
  loading/          "loading"
```

A resource is named after its own folder, wherever that is (`"taxi"`, not
`"[gameplay]/[jobs]/taxi"`), so two folders of one name anywhere in `resources`
are refused, naming both, until one is renamed. `"[core]"` starts every resource
inside `[core]`, its nested categories included, in dependency order; the same works
for `ensure`, `start`, `stop` and `restart` on the console (`stop [gameplay]` stops dependants
first; a resource another running resource still needs keeps running and is reported).
A category that does not exist is an error naming it. Two categories of one name
(`[a]/[misc]` and `[b]/[misc]`) count as one. New folders are found by `refresh` and the
console's resource commands without a restart; Tab completes categories too.

Each resource folder has a `manifest.toml` naming its scripts, files and dependencies. It has
sixteen keys, no more:

```toml
# manifest.toml
description = "Jobs for players"
author = "Ana"
version = "1.0.0"

scripts = ["config.lua", "server/main.lua", "server/db.lua"]
files = ["data/items.json"]
dependencies = ["base"]
ui_page = "ui/index.html"
ui_sites = ["https://cdn.example.com"]
```

| Key | Takes |
|---|---|
| `scripts` | The resource's scripts (`.lua`), run on the server in this order when it starts; `require` finds them |
| `files` | Data the scripts read with `Resource.LoadFile`: `.lua`, `.json`, `.txt` and `.png` only. With `ui_page`, the page's files of any kind |
| `dependencies` | Resources that must start first, exactly once |
| `ui_page` | An HTML page drawn over each player's game (see [Pages over the game](#pages-over-the-game)) |
| `ui_sites` | The sites on the web the page may reach; none by default |
| `dui_pages` | HTML pages an in-game function may draw into the world |
| `gfx_movies` | Game movies an in-game function may show |
| `needs_mods` | Server mods the resource does not start without |
| `permissions` | What it wants of players, each with the reason they read before they join |
| `replace` | Files of `stream/` that stand in for the game's own assets of the same name |
| `data_files` | A `[[data_files]]` table for each data file: `file`, and in `as` the game file it stands in for |
| `maps` | Map placements: `.lua` files, placed when the resource starts |
| `compatible_mode` | `true` or `false` (the default): whether Pluto's own keywords (`class`, `new`, `switch`...) are plain names in the resource's scripts |
| `description`, `author`, `version` | Text for people; the console's `resources` shows the description |

A resource runs on the server and nowhere else. Its scripts decide what happens and tell
each player's game what to do: natives with [`player.Native`](#game-natives), pages with
[`Nui.Send`](#pages-over-the-game), what must run every frame with
[in-game functions](#in-game-functions), and the server owns the entities. Players are sent a
resource's page and nothing more: not its scripts, not its data `files`.

Every other key is an error that stops the resource, naming the key and its line, with the
closest key when there is one:

```text
resource  error: hud did not start: manifest.toml:1: unknown key 'scirpts' (did you mean 'scripts'?)
```

Dependencies start first, exactly once. Paths in `scripts` are written out in full: no
wildcards (only a page's `files` may be patterns, see [Pages over the game](#pages-over-the-game))
and no other resource's files (`@base/init.lua`; depend on the resource and use its exports with
`Resource.Import`). A folder without a manifest is not a resource.

Resources never stop the server. A resource that cannot load (missing folder or
file, broken manifest, a dependency that failed, a page past its limits) or
whose script fails on start is reported on the console and left out; the others
start normally, and players are never sent a resource that is not running.
`refresh` loads the list again the same way. The report says what is wrong, in which
file and on which line, for example:

```text
resource  error: chat did not start: manifest.toml:9: in `files`, `html/index.html` is not a .lua, .json, .txt or .png file; scripts and their data are only those. A page's files (HTML, CSS, JavaScript, images, fonts) go in `files` of a resource with `ui_page`
resource  error: jobs did not start: server.lua line 42: attempt to index a nil value (local 'job')
resource  error: shops did not start: it depends on `money`, which did not load: `scripts` names money.lua, which does not exist in resources/[core]/money
```

`resources` on the console lists each resource with the same reason.

`include`, above the first `[table]` line of server.toml, names other `.toml` files of its folder to
read first; the starter includes `permissions.toml`. A cycle of includes, a file outside the folder
or a key the server does not know stops the start, naming the file, the line and the column of every
mistake. On the console (and from a resource's `Command.Run`, when `command.exec` is allowed),
`exec file.toml` reads a file while the server runs and applies what counts at once: settings,
variables, permissions, boxes, and the resources of its list that do not run. What is only read at
start is named and left. Settings come only from these files and the console; the program takes none.
`start` under `[resources]` is the only start list; with an empty one the server starts without
resources. The `resources/` folder
is yours and is not tracked by git.

## License key and the server list

Create a server in the ROME VI portal to get its license key (shown once),
then write it in secrets.toml:

```toml
# secrets.toml
[server]
license_key = "romevi_sk_..."
```

On start the server opens a lease on the key and renews it every 30 seconds with
its player count. However it closes (`quit`, Ctrl+C, the window's close button, a
service stop) it stops its resources and releases the lease, so the portal lists it
as offline and its players' friends see them leave straight away. One key runs one
server at a time: if the last run crashed without releasing it, a new server on the
same key waits up to 90 seconds for the lease to end; a server whose lease is taken
over stops.
While licensed and listed, the server appears in the launcher's server list at
the address it connects from, on the port of `listen`, once the portal has reached it
there with its server key (below). Player slots are the server's `max_players`.

**The server key.** At its first start the server makes an Ed25519 key and keeps it in
`db/profiles.redb`; its fingerprint (64 hex) is the server key. The server reports it to the
portal with its lease, the portal lists it, checks it when it probes the server, puts it in the
join tickets it signs for the server (a ticket naming another key is refused with
`ERROR audience`), and gives it to the launchers that join; players' games connect only to a
server that proves it. `romevi-server server-key` prints it, the log shows it at start and
`status` on the console. Keep the `db` folder when moving the server: a new key works too (the
portal lists it at the next start), but games on the server when it changes join again instead
of taking their seats back.

Assets assigned to the server in the portal are downloaded, checked against
their SHA-256 and kept in memory only; `ensure <asset name>` starts one like any
resource. New asset versions load on the next server start.

## The server's page

Players click a server in the list to open its page. Its owner sets everything
on it in the portal, under Manage servers: the name in the list, description,
tags, country, extra details (such as a Discord invite), logo and banner.
Nothing in server.toml changes it; `name` there only names the server for its
owner.

Players count, the 24-hour peak and which server each player is on (for their
friends) come from the license heartbeat; nothing else needs setting.

Resources store data in `db/framework.sqlite` (SQLite), through `Storage` (a resource's own
small values) and `Database` (SQL). Scripts are Pluto 0.14, a superset of Lua 5.5.

## Settings

Everything is set in server.toml, in the files it includes and in secrets.toml, and nowhere else: no
environment variables. Below, `world.population_crowd` is the key `population_crowd` under `[world]`.
"Console" says how it changes while the server runs, `set` by the console's name of the setting:
every setting's page on https://docs.romevi.net shows both names.

| Key | What it sets | Console |
| --- | --- | --- |
| `server.name = "name"` | The server's name, up to 64 characters | `sv_hostname` |
| `server.max_players = n` | Player slots, 1 to 2048 (8 when not set) | `sv_maxclients` |
| `network.listen = "ip:port"` | Where the server listens, on UDP (127.0.0.1:46060 when not set) | restart |
| `resources.start = ["name", "[category]"]` | Resources to start, in order | `ensure`, `start` |
| `include = ["file.toml"]` | Other files of server.toml's folder, read first | `exec` |
| `[permissions.<principal>]` | [Permissions](#permissions-aces-and-principals) | `add_ace`, `remove_ace`, `add_principal`, `remove_principal` |
| `server.license_key = "romevi_sk_..."` | The key from the portal, in secrets.toml | restart |
| `world.weather = hash` | The weather at start | restart |
| `world.resources_set_weather_time = true\|false` | Whether resources may set the main world's weather and time (false) | `set` |
| `voice.radius = m` | How far voices carry, 1 to 100 metres (off when not set) | `set` |
| `players.blocked_names = ["word"]` | Words player names may not contain, besides the built-in ones | restart |
| `server.verbosity = "level"` | How much the log shows | `verbosity` |
| `world.population_crowd = n`, `world.population_traffic = n` | The streets' pedestrians and traffic, 0 to 1.5 (1) | `set` |
| `world.vehicle_fuel_use = n` | How much fuel vehicles use, 0 (none) to 10 (1, the game's own) | `set` |
| `network.sync_rate = n` | How many times a second each game sends its player's state, 20 to 60 (40; 20 with 128 players on) | `set` |
| `combat.hit_rewind_ms = n` | How far back a shot is judged, 0 to 1000 ms (200) | `set` |
| `combat.shot_check = "off"\|"log"\|"refuse"`, `combat.blast_claim_check = "off"\|"log"\|"refuse"`, `combat.player_health_check = "off"\|"log"\|"refuse"` | What the server does with a hit, a blast or a health that does not pass its checks: nothing, a line in the log, or a refusal (log) | `set` |
| `combat.weapons_from_game = "on"\|"log"\|"off"` | Whether hits count with weapons `player:GiveWeapon` did not give (on) | `set` |
| `combat.player_max_health = n`, `combat.health_regen_from_game = n` | The most a player's maximum health may be (200); how fast health comes back by itself, a second (5) | `set` |
| `world.unknown_model_check = "off"\|"log"\|"refuse"`, `world.known_model_players = n` | A model games bring in that the server does not know (log); how many accounts make one known, 0 to 16 (3) | `set` |
| `world.packet_budget_check = "off"\|"log"\|"refuse"` | A game that sends far more than games do (log) | `set` |
| `combat.blast_claim_reach = n`, `combat.blast_claims_per_minute = n` | Parts of the check of explosions and fires games report (150, 120) | `set` |
| `world.vehicle_abandon_seconds = n` | An abandoned vehicle stays, 0 (for ever) to 604800 s (600) | `set` |
| `world.ped_dead_remove_seconds = n` | A dead ped or street wreck stays, 0 (for ever) to 604800 s (60) | `set` |
| `world.entity_report_check = "off"\|"log"\|"refuse"`, `world.silent_travel_check = "off"\|"log"\|"refuse"` | Reports of shared entities, and of players after a silence, that do not pass the server's checks (log) | `set` |
| `world.vehicle_repair_from_game = "on"\|"log"\|"off"` | Whether a game may raise the health of a vehicle it simulates (log) | `set` |
| `resources.entity_limit = n`, `resources.ped_limit = n` | Entities and peds one resource may have, 0 to 4096 (1024, 128) | `set` |
| `streets.cell_peds = n`, `streets.cell_vehicles = n` | Shared streets: a cell's pedestrians and cars, 0 to 64 (12, 8); both 0 turns sharing off | `set` |
| `streets.player_peds = n`, `streets.player_vehicles = n` | Shared streets: what one game simulates of them, 0 to 256 (48, 32) | `set` |
| `world.routing_bucket_idle_seconds = n` | An empty routing bucket other than 0 stays open, 0 (only resources close them) to 604800 s (300) | `set` |
| `radio.station_url = "https://..."`, `radio.station_name = "name"` | The server's own radio station: a stream cars tuned to it play (`vehicle:SetRadioStation('server')`); unset: none | `set` |
| `world.map_revealed = true\|false` | The whole map uncovered, no fog (true); off fogs it again, visited places included | `set` |
| `places.gun_shops = true\|false`, `places.clothing_shops = true\|false`, `places.barbers = true\|false`, `places.tattoo_shops = true\|false`, `places.pawn_shops = true\|false`, `places.jewelry_stores = true\|false`, `places.convenience_stores = true\|false`, `places.liquor_stores = true\|false`, `places.restaurants = true\|false`, `places.bars = true\|false`, `places.mod_shops = true\|false`, `places.pay_and_spray = true\|false`, `places.car_washes = true\|false`, `places.gas_stations = true\|false`, `places.clubs = true\|false`, `places.banks = true\|false`, `places.atms = true\|false`, `places.safehouses = true\|false`, `places.garages = true\|false` | Each kind of place in every game (true; `gas_stations` false); not yet active | `set` |
| `places.real_estate = true\|false`, `world.activities = true\|false`, `world_events.enabled = true\|false` | Property for sale, the game's activities, its street events (false); not yet active | `set` |
| `world_events.crimes = true\|false`, `world_events.encounters = true\|false`, `world_events.police = true\|false`, `world_events.ambient = true\|false` | The kinds of street event (true); not yet active | `set` |
| `world_events.limit = n`, `world_events.spacing = n`, `world_events.cooldown = n`, `world_events.entities = n`, `world_events.reward_limit = n` | Street events: at once in one bucket (8), metres apart (200), seconds before the same game runs another (180), entities one holds (24), cash it pays one player (10000); not yet active | `set` |
| `[world_events.free_zones.<name>]` | A sphere where no street event starts: `center`, `radius`; not yet active | `add_world_event_free_zone`, `remove_world_event_free_zone` |
| `money.fuel_price = n` | What a litre of fuel costs at the game's gas stations, 0 to 1000 dollars (1) | `set` |
| `money.start_cash = n`, `money.start_bank = n` | Cash and bank of a portal account the server sees for the first time, 0 to 2147483647 dollars (0, 0) | `set` |
| `money.from_game = "on"\|"log"\|"spend"\|"off"` | Whether money the game itself hands out counts: yes, yes and logged when no resource agreed, only when one agreed, never (log) | `set` |
| `resources.interaction_limit = n`, `resources.interaction_resource_limit = n` | Interactions (`Interaction`) the server and one resource may have, 0 to 65536 (2048, 256) | `set` |
| `resources.pause_page_limit = n`, `resources.pause_page_resource_limit = n` | Pages of the pause menu (`PausePage`) the server and one resource may have, 0 to 4096 (64, 16) | `set` |
| `[variables]` | Any name: a variable for resources (`Server.GetSetting`) | `set` |

A value out of its range stops the server at start with the line and what the setting takes
(`hit_rewind_ms must be a whole number, 0 to 1000 milliseconds`); on the console it is refused
the same way and the old value stays. `unset name` puts one back to its default.

The program itself takes no settings. `romevi-server` (or `romevi-server serve`) reads
server.toml from the folder it runs in, else from next to the program; `romevi-server serve
--config <file>` reads another .toml file instead, and that file's folder holds `resources`
and `db`. Besides that, `--help` and `--version`, and the tools: `init [--directory <folder>]`
writes starter files, `check [--config <file>]` says what is wrong with them, `server-key`, `auth-key` and `profiles` read the account database,
`inspect --server <ip:port> [--server-key <key>]` lists who is on a server (another PC's needs
its key).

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
- **Ctrl+C** twice, **Ctrl+Break**, **Ctrl+D**, `quit` or closing the window stops the server
  cleanly. A closed window has about 5 seconds, `quit` as long as the saves need.

| Command | What it does |
| --- | --- |
| `help [command]` | Every command, or one command's arguments and options |
| `status` | Name, UDP address, server key, connections, players, resources, voice, whether anti-cheat detection runs, uptime |
| `players` | Who is on, their ids, admins and reconnecting players |
| `kick <player> [reason]`, `ban <player> [reason]`, `unban <account>` | Moderation |
| `admins`, `admin add\|remove <account>` | Admins; `admin` lasts until a restart (use permissions.toml to keep one) |
| `money <player> [cash\|bank set\|add\|remove <amount>]` | A player's cash and bank, or change one; refused past 2,147,483,647 or below 0 (ACE `command.money`) |
| `add_ace`, `remove_ace`, `add_principal`, `remove_principal` | Permissions, until a restart ([Permissions](#permissions-aces-and-principals)) |
| `list_aces`, `list_principals`, `test_ace <principal> <object>` | What the permissions are, and whether one is allowed |
| `resources` | Every resource: running, stopped, or why it failed |
| `start`, `stop`, `restart`, `ensure <resource or [category]>`, `refresh` | Resources from their files; dependencies are checked |
| `sv_hostname [name]`, `sv_maxclients [slots]` | The server's name and slots, shown or changed live (`voice.radius = [metres]` for voice; earlier builds called these `hostname`, `maxclients` and `voice_radius` on the console) |
| `set [name] [value]`, `unset <name>` | List, show or set a setting or a variable for `Server.GetSetting` |
| `verbosity [level] [topic]` | How much the log shows: `error`, `warn`, `info` (default), `debug`, `trace` |
| `exec <file.toml>` | Read a file of the server's folder and apply what counts at once |
| `clear`, `quit` | Clear the screen; stop the server |

`verbosity debug resource` shows more for one topic only; `verbosity default resource`
puts it back. Topics: `server`, `portal`, `player`, `admin`, `resource`, `script`,
`hook`, `event`, `command`, `setting`, `money`. `verbosity` under `[server]` in server.toml sets the
level at start. The license key, the address, the relays and a few others are
read at start only: change them in the file and restart. A variable whose name
contains `key`, `secret`, `token`, `password` or `connection_string`, and every one of
secrets.toml, is never shown.

### Commands of your own

`Command.Register(name, handler, options)` adds a command the console and players can run.
The optional `options` table describes it, so the console completes it, `help` explains it
and wrong input is refused with its usage before the handler runs:

```lua
Command.Register('heal', function(player, args, raw, options)
    local target, amount = args[1], args[2] or 100
    target:SetHealth(amount)
    if not options.silent then
        print(target.Name .. ' healed: ' .. (options.reason or 'no reason'))
    end
end, {
    restricted = true,
    help = 'Heal a player',
    params = { { name = 'target', type = 'player' }, { name = 'amount', type = 'number', optional = true } },
    options = { { name = 'silent' }, { name = 'reason', value = 'text' } },
})
```

A param's `type` is `'string'` (the default), `'number'`, `'integer'`, `'player'` (an id on
the server; the handler gets the `Player`), `'resource'`, `'boolean'` or `'text'` (the rest of
the line; last only). `optional` params come after the required ones, and
`choices = { 'a', 'b' }` limits a param to those words. Options are `--name` flags, or
`--name value` / `--name=value` when they have a `value`. Names are letters, digits, `_` and
`-`. The handler's `player` is `nil` when the console or a resource runs the command.

## Permissions: ACEs and principals

An **ACE** allows or denies a **principal** an **object**; a principal can **inherit** from
others.

```toml
# permissions.toml, which server.toml includes
[permissions.group.admin]
members = [
    "identifier.account:3f2a-77",  # a portal account joins group.admin
]
deny = [
    "command.quit",  # nobody in group.admin may quit
]

[permissions.group.mod]
members = [
    "group.admin",  # admins get everything mods get
]
allow = [
    "command.kick",  # mods may /kick
]

[permissions.resource.admin_tools]
allow = [
    "command.add_ace",  # admin_tools may change ACEs itself
    "command.remove_ace",
    "command.add_principal",
    "command.remove_principal",
]
```

- **Principals:** `player.<id>` (a player's server id), `identifier.account:<portal account id>`
  and `identifier.romevi:<profile>` (a player's identifiers, as `player:GetIdentifiers()`
  returns them, with `identifier.` in front), `resource.<name>` (a resource), `group.<name>`
  (any group you make up) and `builtin.everyone` (everyone). The server's owner is always in
  `group.admin`.
- **Objects** are dotted names, and an object covers those below it: `command` covers
  `command.kick` and every other command, `vehicle` covers `vehicle.spawn`. Make up
  your own for your resources.
- **Deny wins:** if any ACE a principal has (directly or through its parents) denies
  an object, it is denied, whatever else allows it. An object no ACE allows is denied.
- **Commands** are guarded by `command.<name>`. A player may run a command when they
  are allowed `command.<name>`; a command its resource did not restrict (no
  `restricted = true` in its options) runs for anyone unless an ACE denies it.
  On every server `group.admin` is allowed `command`; `deny` takes single commands from it. The
  console may always run everything.
- **Where:** `add_ace`, `remove_ace`, `add_principal` and `remove_principal` change them
  on the console, and from a resource's `Command.Run('add_ace ...')` when that resource is allowed
  `command.add_ace` (and so on). Changes made on the console or by
  resources last until the server stops; write them in permissions.toml to keep them.

A resource's `Command.Run(line)` runs as `resource.<its name>`: the server's own commands
(`stop`, `kick`, `set`...) and restricted commands need `command.<name>` allowed; other
resource commands run unless denied. A refused one is logged with what to write in permissions.toml.

`player:RunCommand(line)` runs the line as that player instead: their ACEs decide, the
handler's `player` is that player, and the resource's own ACEs play no part. This is how
players run commands. ROME VI has no chat of its own; a chat is a resource with a page, whose
script calls `Nui.call('say', { text })`:

```lua
Nui.OnCallback('say', function(player, data)
    local text = tostring(data.text or '')
    if text:sub(1, 1) == '/' then
        player:RunCommand(text)
    else
        Nui.SendAll({ action = 'line', from = player.Name, text = text })
    end
    return 'ok'
end)
```

What the server answers to a player's command (a refusal, a usage, a moderation result) comes
to `Command.OnReply`:

```lua
Command.OnReply(function(player, text)
    Nui.Send(player, { action = 'line', from = 'server', text = text })
end)
```

Resources ask:

| Call | Answers |
|---|---|
| `player:IsAllowed(object)` | The player is allowed `object` |
| `Permission.IsAllowed(principal, object)` | `principal` is allowed `object` |
| `Resource.IsAllowed(object)` | This resource (`resource.<name>`) is allowed `object` |
| `player:IsAdmin()` | The player is in `group.admin` |

On the console: `list_aces`, `list_principals`, and `test_ace <principal> <object>`
(whether it is allowed, and through which principals).

## Pages over the game

A resource can show an HTML page over each player's game: a HUD, a menu, a shop. The page's
other end is the resource's server script: the server tells every player's game what to show.

```toml
# manifest.toml
scripts = ["server.lua"]
ui_page = "ui/index.html"
files = [
    "ui/index.html",
    "ui/style.css",
    "ui/app.js",
    "ui/assets/**/*",
]
```

With `ui_page`, `files` may name files of any kind (HTML, CSS, JavaScript, images,
fonts, sounds) and patterns (`*` inside one folder name, `**` across folders); the page itself
need not be listed again. Scripts and the manifest are never sent, whatever a pattern matches,
and `node_modules` and dot-folders are skipped. A page built by a bundler (Vite, webpack) ships
its **built** folder (`ui/dist/index.html`, `ui/dist/**/*`). Limits: 16 MiB a file, 64 MiB and
2048 files a page, 256 MiB for all running pages together. Players download each file once:
files are kept by content, so a restart or an unchanged file costs nothing, and a changed page
only its changed files. The files come on a stream of their own that both ends send after
everything else, so a large page never delays the player's movement, requests or the server's
messages; it comes in pieces of 256 KiB, one request at a time.

The server script, with the player first in every call:

| Call | Does |
|---|---|
| `Nui.Send(player, data)` | The page's `Nui.onMessage` handlers get `data` |
| `Nui.SendAll(data)` | The same, to every player in the server's world |
| `Nui.SetFocus(player, focus, cursor)` | The page gets the player's keyboard (the game gets none); with `cursor`, the mouse too, with a cursor; `false` gives them back to the game |
| `Nui.OnCallback(name, fn)` | Answers the page's `Nui.call(name, data)`: `fn(player, data)`, and what it returns is the answer. It runs as a thread, so it may wait before answering |

```lua
Nui.OnCallback('ready', function(player)
    Nui.Send(player, { action = 'open' })
    Nui.SetFocus(player, true, true)
    return { name = player.Name }
end)

Nui.OnCallback('close', function(player)
    Nui.SetFocus(player, false)
    return 'ok'
end)
```

The page has one object of ROME VI's, `Nui`: `Nui.call(name, data)` returns a promise of the
server's answer, `Nui.onMessage(fn)` hears what the server sends, and `Nui.resource` is the
resource's name.

```js
Nui.onMessage((data) => {
  if (data.action === 'open') document.body.hidden = false;
});
Nui.call('ready', {}).then((answer) => console.log(answer.name));
```

A page hears messages only once it has loaded: have it call a `ready` callback, as above, and
send from there. A call to a callback nobody registered fails with status 404, one whose
handler fails with 500, and a call is refused while the resource is not running. A message is
at most 256 KiB as JSON; a player's game that stops taking them loses the oldest. Callbacks are
for what a player does (a click, a form): at most 60 a second from one player.

What to know:

- Every page's background is transparent: leave `html` and `body` without one, and the
  game shows through. A page that shows nothing costs nothing to draw.
- A page with the focus keeps it until the server takes it back. Always give players a
  way out (a Close button, Escape) that calls the server, and release it there.
- A page cannot reach another resource's files or callbacks, and a player can change
  their own page: treat what a callback sends as a player's word, and check it on the
  server (the price, the permission, the distance).
- A page reaches nothing on the web unless its manifest lists the site. Pages that load a
  library, a font or an image from elsewhere list where from:

  ```toml
  # manifest.toml
  ui_sites = [
      "https://cdn.example.com",
      "https://*.example.com",
  ]
  ```

  Each entry is `https://` and a host name, with a port if not 443; `*.` in front takes the
  name and every name under it. No path, no `http://` (a page's traffic is encrypted or not
  sent), no address in digits, nothing on the player's own network. WebSockets (`wss://`) to a
  listed site work too. A request to anywhere else fails as if the site were down, and the
  player's `framework.log` says `a page may not reach https://...`. Better still, ship the file
  with the resource: it then costs players nothing after the first download, and tells no third
  party who plays on your server.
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
  both as two sources of one `<video>` (WebM first, or MP4 first with WebM after it): `canPlayType`
  answers truthfully, so the page picks one that plays. A video costs the player CPU time,
  most of it drawing the page (on an 8-thread PC: a 720p video about 40% of one core, 1080p
  60 to 80%): keep them short and small.
- `loop`, and `play()` after `ended`, work for every format: the framework does them
  itself, as the engine plays an element only once (and an MP3 with `loop` would end the
  page program).

`examples/resources/[examples]/nui-demo` in this repository (and in the package's
`resources/[examples]`) is a complete small resource: `ensure nui-demo`, join, and run
`nui-demo <player id>` on the console.

## Game natives

The game's own script functions (natives: `SET_ENTITY_HEALTH`, `GET_ENTITY_COORDS`, the
6,829 of the supported build) run in a player's game, never on the server. A server script
calls one on the player whose game runs it, by the native's domain and name:

| Call | Does |
|---|---|
| `player.Native.<Domain>.<NAME>(...)` | Runs it in that player's game. Nothing comes back; it works anywhere, without a thread, and calls to one player arrive in the order they were made |
| `player.Native.Await.<Domain>.<NAME>(...)` | Runs it there and waits, in this thread, for the native's result (then what its `Native.Out` arguments got). Raises when the game could not run it |
| `Native.Out(kind)` | An argument for a parameter the native writes into (`'int'` when left out, `'float'`, `'bool'`, `'vector3'`, `'entity'`, or a number of 8-byte cells); what it wrote comes back after the native's own result |
| `Hash.Of(name)` | The game's 32-bit hash of a name (`Hash.Of('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')`): weapons, relationship groups, controls, weather. Not a model key |
| `Hash.Model(name)` | The game's 64-bit key of a vehicle, ped or object model (`Hash.Model('airbus')` is `0xEEBAE6AD3830E800`): what model natives, `Vehicle.Create` and the like take and `entity.Model` gives. A Lua integer with all 64 bits |

There is no call for everyone: loop over `Player.All()`.

```lua
Command.Register('clean', function(player)
    if not player then return end
    player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
    local health = player.Native.Await.Entity.GET_ENTITY_HEALTH(player)
    print(player.Name .. ' has ' .. health .. ' health in their game')
end)
```

- **Names.** The one name [the reference](https://docs.romevi.net/natives) gives the native, in its domain
  (`player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE`); a domain is the game's namespace with its first
  letter in upper case (`Ped`, `Entity`, `Vehicle`). There is no second spelling and no call by
  hash; a name built at run time is indexed (`player.Native.Ped[name](...)`). A name that starts
  with `_` was proposed by somebody without proof and counts; the 11 natives nobody has named
  and the two that crash the game are refused. A wrong name is an error that names the closest
  one, or the domain the native is in. These are GTA VI's natives: many share a name with the
  previous game's, and some of those take other arguments. The reference gives each one's
  parameters as far as they are known.
- **Arguments** are checked against the reference before anything is sent, and a mistake is
  an error in your script naming the parameter. Every argument is needed. Numbers,
  `true`/`false`, strings. A `Vector3` is a `Vector3` (three numbers in a row are accepted too);
  a `Hash` may be its name (`'WEAPONSPEC_PISTOL_SERVICE_DEFAULT'`, hashed as `Hash.Of` hashes
  it); a model key (`Hash64 modelKey`) may be the model's name (`'airbus'`, turned into its key
  as `Hash.Model` turns it; `Hash.Of` of a model's name is not its key).
- **Numbers are 32 bits.** For an `int`, an `Any` or a handle (`Blip`, `Cam`, …) the game
  takes the low 32 bits of the number and drops the rest (`-1` is still `-1`). A model key
  (`Hash64`: `REQUEST_MODEL`, `HAS_MODEL_LOADED` and the other 15) keeps all 64 bits, as
  `GET_ENTITY_MODEL` and `Hash.Model` give it: a Lua integer, often negative. A number that the
  player's game finds pointing into memory in use is refused with an error naming the native,
  the parameter and your resource, but for an `int` the native only uses as a whole number.
- **Entities** (`Entity`, `Ped`, `Vehicle`, `Object`) are not numbers in this game. Give a
  `Player`, `Vehicle`, `Ped`, `Object` or `Pickup` and it arrives as that game's own entity for
  it (a player as their ped there); if that game does not have it (out of range, another
  bucket), the call is not made, and the awaiting form raises. A native that returns an entity
  gives a handle that you hand to the next native, in the same player's game. A handle means
  nothing in another player's game.
- **Results**: a `Vector3` is a `Vector3` (`.x`, `.y`, `.z`, `a:Distance(b)`); `BOOL` is
  `true`/`false`; a native that returns nothing gives nothing.
- **Pointers.** Where a native takes a pointer, give a string, or `Native.Out(kind)` for one
  it fills. A script never passes an address, so it cannot aim a native at memory of its
  choosing: a number cannot be one either, since the game keeps the memory a 32-bit number
  could reach empty.
- **It is not instant.** The call travels to the player's game, runs on its next frame and
  the answer travels back: up to about half a second, and 10 seconds at most before the
  awaiting form gives up (the player left, or their game is still loading). Do not ask every
  frame: tell the game what to do (the sending form costs one message), and ask only for what
  the server cannot know. What the server already tracks (who is online, where players are:
  `player:GetPosition()`, `Player.All()`) needs no native, and what it keeps (health, armour,
  weapons, positions, seats, buckets, doors) is changed with the classes' methods, so every
  game agrees.
- **Trust.** The answer comes from the player's game, and a cheater controls their game.
  Use natives to show and to do; decide money, items and permissions from what the server
  itself knows.
- **Care.** A native runs in the player's game exactly as given. The game guards each
  call, so one that faults (a wrong handle, a number where the native expects something
  else) does not crash the game without a word; but every native holds the game's native
  lock while it runs, one stopped by a fault may never let it go, and the game would
  freeze at the next native. So after any fault inside a native the game ends at once:
  the launcher tells the player which resource called which native, `framework.log` has
  the native with every argument and whether the lock was still held, and the console
  shows the player's game ending itself with the resource and the native. Not everything
  is caught: a native that never returns, overflows the stack or damages the game's
  memory without faulting is not. The two natives known to always crash, and
  `_REMOVE_CONFLICTING_OUTFIT_COLLECTION_ITEMS` (it takes a script array), are refused;
  `GET_CLOSEST_VEHICLE`, whose own fault near a vehicle without seats the framework
  repairs in the game, is safe. An outfit item (`_INSERT_OUTFIT_COLLECTION_ITEM`,
  `_UPDATE_OUTFIT_COLLECTION_ITEM`, the outfit of `_FORCE_APPLY_OUTFIT_FROM_COLLECTION_TO_PED`)
  is one 64-bit number, the item's key low and its state high (`base`, `0x44E21C90`, for
  most garments): `(0x44E21C90 << 32) | key`.
  The memory a call is given in the game is fixed and emptied after every call, so a long
  session does not wear it down; were it ever to run out (a bug in ROME VI), the player's
  game closes rather than drop calls, and the console logs which resource and native it was
  running.
  A resource has at most 512 calls waiting for an answer and 1,024 queued; one more raises.

## In-game functions

Some things must happen in the player's game, every frame: a HUD that follows the player's
health, a marker drawn where they stand, a key that opens a menu. The server script writes the
function, and the server runs it in the game when it decides to:

```lua
local showHealth = InGameFunction(function(every)
    while true do
        local health = Native.Entity.GET_ENTITY_HEALTH(Native.Player.PLAYER_PED_ID())
        Nui.Send({ action = 'health', value = health })
        Server.Report({ health = health })
        Thread.Wait(every)
    end
end)

Player.OnSpawned(function(player)
    local task = showHealth:Run(player, 1000)
    task:OnReport(function(data) print(player.Name .. ' has ' .. data.health .. ' health') end)
end)
```

| On the server | Does |
|---|---|
| `InGameFunction(fn)` | Defines one; returns it. Only while the resource loads (at the top of a server script) |
| `fn:Run(player, ...)` | Runs it in that player's game with these arguments, as a thread there; returns a `Task` |
| `fn:RunForAll(...)` | Runs it in every player's game, and in the game of each player who joins later; returns a `TaskGroup` (`Send`, `Cancel`, `OnReport(function(player, data) end)`, `GetTask(player)`) |
| `task:Await()` | Waits, and returns what the function returned. Raises when it failed |
| `task:Then(onResolved, onRejected)` | Called once it ends: with what it returned, or with why it failed |
| `task:OnReport(fn)` | `fn(data)` gets each `Server.Report(data)` it makes |
| `task:Send(data)` | Hands the running function `data` (its `Server.OnMessage` handlers get it) |
| `task:Cancel()` | Stops it; the task fails with `cancelled` |
| `task.Player` | The player whose game runs it; `nil` once they left |

| In the game, inside the function | Does |
|---|---|
| `Thread.Wait(ms)` | Waits; `Thread.Wait(0)` is the next frame |
| `Native.<Domain>.<NAME>(...)`, `Native.Out(kind)` | Every native of the [table](https://docs.romevi.net/natives), run at once in that game, returning its result |
| `Key.IsDown(key)`, `Key.WasPressed(key)`, `Key.WasReleased(key)` | The keyboard and mouse: `'E'`, `'F5'`, `'LSHIFT'`, `'RETURN'`, `'MOUSE_LEFT'`, or a Windows virtual key. Nothing is down while a page has the keyboard or the game is not in front |
| `Nui.Send(data)`, `Nui.SetFocus(focus, cursor)`, `Nui.OnCallback(name, fn)` | The resource's own page in that game, without going through the server. A callback registered here is answered here (`fn(data)`, its return value) |
| `Server.OnMessage(fn)` | What `task:Send(data)` sends |
| `Server.Report(data)` | Sends `data` to the task's `OnReport`. At most 16 KiB; at most 30 reports a second in a game, all functions together; past that it returns `false` and the report is dropped |
| `Timer.Now()`, `Json`, `Hash`, `Vector2`, `Vector3`, `Vector4`, `Resource.Name`, `print` (to the player's `framework.log`) | As in scripts; `Timer.Now()` is the game's timer |

That is all a function has in the game: no players, no entities, no hooks, no events, no files,
no network, nothing of another resource. What it returns goes back to the server; so do
arguments, messages and reports, as JSON (tables, strings, numbers, booleans, vectors). A
`Player`, `Vehicle`, `Ped`, `Object` or `Pickup` given as an argument arrives as that game's
handle for it, ready for natives (a player as their ped there), or as `nil` when the game does
not have it. A handle does not cross back: one in a result or a report is an error. The
player's own ped needs no argument: `Native.Player.PLAYER_PED_ID()`.

- **Write it in the script.** The function's text is what the game gets (never compiled
  code), so it must be written in a script of the resource. An error in it names your
  script's file and line, in the player's game and on the server console.
- **Values go in as arguments.** The function runs in the player's game, where the server
  script's variables are not. One that uses a local variable of the script is refused when
  the resource starts, naming the variable: pass the value to `Run` instead.
- **It is a thread.** It runs like `Thread.Create`, from the next frame: loop with
  `Thread.Wait` for something that lasts, return for something that ends. There are no other
  modes. A run that never waits is stopped.
- **A task always ends**: with what the function returned; or failed, when the function
  errors, goes past its limits, the player leaves, the resource stops, or it is cancelled.
  Every failure that is not a leave, a stop or a cancel is on the server console. A thread
  awaiting a task whose player left, or whose resource stopped, ends quietly.
- **Limits.** A player's game does not trust a server, so functions run in a sandbox: no
  `os`, `io`, `debug`, `package`, `require`, `load`, `loadfile`, `dofile` or `string.dump`;
  16 MiB of memory a resource in a game (running out stops the run, even inside `pcall`);
  100,000 instructions between two waits; 2 ms a frame for all of them together; string
  patterns and searches count their steps against the same 100,000, so any works and none can hang
  the game. A function past one fails, and the game goes on. Natives are the named ones of the
  [reference](https://docs.romevi.net/natives) only. [The framework's security page](https://docs.romevi.net/developers/security)
  has the whole list. A resource defines at most 256 functions (1 MiB of text together,
  64 KiB each), has at most 64 runs going in one game and 4,096 in all.
- **Trust.** A report, and what a function returns, come from the player's game, which the
  player controls. Show and do with them; decide money, items and permissions on the
  server.

ROME VI's own in-game functions, for what most resources need:

| Call | Does |
|---|---|
| `player:Preload({ models = {...}, animDicts = {...}, collision = position, timeout = 10000 })` | Requests each in the player's game and returns a `Task` that ends when all are loaded (or fails after `timeout` ms naming what did not load). A model is its name or its 64-bit model key (`Hash.Model`) |
| `Key.OnPressed(key, fn)`, `Key.OnReleased(key, fn)` | In every game, now and for each player who joins later, a press (or release) of `key` calls `fn(player)` on the server |
| `player:DisableControls(controls, pad)` | Disables the game's controls (by name or hash) in the player's game every frame until `task:Cancel()`; for everyone, call it in `Player.OnJoining` |

```lua
Key.OnPressed('E', function(player)
    print(player.Name .. ' pressed E')
end)
```

`examples/resources/[examples]/hud-demo` is a complete small resource: a HUD page fed by an
in-game function.

## The game's own prompts, menus and notices

Resources can use the game's own UI with no page: `Interaction` (a prompt such as "Buy a coffee"
with the player's own use key, at a place or on an entity or player), `Menu` (the game's list
menu), `Dialog.Ask` (a question with up to five answers on that menu) and `player:Notify` /
`player:SetObjective` (the game's notices and objective line). The server keeps all of it: a
game is sent the interactions near its player and the menu it should show, and reports only that
the player used interaction N or chose row R of menu opening S. The server checks each report
(it exists, the player may see it, is alive and in reach, the row was in the menu it sent)
before a resource's hook runs.

| Setting | Default | What it limits |
| --- | --- | --- |
| `resources.interaction_limit = n` | 2048 | Interactions the server holds at once, every resource's together |
| `resources.interaction_resource_limit = n` | 256 | Interactions one resource may have at once |
| `resources.pause_page_limit = n` | 64 | Pages of the pause menu the server holds at once, every resource's together |
| `resources.pause_page_resource_limit = n` | 16 | Pages of the pause menu one resource may have at once |

A player's game that cannot show one of them (a build of the title other than the one ROME VI
supports) says so when it joins; the server sends it none, and the calls answer
`false, 'unsupported'`. `examples/resources/[examples]/coffee-shop` is a complete small resource:
a counter, a menu, and buying with the player's cash.

Resources can also add entries and pages to the game's pause (Esc) menu (`PauseEntry`,
`PausePage`): the server keeps the pages and each player's settings in them, and checks every
press against the page it sent that player. `PauseMenu` hides or renames the few entries of the
game's own that a player can do without (now the store). Settings, the map and everything that
resumes, saves, loads or quits stay as the game has them.
`examples/resources/[examples]/pause-garage` is a small one.

The key that switches characters in the story shows the characters your resources give a player
(`player.CharacterSwitcher`), and does nothing for a player with none; there is no setting for it.
`examples/resources/[examples]/characters` has three.

## Discord Rich Presence

Players who run Discord see ROME VI on their profile (the launcher's "Show what I'm
playing on Discord", on by default). On a server from the server list it shows, with no
work from you, the server's name, "Playing online" with the player count (3 of 32), how long
they have played there, the server's logo as the small image, and a **Join** button that brings
a friend to the server. A server that is not listed shows only "Playing online" and what its
scripts set. Discord takes no buttons beside **Join**: a server's own show only with its own
`appId` (which has no **Join**) or while the server is full; without any, **View server** opens
its page on the portal then.
Server scripts can replace any part of it, for everyone or for one player. A presence is one
table; every field is optional:

| Field | Sets |
|---|---|
| `appId` | Your own Discord application: its name shows as "Playing ...", and the images name its assets |
| `details` | The first line (default: the server's name) |
| `state` | The second line (default: "Playing online") |
| `largeImage` | The large image: an asset name of the application, or an `https://` image address |
| `largeText` | The large image's hover text |
| `smallImage` | The small image |
| `smallText` | The small image's hover text |
| `buttons` | Up to two `{ label = ..., url = ... }`: a label and an `https://` address |

| Call | Does |
|---|---|
| `Discord.SetDefaultPresence(presence)` | This resource's presence for everyone, now and later |
| `Discord.SetPresence(player, presence)` | This resource's presence for one player; it replaces what the resource set for them before |
| `Discord.ClearPresence(player)` | Removes what this resource set for one player |
| `Discord.ClearDefaultPresence()` | Removes what this resource set for everyone |

A player's own fields win over everyone's; between resources, the later name in alphabetical
order wins a field both set. A field left out or `''` is not set.

```lua
Discord.SetDefaultPresence({
    state = 'Free roam',
    buttons = { { label = 'Our website', url = 'https://example.com/' } },
})
```

```lua
Player.OnSpawned(function(player)
    Discord.SetPresence(player, { details = 'On the airfield' })
end)
```

Rules, checked when you call (a broken one raises an error naming the field):

- Texts are 2 to 128 characters, without control characters.
- An application id is the 17 to 20 digits shown at discord.com/developers/applications.
  With your own application, upload its art under Rich Presence › Art Assets; ROME VI's
  logo is not one of its assets, so set your own large image.
- Images are asset names (letters, digits, `_`, `-`, `.`) or `https://` addresses, at most
  256 characters.
- Up to two buttons; a label is 1 to 32 characters, an address `https://` and at most
  512 characters. Discord shows buttons to others, never to the player themselves.

Setting a value costs nothing on the server; the player's launcher reads it every two
seconds and sends a change to Discord at most once every 15 seconds, the latest one
winning (Discord's own limit). A player's values go when they leave and a resource's
when it stops, and whatever is left unset is ROME VI's again.

## Persistence and shared world

Every database lives in the `db` folder beside `server.toml`, under fixed names:

| File | Belongs to | Holds |
|---|---|---|
| `db/profiles.redb` | the server | player profiles, sign-in keys, bans |
| `db/world.sqlite` | the server | the shared world: clock and weather (vehicles are not saved: see [Vehicles](#vehicles)); every portal account's cash and bank (table `money`) |
| `db/framework.sqlite` | your resources | what resources save with `Storage` and `Database` (characters, money) |

Profiles, bans and the tables of the world file are held in memory and written behind each change by
a thread of their own (`store/writer.rs`), so no answer to a player waits for the disk. A normal stop
waits for the writes; a killed server loses only what still waited. The resources' database commits
without a sync and is synced every minute on a connection of its own (`store/scripts.rs`).

Back the `db` folder up while the server is stopped, or with a backup method that understands
SQLite. The world database also holds the world's own identity and its clock and weather
configuration.

**The connection.** Each game, launcher and look at the server (the portal's probe,
`inspect`) is a QUIC connection to the address the server listens on, encrypted with TLS 1.3, and the client
checks the server's certificate against the server key before sending anything. A connection
carries streams (a game's control stream: sign-in, resources, requests and answers; its files
stream: the pages' files, sent after everything else so a download never delays the game; its
push stream: what the server sends the player on its own (its orders and pushes), the moment it
has it; voice; a launcher's lease)
and datagrams (players' state and the shared vehicles, peds and objects: the games' syncs and
the server's views). A sync is one datagram; a view is at most nine of 1008 bytes, and an
incomplete or older one is dropped; the server takes one sync a seat every 25 ms (`sync_rate`), each newer
than the last. A connection that is quiet for 5 seconds ends; the server keeps the seat for 60
seconds so the game can take it back. Kicks, bans, the story, an ended launcher lease, a seat
taken back elsewhere and the server stopping close the game's connection with a code, so the
game knows at once. The server takes at most 320 connections, 32 from one address, and 20 new
ones from an address every 10 seconds (this PC is exempt).

`ROMEVI_KEYLOGFILE=<path>` makes the server write its TLS secrets there for a packet capture
tool, with a warning in the log. Never on a server players use: anyone with the file can read
its traffic.

A dedicated server that builds is no proof that play in the game works. A weather hash of 0
means the weather is not configured: the game's own is left as it is. The native character
appearance and spawn, and hiding the single-player missions online, are unfinished as well.

What a character looks like is a ped model your resources choose; no ped (Jason,
Lucia or any other) is special to the server. Native model switching is still
being repaired.

## Discovery

The portal runs the server list and hands out the launcher and the game. A licensed server is
listed through its license heartbeat, and every server signs players in with their portal
account. Characters and each server's economy stay separate, server by server.

A server no longer runs a server list for others or hands out downloads.
