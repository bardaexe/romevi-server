---
name: romevi-resources
description: Write, fix or explain a ROME VI resource (manifest.toml, Pluto scripts: a server script of classes and hooks, in-game functions, pages, natives) or a ROME VI server.toml, checking every name against the ROME VI reference. Use when working on ROME VI scripts or server configuration, or when asked how something works in ROME VI. For porting a resource written for another platform, use port-fivem-resource.
---

# ROME VI resources and servers

ROME VI is a multiplayer platform for GTA VI. A resource is a folder with a `manifest.toml` and
Pluto scripts that run on the server. The script works with classes, groups and hooks:
`Player.OnSpawned(function(player) ... end)`, `player:SetArmour(100)`. Look names up instead of
recalling them: a name that is not in the reference does not exist.

## Look everything up

The `romevi` MCP server (`https://api.romevi.net/mcp`) holds the guides and the reference that is
generated from the server's code. Use it before writing a name:

| You need | Tool |
| --- | --- |
| How something works, a guide | `search_docs`, then `get_page` |
| A class with all its members, a function, method, property, hook, shape, console command, setting of server.toml, manifest key, ACE | `get_reference` with `ref:<kind>/<name>` (`ref:class/Player`, `ref:method/Player:Spawn`, `ref:hook/Player.OnDied`), or `list_reference(kind)` |
| A native: does it exist, its domain, its parameters, its call forms | `search_natives`, `get_native` |
| A vehicle, weapon, ped or object name and its key | `get_catalog` |

If the MCP is not connected, ask the user to add it
(`claude mcp add --transport http romevi https://api.romevi.net/mcp`) or read the same pages at
`https://docs.romevi.net`.

## Try it on a development server

When the `romevi-server` MCP server is connected (the guide "Driving a dev server from an AI
assistant"), it runs the user's development server: after a change, call `resource` with
`restart` and the resource's name, then read the answer and `server_log` (`problems`, or `filter`
with the resource's name) for errors before saying it works. `server_command` types any console
line, `players` and `resources` list what is there. It sees only the server: what runs in a
player's game still needs testing in the game.

<!-- rules:begin -->
## The rules

- **One program, on the server.** A resource's scripts run on the server. There are no client
  scripts. What must happen in a player's game is ordered from the server: a class's method, a
  native through `player.Native`, an in-game function, or the resource's page.
- **Classes, groups and natives.** A class has objects (`Player`, `Vehicle`, `Promise`); a group is
  functions with no object (`World`, `Http`, `Nui`); natives are the game's own functions,
  `Native.<Domain>.<NAME>`. The 33 global names listed below, `print`, `require` and the standard
  library (Lua 5.5's, and Pluto's additions listed in the guide "The language: Pluto") are every
  global there is. Anything else is an ordinary Lua error (`attempt to call a nil value`).
- **Dot and colon.** A dot on a class or a group (`Player.Get(3)`, `Http.Get(url)`,
  `Vector3(1, 2, 3)`); a colon on an object (`player:Spawn(position)`, `promise:Await()`); dots
  all the way for natives (`player.Native.Ped.SET_PED_ARMOUR(player, 100)`). The wrong one is an
  error that says what to write.
- **Properties and methods.** A property is a fact that never changes, read without parentheses
  (`player.Id`, `player.Name`, `player.Account`, `vehicle.Model`); it is read-only. Everything
  that can change is a method (`player:GetHealth()`). `Get...` returns the value or nil, `Is...`
  and `Has...` a boolean, `Set...` and verbs `true` or `false, reason`, `Class.Create` the object
  (it raises when it cannot), `Class.Get(id)` the object or nil, `Class.All()` a list by id.
  Objects are closed: a resource keeps its own data in its own table keyed by the object
  (`money[player] = 500`).
- **Objects and values.** One object per thing, so `==` and table keys work. Every parameter
  that takes an object also takes its id. Models, weapons, relationship groups, weather and
  controls are taken by name or number. Positions are one `Vector3` (a `Vector4` adds the
  heading as `w`). Options are one table, last. `Json.Encode` of an object is an error: send its
  `Id`.
- **Hooks.** A hook is registered by calling it with a function (`Player.OnDied(fn)`) and
  returns a `Handler` (`handler:Remove()`). The handler gets the object the hook is about first,
  then a plain table where more is needed (`hit`, `death`, `proposal`). There is no `source`.
  Every handler runs as its own thread, so it may wait. Four hooks ask: `Vehicle.OnProposed`,
  `Vehicle.OnEntering`, `Pickup.OnPickingUp`, `Streets.OnProposed`; a handler that returns
  `false` refuses. A resource's own happenings are events: `Event.On`, `Event.Emit`.
- **When something is wrong.** A mistake in the script (a wrong type, a value out of range, an
  unknown name, a limit reached) is a Lua error. Nothing there (no such thing, the player left,
  the entity was deleted) is nil from a lookup, `false` from `Is...`, and `false, 'gone'` from
  anything that would change it. The world saying no is `false, reason`, one word of the
  reference's list: `gone`, `dead`, `not-spawned`, `taken`, `locked`, `too-far`, `bucket`,
  `not-yours`, `refused`. `pcall` works as in Lua.
- **At once, or awaited.** What the server knows returns at once (players, entities, buckets,
  storage, the database). What needs an answer from outside returns a `Promise` (`Http`,
  `player:GetProfile`): `promise:Await()` waits in a thread, `promise:Then(fn)` does not. What
  runs in a game returns a `Task` (`fn:Run`, `player:Preload`, `player:DisableControls`). An
  order to a game (`player:Spawn`, `ped:GoTo`) returns at once and a hook says when it happened.
  `Await` and `Thread.Wait` work in every handler, command, timer, `Thread.Create` and the
  script's top level, but not in `Resource.OnStopping`.
- **Units.** Metres; headings in degrees; durations in milliseconds; speeds in metres per second
  (a ped walks at 1, runs at 2); health and armour in the game's units; seats -1 for the driver,
  0 and up for passengers; ids are integers.
- **The manifest** is `manifest.toml`, plain TOML with sixteen keys: `scripts`, `files`, `dependencies`,
  `needs_mods`, `dui_pages`, `gfx_movies`, `ui_sites`, `replace` and `maps` are lists of names in square brackets
  (also with one entry); `ui_page`, `description`, `author` and `version` are text; `compatible_mode` is `true` or
  `false`; `permissions` is a table of names and reasons; each `[[data_files]]` table has `file` and `as`. Write
  the tables last. Scripts are listed in full, in the order they run; no wildcards. Any other key stops
  the resource from starting.
- **File names.** The manifest is `manifest.toml`, and scripts and maps end in `.lua`. No other extension is
  read as a script, whatever Pluto syntax the file has.
- **Game names are GTA VI's own.** Never translate a name or hash from another game. A model is
  its name or its 64-bit key (`Hash.Model`); `Hash.Of` is a 32-bit hash, for weapons
  (`WEAPONSPEC_` names), relationship groups, controls and weather.
- **Every server setting is a key of `server.toml`**, in TOML, and has a name of its own on the
  console and in `Server.GetSetting(name, default)`: `rays` under `[visibility]` is
  `visibility_rays`. `get_reference` of `ref:setting/<name>` gives its `table`, `key` and an example;
  never guess a key. In a file a switch is `true` or `false` and words are quoted; on the console
  it is `set <name> <value>` with `on` or `off` (`sv_hostname` and `sv_maxclients` for the name and
  the slots). Write each `[table]` line once per file and put new keys below the one that is there.
- **What an owner adds for a resource:** its name in `start` under `[resources]`; its settings under
  `[variables]` (`[variables.garage]` with `price = 750` is `garage.price`); its permissions as
  `allow = ["command.add_ace"]` under `[permissions.resource.<name>]` in `permissions.toml`.
  Passwords, keys and webhook addresses go in `secrets.toml`, under `[variables]`; never read that
  file or repeat a value of it. After a change, `romevi-server check` says what is wrong.
- **Resources hear the server through hooks only.** There are no named server events for a
  resource to handle; `Event` is for a resource's own events between resources.
<!-- rules:end -->

## The language is Pluto 0.14

A superset of Lua 5.5. Plain Lua is always right; keep to it unless the resource already uses
Pluto's syntax or the user wants it. What Pluto adds:

- `$"{player.Name} joined"`: values in text.
- `switch x do case 1: ... break case 2, 3: ... break default: ... end` (a case without `break` or
  `return` runs into the next); as a value, `switch x do case 1 -> 'a' default -> 'b' end`.
- `local class Shop extends Place ... end` with `function __construct(public name) end`, methods
  with `self`, `parent:method()`, `new Shop('x')`, `shop instanceof Shop`. ROME VI's own classes are
  not Pluto classes: never `new Player()` or `extends Vehicle`.
- `enum class State begin WAITING, RUNNING end`, then `State.WAITING`.
- `continue` in a loop (not inside a `switch`); `for list as value do`; `value in list`.
- `|a, b| -> a + b`, or `|a| -> do ... end`: a function.
- `a ?? b`, `a?.b`, `c ? a : b`, `if v := find() then`.
- `function f(a, b = 10)`, and `f(1, b = 5)` for a function of the same file.
- `+=` and the like, `!=`, `**`, `local [a, b] = list`, `local { a, b } = t`.

What not to assume from Pluto's own documentation:

- Tables have no methods: `table.insert(t, x)`, never `t:insert(x)`.
- There is no `json`, `http`, `crypto`, `base64`, `regex`, `socket` or other extra library, no `io`,
  `debug`, `package`, `load` or `dumpvar`, and only the clocks of `os` (none in a game). Use `Json`,
  `Http`, `Hash` and `Storage`.
- `switch`, `continue`, `enum`, `new`, `class`, `parent` and `export` are keywords: never use one as
  a variable's name. As a field (`t.new`) they are fine. An existing resource that uses them as
  names gets `compatible_mode = true` in its manifest.
- A list with a nil inside ends at the gap: use `table.pack(...)` and its `n`. Numbers with a
  fraction print every digit: use `string.format('%.2f', x)`.

## Every class and group

<!-- classes:begin -->
- `Bucket` (class): a routing bucket, a separate copy of the world. `Bucket.Get(number)`, `Bucket.All()`; `bucket.Id`; `IsOpen`, `GetPlayers`, `SetPopulationEnabled`, `SetEntityLockdown`, `GetWeather`, `SetWeather`, `GetTime`, `SetTime`, `IsTimeFrozen`, `SetTimeFrozen`, `GetTimeSpeed`, `SetTimeSpeed`, `Close`; hook `Bucket.OnClosed`. Bucket 0's weather and time only with the owner's `resources_set_weather_time = true` under `[world]`.
- `Command` (group): commands the console and players run. `Command.Register(name, handler, options?)` with `handler(player, args, raw, options)`, `Command.Run(line)`; hook `Command.OnReply`. `Command.Run('restart_server')` restarts the whole server (no notice to players) when the owner allows the resource `command.restart_server`, and not in the server's first minute.
- `Database` (group): SQL on the server's SQLite database, returning at once. `Query`, `Scalar`, `Insert`, `Execute`, `Transaction`.
- `Discord` (group): what a player's Discord profile shows while they play here. `SetPresence(player, presence)`, `SetDefaultPresence(presence)`, `ClearPresence(player)`, `ClearDefaultPresence()`.
- `Door` (class): a door of the map the server keeps locked or unlocked for everyone. `Door.Add(name, model, position)`, `Door.Get(name)`, `Door.All()`; `door.Name`; `IsLocked`, `SetLocked`, `Remove`.
- `Entity` (class): what vehicles, peds, objects and pickups have in common. `Entity.Get(id)`, `Entity.All()`; `.Id`, `.Kind`, `.Model`; `Exists`, `Delete`, `GetPosition`, `SetPosition`, `GetHeading`, `SetHeading`, `GetVelocity`, `SetVelocity`, `GetSpeed`, `GetBucket`, `SetBucket`, `GetCreator`, `GetSimulator`, `IsFromStreets`, `SetLifetime`; hooks `Entity.OnCreated`, `Entity.OnRemoved`, `Entity.OnSimulatorChanged`.
- `Event` (group): a resource's own events, between resources on the server. `Event.On(name, fn)`, `Event.Emit(name, ...)`, `Event.Cancel()` (in a handler before it waits: refuses a hook that asks, such as `Player.OnDamaged`, or stops an event from reaching later handlers).
- `Files` (group): a resource's own files on the server (`db/files/<resource>/`), for maps and documents. `Files.Write(name, text)`, `Files.Read(name)`, `Files.Exists(name)`, `Files.Delete(name)`, `Files.List(folder?)`; names like `races/a.json` (1 to 4 parts of `A-Z a-z 0-9 . _ -`), limits `files_max_file_mb`, `files_max_resource_mb`, `files_max_count`.
- `Fight` (group): the rules of fights. `SetWeaponDamage`, `SetFriendlyFire`.
- `Handler` (class, no global): what registering a hook, an event handler or a page callback returns. `handler:Remove()`.
- `Hash` (group, also in a game): the game's numbers for names. `Hash.Of(name)`, `Hash.Model(name)`.
- `Http` (group): requests from the server to the web, each a promise of one response table. `Http.Get`, `Http.Post`, `Http.Request`.
- `InGameFunction` (class): code of the resource that runs in players' games. `InGameFunction(fn)`; `fn:Run(player, ...)` returns a `Task`, `fn:RunForAll(...)` a `TaskGroup`.
- `Json` (group, also in a game): `Json.Encode(value)`, `Json.Decode(text)`.
- `Key` (group): the keys of a player's keyboard and mouse. On the server, hooks `Key.OnPressed(key, fn)` and `Key.OnReleased(key, fn)`; in a game, `Key.IsDown`, `Key.WasPressed`, `Key.WasReleased`.
- `Native` (group): the game's own functions by domain, `Native.<Domain>.<NAME>(...)` in a game; `Native.Out(kind?)` on both sides.
- `Nui` (group): the resource's page in a player's game. On the server `Nui.Send(player, data)`, `Nui.SendAll(data)`, `Nui.SetFocus(player, focus, cursor?)`, hook `Nui.OnCallback(name, fn(player, data))`; in a game the same without the player.
- `Object` (class, an `Entity`): a shared prop every game shows in the same place. `Object.Create(model, position)`, `Object.Get(id)`, `Object.All()`; `IsFrozen`, `SetFrozen`.
- `Ped` (class, an `Entity`): a shared ped the server keeps. `Ped.Create(model, position, heading?)`, `Ped.CreateInVehicle(model, vehicle, seat?)`, `Ped.Get`, `Ped.All`; health, maximum health, armour, invincible, frozen, weapon, group, vehicle and seat; orders `StandStill`, `Wander`, `GoTo`, `Follow`, `FollowAtOffset`, `EnterVehicle`, `LeaveVehicle`, `PlayAnimation`, `Attack`, `ClearTask`, `GetTask`; hooks `Ped.OnDamaged`, `Ped.OnDied`, `Ped.OnTaskEnded`.
- `Permission` (group): asks the server's ACE lists. `Permission.IsAllowed(principal, object)`.
- `Pickup` (class, an `Object`): an object a player takes by walking into it. `Pickup.Create(model, position, respawnMs?)`, `Pickup.Get`, `Pickup.All`; `IsAvailable`; hooks `Pickup.OnPickingUp` (asks), `Pickup.OnCollected`, `Pickup.OnRespawned`.
- `Player` (class): a player connected to the server. `Player.Get(id)`, `Player.GetByAccount(account)`, `Player.All()`, `Player.Count()`; `.Id`, `.Name`, `.Account`, `.Native`; `IsConnected`, `GetIdentifiers`, `IsAdmin`, `IsAllowed`, `Kick`, `RunCommand`, `Spawn`, `Despawn`, `IsSpawned`, position, bucket, vehicle and seat, health, armour, weapon, team, passing through other players (`SetCollidesWith`, `SetCollidesWithPlayers`, `HasCollisionWith`, `HasCollisionWithPlayers`), `SetOnFire`, `Preload`, `DisableControls`, `GetProfile`; hooks `Player.OnJoining`, `Player.OnLeft`, `Player.OnSpawned`, `Player.OnDamaged`, `Player.OnDied`.
- `Promise` (class): a value that arrives later. `Promise.New`, `Promise.All`, `Promise.First`, `Promise.Map`; `Resolve`, `Reject`, `Then`, `Await`, `GetState`.
- `RelationshipGroup` (class): how groups of peds feel about each other. `RelationshipGroup.Create(name)`, `RelationshipGroup.Get(name)`; `.Name`, `.Hash`; `SetFeeling`, `GetFeeling`, `ClearFeeling`.
- `Resource` (group): this resource and its dealings with the others. `Resource.Name` (also in a game), `LoadFile`, `Export`, `Import`, `IsAllowed`; hooks `Resource.OnStarted`, `Resource.OnStopping`.
- `Server` (group): the server's settings and its tick; in a game, the way to and from the server. `Server.GetSetting(name, default?)`, hook `Server.OnTick`; in a game `Server.Report(data)` and hook `Server.OnMessage`.
- `Storage` (group): a resource's own small values, kept across restarts. `Storage.Set(key, value)`, `Storage.Get(key)`.
- `Streets` (group): the game's own traffic and pedestrians that players' games propose to share. `Streets.SetModelAllowed(model, allowed)`; hook `Streets.OnProposed` (asks).
- `Task` (class, a `Promise`, no global): one run of an in-game function in one game. `task.Player`; `Await`, `OnReport`, `Send`, `Cancel`.
- `TaskGroup` (class, no global): the runs of one in-game function in everyone's games. `OnReport`, `Send`, `Cancel`, `GetTask(player)`.
- `Thread` (group, also in a game): `Thread.Create(fn, ...)`, `Thread.Wait(ms?)`.
- `Timer` (class): `Timer.After(ms, fn)`, `Timer.Every(ms, fn)`, `Timer.Now()` (also in a game); `Cancel`, `IsActive`.
- `Vector2`, `Vector3`, `Vector4` (values, also in a game): `Vector3(x, y, z)`; `.x`, `.y`, `.z`, `.w`; `Length`, `Normalized`, `Distance`, `Dot`, `Cross` (`Vector3`), `ToVector2`, `ToVector3` (`Vector4`), `Unpack`; `+`, `-`, `*`, `/`, `==`.
- `Vehicle` (class, an `Entity`): a shared vehicle. `Vehicle.Create(model, position, heading?)`, `Vehicle.Get`, `Vehicle.All`; engine and body health, engine on, locked, `Destroy`, `IsDestroyed`, `GetOccupant(seat)`; hooks `Vehicle.OnProposed` (asks), `Vehicle.OnEntering` (asks), `Vehicle.OnEntered`, `Vehicle.OnLeft`, `Vehicle.OnPedLeft`, `Vehicle.OnDestroyed`.
- `Wardrobe` (group): what a ped model can wear, from the server's own table; build clothing menus from it, never from a hardcoded list. `Wardrobe.GetCategories(model)` (`category`, `name`, `group`, `zone`, `count`, `own`, `everyBody`, `several`), `Wardrobe.GetPieces(model, category, { own = true }?)`, `Wardrobe.GetOutfits(model)` (`name`, `picked`, `pieces`, `variants`?), `Wardrobe.GetCategory(piece)`, `Wardrobe.GetVariants(model, piece)` (a piece's colour keys; a skin wears one through `variants = { [piece] = key }`).
- `WorldEvent` (class): one of the game's own street events (not active yet: none starts). `WorldEvent.All()`, `WorldEvent.Get(id)`, `WorldEvent.GetNames()`, `WorldEvent.SetAllowed(name, allowed?)`, `WorldEvent.AddFreeZone(name, position, radius)`, `WorldEvent.RemoveFreeZone(name)`; `.Id`, `.Name`, `.Kind`; `GetHost`, `GetBucket`, `GetPosition`, `GetEntities`, `GetPlayers`, `IsRunning`, `Cancel`; hooks `WorldEvent.OnStarting` (asks), `WorldEvent.OnStarted`, `WorldEvent.OnPlayerTookPart`, `WorldEvent.OnRewarding` (asks), `WorldEvent.OnEnded`.
- `World` (group): explosions, projectiles and fire. `CreateExplosion`, `StartFire`, `SetExplosionAllowed`, `SetExplosionDamage`, `SetProjectileAllowed`, `SetFireAllowed`, `AddNoBlastZone`, `RemoveNoBlastZone`; hooks `World.OnExplosion`, `World.OnProjectile`, `World.OnFire`.
- `print(...)` and `require(name)`: Lua's own, the only lower-case globals besides the standard
  library.
<!-- classes:end -->

## In-game functions

Code of the resource that runs in a player's game, frame by frame: a HUD fed by the game, a key,
a marker.

- `InGameFunction(fn)` only while the resource loads, at the top of a server script, with a
  function written in the resource's scripts. `fn:Run(player, ...)` runs it in one game and
  returns a `Task`; `fn:RunForAll(...)` runs it in every game, now and for players who join, and
  returns a `TaskGroup`.
- It cannot use a local variable of the server script (the resource refuses to start, naming
  it). Pass values as arguments. Arguments and results cross as JSON: tables, strings, numbers,
  booleans and vectors. An API object passed as an argument arrives as that game's handle for it
  (a `Player` as that player's ped there), or nil when that game does not have it.
- Inside, only these names: `Native` (every native, called directly), `Thread.Wait`, `Timer.Now`,
  `Key.IsDown`, `Key.WasPressed`, `Key.WasReleased`, `Nui.Send(data)`, `Nui.SetFocus(focus,
  cursor?)`, `Nui.OnCallback(name, fn(data))`, `Server.Report(data)`, `Server.OnMessage(fn)`,
  `Json`, `Hash`, `Vector2`, `Vector3`, `Vector4`, `Resource.Name`, `print` and the standard library
  without `os`. No `Player`, no entities, no hooks, no events, no storage.
- It runs as a thread in the game; a loop must call `Thread.Wait` (0 waits one frame).
- `Server.Report(data)` reaches `task:OnReport(fn)` on the server; `task:Send(data)` reaches
  `Server.OnMessage(fn)`; what the function returns ends the task (`task:Await()`). A report is
  the player's word: decide on the server.
- The player's own ped is `Native.Player.PLAYER_PED_ID()`.

## Natives

```text
Native.<Domain>.<NAME>(...)                 -- in an in-game function: runs in that game, now
player.Native.<Domain>.<NAME>(...)          -- on the server: sent to that player's game, returns nothing
player.Native.Await.<Domain>.<NAME>(...)    -- on the server: sent, then waits for the result (in a thread)
```

- One name per native, the game's own, upper case, under its one domain (`Ped`, `Entity`,
  `Vehicle`...): `Native.Ped.SET_PED_ARMOUR`. A name that starts with `_` is ROME VI's proposal
  for one whose real name is not proven; the underscore is part of it. No call by hash.
- Every argument is required, of the type the native's entry gives. A `Player`, `Vehicle`,
  `Ped`, `Object` or `Pickup` is taken where the native wants an entity. A pointer parameter takes
  `Native.Out(kind?)`; what was written comes back after the result.
- Natives return that game's handles: they mean nothing on the server or in another game.
- On the server, `Native.<Domain>` is an error: hang it off a player. There is no call for
  everyone: loop over `Player.All()`.
- **Use the class when there is one.** `player:SetArmour(100)` is the armour; the native shows it
  in one game until the server's value replaces it.
- **Appearance is the skin.** A person is a model wearing pieces of its wardrobe (32-bit hashes:
  clothes, hats, hair and its colour, make-up, tattoos); `player:SetSkin({ model, pieces,
  variants? })` makes it (`variants`: a piece's colour key from `Wardrobe.GetVariants`), kept and
  seen by everyone. There are no component, prop, head blend, overlay or
  colour natives; find pieces with `get_catalog` (peds' wardrobes, `clothing`, `styles`). See the
  guide "Characters and clothing".
- Never invent a native: look it up with `search_natives` / `get_native`. Prefer natives whose
  confidence is `traced` or `verified-high`.

## Examples

A resource folder holds `manifest.toml`:

```toml
# manifest.toml
description = "Spawns every player who joins"
version = "1.0.0"
scripts = ["server.lua"]
```

and `server.lua`:

```lua
Player.OnJoining(function(player)
    player:Spawn(Vector3(-990.0, -2700.0, 20.0), 90.0)
end)
```

A command that makes something:

```lua
Command.Register('car', function(player)
    if not player then return end
    local vehicle = Vehicle.Create('airbus', player:GetPosition())
    player:PutInVehicle(vehicle)
end)
```

Waiting for an answer from the web:

```lua
Command.Register('fetch', function()
    local response = Http.Get('https://example.com/hello.txt'):Await()
    print(response.status, response.body)
end)
```

A native in a player's game:

```lua
Player.OnSpawned(function(player)
    player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
    local health = player.Native.Await.Entity.GET_ENTITY_HEALTH(player)
    print(player.Name, 'has', health, 'health in their game')
end)
```

An in-game function that reports:

```lua
local watchKey = InGameFunction(function(key)
    while true do
        if Key.WasPressed(key) then
            Server.Report({ pressedAt = Timer.Now() })
        end
        Thread.Wait(0)
    end
end)

Player.OnSpawned(function(player)
    watchKey:Run(player, 'E'):OnReport(function(report)
        print(player.Name, 'pressed E at', report.pressedAt)
    end)
end)
```

Write examples and answers the same way: one idea, a real entry point (a hook or a command), every
variable defined, `local` for each, four spaces, single quotes.

## Also

- **Never invent a name.** A class, member, hook, setting or native you cannot find in the
  reference does not exist. Say so, and offer what does.
- **Use only game names you have looked up** (`get_catalog`, the reference). When GTA VI's name
  for something is not known, say so; never put in a name from another game.
- **Decide on the server.** What a page or an in-game function sends is the player's word: check
  who, what, how much and how far.
- **Undo what outlives the resource** in `Resource.OnStopping` when the reference says a change
  stays after the resource stops.
- Mark what only the game can prove (a native's effect, an animation, a model) as "needs testing
  in the game". Do not claim it works.

## Finish with

What you wrote or changed, the names you used and where each is documented (its `ref:` id), and
what needs testing in the game.
