# The scripting API, version 2

The design of the API that resources are written against. It replaces the flat global functions
and the named events of today with classes, groups and hooks, and removes everything that was there
for scripts written for another platform. Nothing of the old API stays: a resource written for it
is ported, or written again.

This file is the plan. Once it is built, the truth is the reference (`*.api.toml` beside the code,
section 8) and this file is history.

Decided by the owner, and not open here:

1. Everything has a home, and the home's name says where it lives.
2. Natives are `Native.<Domain>.<NAME>(...)`, with the game's own names. In a player's game they
   run directly; from the server they hang off the player: `player.Native.Ped. ...`.
3. Runtime functions are classes (`Player`, `Vehicle`, `Bucket`...) and, where there is no object,
   plain groups (`World`, `Http`, `Nui`...).
4. Hooks are named functions on their class (`Player.OnDied(fn)`). The handler gets the object;
   there is no `source`. Handlers run as threads, so they can wait.
5. No backward compatibility. No global of the old API, no client scripts, no word about any other
   platform anywhere in the product.
6. One source: classes, documentation, editor completion, the MCP and the skills are generated from
   the one reference, or checked against it.
7. Every example is very basic and stands alone.
8. HTTP, promises, routing buckets and player profiles are in the new style, and documented.
9. No method only runs one native in one player's game (2026-12-19, widened 2026-12-21): a
   script calls that native itself through `player.Native`. A method is there because the server
   stores, decides, syncs or re-applies something, or because it does work a single native
   doesn't (several natives, checks, a give-back when the resource stops).

```lua
Player.OnSpawned(function(player)
    player:GiveWeapon('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')
    player:SetArmour(100)
    player:SetBucket(3)
    player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
end)
```

This is the owner's approved example with two details filled in: the weapon is one of the game's
real names, and the native's ped argument is the player object itself (4.4).

Contents: 1 principles, 2 mapping, 3 classes and groups, 4 natives, 5 in-game functions,
6 manifest, 7 what is deleted, 8 the reference, 9 documentation, 10 examples brief, 11 phases,
12 open questions.

---

## 1. Principles and naming

### 1.1 Homes

A resource's script sees three kinds of names, and nothing else that ROME VI adds:

| Kind | What it is | Called as | Names |
| --- | --- | --- | --- |
| Class | Something with objects: a player, a vehicle, a promise. | `Class.Function(...)` to find or make one, `object:Method(...)` on one. | `Player`, `Entity`, `Vehicle`, `PersonalVehicle`, `Ped`, `Object`, `Pickup`, `Bucket`, `Door`, `RelationshipGroup`, `Interaction`, `Menu`, `PausePage`, `PauseEntry`, `Area`, `ParticleEffect`, `InGameFunction`, `Recording`, `VoicePlayback`, `Promise`, `Timer`, `Vector2`, `Vector3`, `Vector4` |
| Group | Functions with no object. | `Group.Function(...)` | `Server`, `Resource`, `Event`, `Command`, `Permission`, `Storage`, `Files`, `Database`, `Json`, `Hash`, `Thread`, `Http`, `Nui`, `Discord`, `Fight`, `World`, `Streets`, `Key`, `Dialog`, `CharacterSwitcher`, `PauseMenu`, `Voice`, `Wardrobe`, `Textures`, `LoadingScreen`, `SkyCamera` |
| Natives | The game's own functions, by domain. | `Native.Ped.NAME(...)`, `player.Native.Ped.NAME(...)` | `Native` |

Three more classes have objects but no global name, because a script never makes one itself:
`Task` and `TaskGroup` (what running an in-game function returns) and `Handler` (what registering
a hook returns).

Resources are written in Pluto, a superset of Lua 5.5 (SCRIPT-RUNTIME.md). Lua's own names stay as
Lua has them: `print`, `require`, `pairs`, `string`, `table`, `math` and the rest of what the
sandbox allows today. Those are the only lower-case globals.

That is 45 global names for the whole API. A name that is not on this list and not Lua's own does
not exist: using it is an ordinary Lua error (`attempt to call a nil value (global 'GetPlayers')`).

### 1.2 Casing

| What | Casing | Example |
| --- | --- | --- |
| Classes, groups | `PascalCase` | `RelationshipGroup` |
| Functions, methods, properties, hooks | `PascalCase` | `Player.All()`, `player:SetHealth(200)`, `player.Name`, `Player.OnDied(fn)` |
| Natives | The game's own: `UPPER_SNAKE_CASE`, with a leading `_` where the name has one | `Native.Ped.SET_PED_ARMOUR` |
| Native domains | The game's namespace, first letter upper case, the rest lower | `Ped`, `Entity`, `Shapetest` |
| Fields of plain tables (options, what a hook hands over, an HTTP response) | `camelCase` | `{ timeout = 5000 }`, `hit.damage`, `response.status` |
| Vector fields | Lower case | `position.x` |
| Words for a fixed choice | Lower case, `-` between words | `'strict'`, `'owner-left'` |
| Server settings | As on the console | `Server.GetSetting('sv_maxclients', 32)` |
| The game's names for its things | As the game has them | `'WEAPONSPEC_PISTOL_SERVICE_DEFAULT'`, `'airbus'` |

Abbreviations are words: `Http`, `Nui`, `Json`, `Id`, not `HTTP` or `ID`.

### 1.3 Dot and colon

- A dot on a class or a group: `Player.Get(3)`, `Http.Get(url)`, `Vector3(1, 2, 3)`.
- A colon on an object: `player:Spawn(position)`, `promise:Await()`.
- Dots all the way for natives: `player.Native.Ped.SET_PED_ARMOUR(player, 100)`.

A method called with a dot, or a class function called with a colon, is an error that says what to
write: `Player.Spawn: call it on a player, with a colon: player:Spawn(...)`.

### 1.4 Property or method

- A **property** is a fact that cannot change while the object lives. No parentheses: `player.Id`,
  `player.Name`, `player.Account`, `vehicle.Model`, `bucket.Id`, `task.Player`. Properties are
  read-only: assigning one is an error.
- Everything that can change is a **method**: `player:GetHealth()`, `vehicle:IsLocked()`.
- Objects are closed. Reading or assigning a name the class does not have is an error that names
  the closest one (`Player has no 'name'. Did you mean 'Name'?`). A resource keeps its own data in
  its own table, keyed by the object: `money[player] = 500`.

### 1.5 Method names

| Prefix | Meaning | Returns |
| --- | --- | --- |
| `Get...` | Reads a value. | The value, or nil when there is none. |
| `Is...`, `Has...` | Reads a yes or no. | A boolean. |
| `Set...(value)` | Changes one value. | `true`, or `false, reason`. |
| A verb (`Spawn`, `Kick`, `Delete`, `GoTo`) | Does something. | `true`, or `false, reason`; a few return a `Task` or a `Promise`. |
| `Class.Create(...)` | Makes a new one in the world. | The object. Never nil: it raises when it cannot. |
| `Class.Get(id)` | Finds one. | The object, or nil. |
| `Class.All()` | Lists them. | A list of objects, ordered by id. |
| `Group.Add...(name, ...)`, `Group.Remove...(name)` | A named thing that is not an object (a zone). | `true`; removing returns whether it was there. |
| `Class.On...(fn)` | Registers a hook. | A `Handler`. |

No name has two spellings. Where today has several names for one thing, one stays.

### 1.6 Objects and values

- **One object per thing.** `Player.Get(3)` returns the same object every time, so objects compare
  with `==` and work as table keys. A player who leaves and joins again is a new object.
- **An object or its id.** Every parameter that takes an API object also takes its id
  (`player:PutInVehicle(vehicle)` and `player:PutInVehicle(1048590)`). Results are always objects.
- **Names or hashes.** Every parameter that takes a weapon, a model, a relationship group, a
  weather or a control takes its name or its number. Results are numbers (a model its 64-bit key,
  the others their 32-bit hash), because the game gives no way back from a number to a name.
- **Positions are vectors.** Every position, offset and velocity is one `Vector3` argument and one
  `Vector3` result, never three numbers. A table with `x`, `y` and `z` is accepted as an argument.
  Where a heading can follow a position, a `Vector4` gives both (`w` is the heading).
- **Options are one table**, last, for anything with more than one optional value:
  `World.CreateExplosion(position, type, { scale = 2 })`.
- **Objects stay on the server.** `Json.Encode` of an object is an error (`send player.Id`). Passed
  to another resource (an export, an event) an object arrives as that resource's object for the
  same thing. Passed to a native or to an in-game function, a player or an entity arrives as that
  game's own handle for it (section 4.4).
- `tostring(object)` reads well in a log: `Player 3 (Ana)`, `Vehicle 1048590`, `Bucket 3`.
  `print` writes each value as `tostring` does.
- **What kind of object.** Every class with objects and a global name has `Class.Is(value)`:
  true for an object of the class or of one built on it (`Entity.Is(vehicle)`), false for
  anything else, an id included. It tells a `death.killer` that is a `Player` from one that is a
  `Ped`.

### 1.7 Hooks

```lua
Player.OnDied(function(player, death)
    Thread.Wait(5000)
    player:Spawn(Vector3(-990.0, -2700.0, 20.0))
end)
```

- A hook is registered by calling it with a function. It returns a `Handler`; `handler:Remove()`
  takes it off. A resource's handlers go when it stops. A resource has at most 256.
- The handler's first argument is the object the hook is about. Players, entities and buckets are
  objects, never ids. What does not fit in arguments comes as one plain table, last (`hit`,
  `death`, `proposal`).
- **Every handler runs as its own thread.** `Thread.Wait`, `promise:Await()` and every other
  waiting call work inside it. A handler that waits counts as one of the resource's threads until
  it ends. The one exception is `Resource.OnStopping`: the resource is going, so waiting there is
  an error.
- Handlers run in the order they were registered, the resources in the order they started. Each
  runs until it ends or first waits, then the next one starts. An error in one is logged with the
  resource, the hook and the traceback, and the others still run.
- **Hooks that ask.** Ten hooks are questions: `Vehicle.OnProposed`, `Vehicle.OnEntering`,
  `Pickup.OnPickingUp`, `Streets.OnProposed`, `Player.OnMoneyChanging`, `Player.OnAmmoChanging`,
  `Player.OnDamaged`, `WorldEvent.OnStarting`, `WorldEvent.OnRewarding` (3.12.1) and
  `Player.OnConnecting` (3.1.4). A
  handler that returns `false`, or calls `Event.Cancel()`, refuses; any other result allows. One refusal is enough, and every handler still runs. The answer is what the
  handler returns before it first waits: a handler that waits first has allowed (the debug log
  says so).
- Hooks are the server's own. A resource's own happenings are custom events (`Event.On`,
  `Event.Emit`), which follow the same rules except that they cannot ask: `Event.Cancel()` in an
  event's handler stops the event from reaching the handlers after it.

### 1.8 When something is wrong

Three cases, told apart the same way everywhere:

| Case | What happens | Example |
| --- | --- | --- |
| **A mistake in the script**: a wrong type, a value out of range, an unknown name, a limit reached, a call in the wrong place. | A Lua error naming the function, the argument and what was expected. | `player:SetHealth('full')`, `Vehicle.Create` past the entity limit or off the map |
| **Nothing there**: no such thing, or the object is gone (the player left, the entity was deleted). | Lookups and `Get...` return nil, `Is...` returns false, and anything that would change it does nothing and returns `false, 'gone'`. Never an error. | `Player.Get(99)`, `vehicle:GetPosition()` after `vehicle:Delete()` |
| **The world says no**: the thing is there, the request is valid, the state forbids it. | `false, reason`. | `player:SetHealth(100)` on a dead player: `false, 'dead'` |

`reason` is one word from a fixed list in the reference: `gone`, `dead`, `not-spawned`, `taken`,
`locked`, `too-far`, `bucket`, `not-yours`, `refused`, `full` (no free seat, or the most held
arrivals: 3.1.4), `down` (a ped still down from `ped:KnockDown`, 3.4), and for money `invalid`, `limit`, `not-enough` and `no-account`. Money takes `invalid` for a negative or fractional amount
instead of raising: an amount is data a player typed as often as a mistake in the script. Each method's reference entry lists the ones
it can give.

Work that is awaited fails by raising, in the thread that waits: `task:Await()` raises when the
function failed in the game, `promise:Await()` raises the rejection. Two ends are quiet: when the
player left, or the resource is stopping, the waiting thread simply ends (one line in the debug
log), because nothing the script could do next would matter.

`pcall` works as in Lua for all of this.

### 1.9 At once, or awaited

| Kind of call | Form |
| --- | --- |
| What the server knows or decides (players, entities, buckets, fights, permissions, settings, storage, the database). | Returns at once. |
| What needs an answer from outside the server (HTTP, a player's profile from the portal). | Returns a `Promise`. `promise:Await()` waits for it in a thread; `promise:Then(fn)` does not wait. |
| What runs in a player's game (an in-game function, `player:Preload`, `player:DisableControls`). | Returns a `Task`: a promise that can also be sent messages and cancelled. |
| A native in a player's game. | `player.Native...` sends and returns nothing; `player.Native.Await...` waits for the result (section 4.5). |
| An order to a player's game or a ped (`player:Spawn`, `ped:GoTo`). | Returns at once; a hook tells when it happened (`Player.OnSpawned`, `Ped.OnTaskEnded`). |

`Await` and `Thread.Wait` need a thread: a handler, a command, a timer, `Thread.Create`, or the
script's own top level while the resource loads. There is nowhere else a script runs, so they
always work, except in `Resource.OnStopping`. A thread that awaits sleeps until what it waits
for settles and wakes it; it goes on at that tick or the next, and is not resumed in between.

### 1.10 Units

One unit per quantity, everywhere in the API:

| Quantity | Unit | Changed from today |
| --- | --- | --- |
| Distance, position | Metres, in the game's world coordinates. | |
| Heading | Degrees, the game's own heading. | `player:Spawn` took radians. |
| Duration, timeout, interval | Milliseconds. | A pickup's respawn time was in seconds. |
| Speed, velocity | Metres per second. A ped's walking speed is the game's: 1 walks, 2 runs. | |
| Health, armour | The game's units, as the natives give them. | |
| Weapon and explosion damage | Points of a 100-point health bar. | |
| Time of day | Hour (0 to 23) and minute (0 to 59). | |
| Seats | The game's numbers: -1 the driver's, 0 and up the passengers'. | |
| Ids | Integers. A player's id is small; an entity's is 1048576 and up. | |
| Sizes | Bytes. | |

Server settings keep their own names and units (`vehicle_abandon_seconds`): they are the owner's,
not the API's.

---

## 2. The mapping

Every name the reference lists today, and where it goes. The tables are made from
`docs/api/romevi-api.json` by id and checked against it by count: an id of the reference that is
missing here, or a row here that the reference does not have, fails the check.

| What | Listed today | New home | Merged into another name | Unchanged name | Removed | Internal |
| --- | --- | --- | --- | --- | --- | --- |
| Functions, methods, tables and variables | 226 | 191 | 15 | 3 | 17 | 0 |
| Classes | 7 | 3 | 0 | 4 | 0 | 0 |
| Events | 43 | 28 | 0 | 0 | 1 | 14 |
| Manifest keys | 41 | 1 | 0 | 7 | 33 | 0 |
| **All** | **317** | **223** | **15** | **14** | **51** | **14** |

- **New home**: the same thing under its new name.
- **Merged**: today's second name for something; only the first name moves.
- **Unchanged name**: it is already where it belongs (Lua's own names, `InGameFunction`).
- **Removed**: gone, with the reason and what to write instead.
- **Internal**: an event between the server and the games' framework that no script hears today
  either. It leaves the reference's public part.

So of 317 names, 252 have a place in the new API, 51 are removed and 14 were never a script's.

The rest of the reference is not renamed by this design: the console's 36 commands, the 36 settings
and 13 variables of `server.toml`, and the 31 ACE objects and 7 principals. Their descriptions lose
every mention of another platform (section 7.3). The natives are covered by one rule (2.5).

### 2.1 Functions, methods, tables and variables (226)

Grouped by the reference file that describes them today. **Where** is where it exists today:
`S` server scripts, `I` in-game functions, `L` client scripts (removed as a whole).

**`crates/romevi-server/src/resources/objects.api.toml`** (12)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `AddDoorToSystem` | S | `Door.Add(name, model, position)` | A name instead of a hash the resource picks; the unused arguments are gone. |
| `CreateObject` | S | `Object.Create(model, position)` |  |
| `CreateObjectNoOffset` | S | `Object.Create(model, position)` | A second name for the same thing. |
| `CreatePickup` | S | `Pickup.Create(model, position, respawnMs?)` | Milliseconds now (was seconds). |
| `DoorSystemGetDoorState` | S | `door:IsLocked()` |  |
| `DoorSystemSetDoorState` | S | `door:SetLocked(locked)` | A boolean, not 0 and 1. |
| `FreezeEntityPosition` | S | `ped:SetFrozen(on)`, `object:SetFrozen(on)` |  |
| `GetAllObjects` | S | `Object.All()` | Pickups among them, as `Pickup` objects. |
| `IsDoorRegisteredWithSystem` | S | `Door.Get(name) ~= nil` |  |
| `IsEntityPositionFrozen` | S | `ped:IsFrozen()`, `object:IsFrozen()` |  |
| `IsPickupAvailable` | S | `pickup:IsAvailable()` |  |
| `RemoveDoorFromSystem` | S | `door:Remove()` |  |

**`crates/romevi-script/src/runtime.api.toml`** (45)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `AddEventHandler` | SL | `Event.On(name, handler)` | For a resource's own events only. The server's events are hooks on their class (table 2.3). |
| `CancelEvent` | SL | removed | A handler of an asking hook returns `false` (section 1.7). |
| `Citizen` | SIL | removed | The table is gone. |
| `Citizen.Await` | SL | `promise:Await()` | Also `task:Await()`: a task is a promise. |
| `Citizen.CreateThread` | SL | `Thread.Create(fn)` | A second name for the same thing. |
| `Citizen.SetTimeout` | SL | `Timer.After(ms, fn)` | A second name for the same thing. |
| `Citizen.Trace` | SL | removed | Use `print`. |
| `Citizen.Wait` | SIL | `Thread.Wait(ms?)` | A second name for the same thing. |
| `CreateThread` | SL | `Thread.Create(fn)` |  |
| `GetConvar` | SL | `Server.GetSetting(name, default?)` | Returns the default's type: a string for a string or no default. |
| `GetConvarInt` | SL | `Server.GetSetting(name, default)` | A second name for the same thing. Give a number as the default and a number comes back. |
| `GetCurrentResourceName` | SIL | `Resource.Name` | A property. In a game too. |
| `GetGameTimer` | SIL | `Timer.Now()` | In a game too. |
| `LoadResourceFile` | SL | `Resource.LoadFile(path)` | Only this resource's files, so no resource argument. |
| `Promise:next` | S | `promise:Then(onResolved?, onRejected?)` |  |
| `Promise:reject` | S | `promise:Reject(reason)` |  |
| `Promise:resolve` | S | `promise:Resolve(...)` |  |
| `RegisterNetEvent` | SL | removed | No script runs in a game that could raise one. A page calls `Nui.OnCallback`; an in-game function calls `Server.Report`. |
| `SaveResourceFile` | S | `Files.Write(name, text)` | Into the resource's own folder of files in the server's data folder, never its shipped files. |
| `SetTimeout` | SL | `Timer.After(ms, fn)` | Returns a `Timer`. |
| `TriggerClientEvent` | SL | removed | Client scripts are gone. Use `Nui.Send`, `task:Send`, `player.Native`. |
| `TriggerEvent` | SL | `Event.Emit(name, ...)` |  |
| `TriggerServerEvent` | SL | removed | Client scripts are gone. In a game: `Server.Report(data)`. |
| `Wait` | SIL | `Thread.Wait(ms?)` | In a game too. Works in every handler now. |
| `WasEventCanceled` | SL | removed | Handlers no longer see each other's answers; any `false` refuses. |
| `exports` | SL | `Resource.Export(name, fn)`, `Resource.Import(resource)` | `Resource.Import('bank').Balance(player)`: a dot, no `self`. |
| `json` | SIL | `Json` | The group. In a game too. |
| `json.decode` | SIL | `Json.Decode(text)` |  |
| `json.encode` | SIL | `Json.Encode(value)` |  |
| `norm` | SIL | `vector:Normalized()` |  |
| `print` | SIL | `print(...)` | Lua's own name; unchanged on both sides. |
| `promise` | SL | `Promise` | The class. |
| `promise.all` | SL | `Promise.All(promises)` | Rejects with the first failure. |
| `promise.first` | SL | `Promise.First(promises)` |  |
| `promise.map` | SL | `Promise.Map(items, fn)` |  |
| `promise.new` | SL | `Promise.New(executor?)` |  |
| `quat` | SIL | removed | Nothing in the API takes a quaternion. |
| `require` | S | `require(name)` | Lua's own name; unchanged. Scripts are those of the manifest's `scripts`. |
| `source` | SL | removed | The handler's arguments carry the player (`Player.OnDied(function(player) ... end)`); a command's handler gets `player` first. |
| `vec` | SIL | removed | Name the size: `Vector2`, `Vector3`, `Vector4`. |
| `vec2` | SIL | `Vector2(x, y)` | A second name for the same thing. |
| `vec3` | SIL | `Vector3(x, y, z)` | A second name for the same thing. |
| `vec4` | SIL | `Vector4(x, y, z, w)` | A second name for the same thing. |
| `vector2` | SIL | `Vector2(x, y)` | In a game too. |
| `vector3` | SIL | `Vector3(x, y, z)` | In a game too. |
| `vector4` | SIL | `Vector4(x, y, z, w)` | In a game too. |

**`crates/romevi-script/src/blasts.api.toml`** (9)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `AddExplosion` | S | `World.CreateExplosion(position, type, options?)` | `options = { scale, owner }`. |
| `AddNoBlastZone` | S | `World.AddNoBlastZone(name, position, radius)` |  |
| `RemoveNoBlastZone` | S | `World.RemoveNoBlastZone(name)` |  |
| `SetExplosionAllowed` | S | `World.SetExplosionAllowed(type, allowed)` |  |
| `SetExplosionDamage` | S | `World.SetExplosionDamage(type, damage?, radius?)` |  |
| `SetFireAllowed` | S | `World.SetFireAllowed(allowed)` |  |
| `SetPlayerOnFire` | S | `player:SetOnFire(owner?)` |  |
| `SetProjectileAllowed` | S | `World.SetProjectileAllowed(weapon, allowed)` |  |
| `StartFire` | S | `World.StartFire(position, owner?)` |  |

**`crates/romevi-server/src/resources/peds.api.toml`** (38)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `AddRelationshipGroup` | S | `RelationshipGroup.Create(name)` | Returns the group, not `true` and a hash. |
| `ClearPedSecondaryTask` | S | `ped:ClearTask()` | A second name for the same thing. |
| `ClearPedTasks` | S | `ped:ClearTask()` |  |
| `ClearPedTasksImmediately` | S | `ped:ClearTask()` | A second name for the same thing. |
| `ClearRelationshipBetweenGroups` | S | `group:ClearFeeling(other)` |  |
| `CreatePed` | S | `Ped.Create(model, position, heading?)` | The unused `type` is gone. |
| `CreatePedInsideVehicle` | S | `Ped.CreateInVehicle(model, vehicle, seat?)` |  |
| `GetAllPeds` | S | `Ped.All()` |  |
| `GetEntityHealth` | S | `ped:GetHealth()`, `player:GetHealth()` |  |
| `GetEntityInvincible` | S | `ped:IsInvincible()` |  |
| `GetEntityMaxHealth` | S | `ped:GetMaxHealth()` |  |
| `GetPedArmour` | S | `ped:GetArmour()` |  |
| `GetPedRelationshipGroupHash` | S | `ped:GetGroup()` |  |
| `GetPedTask` | S | `ped:GetTask()` |  |
| `GetRelationshipBetweenGroups` | S | `group:GetFeeling(other)` | nil for none, not 255. |
| `GetSelectedPedWeapon` | S | `ped:GetWeapon()` | nil for none. |
| `GiveWeaponToPed` | S | `ped:GiveWeapon(weapon)` | A name or a hash; the unused arguments are gone. |
| `IsEntityDead` | S | `ped:IsDead()`, `player:IsDead()` | A second name for the same thing. |
| `IsPedDeadOrDying` | S | `ped:IsDead()`, `player:IsDead()` |  |
| `RemoveAllPedWeapons` | S | `ped:RemoveWeapon()` | A second name for the same thing. |
| `RemoveWeaponFromPed` | S | `ped:RemoveWeapon()` |  |
| `SetEntityHealth` | S | `ped:SetHealth(health)` |  |
| `SetEntityInvincible` | S | `ped:SetInvincible(on)` |  |
| `SetPedArmour` | S | `ped:SetArmour(armour)` |  |
| `SetPedMaxHealth` | S | `ped:SetMaxHealth(max)` |  |
| `SetPedRelationshipGroupHash` | S | `ped:SetGroup(group)` |  |
| `SetPlayerHealth` | S | `player:SetHealth(health)` |  |
| `SetRelationshipBetweenGroups` | S | `group:SetFeeling(other, feeling)` | A word, not 0 to 5. |
| `TaskCombatPed` | S | `ped:Attack(target)` |  |
| `TaskEnterVehicle` | S | `ped:EnterVehicle(vehicle, seat?)` |  |
| `TaskFollowNavMeshToCoord` | S | `ped:GoTo(position, speed?)` | A second name for the same thing. |
| `TaskFollowToOffsetOfEntity` | S | `ped:FollowAtOffset(target, offset, speed?)` |  |
| `TaskGoStraightToCoord` | S | `ped:GoTo(position, speed?)` | A second name for the same thing. |
| `TaskGoToCoordAnyMeans` | S | `ped:GoTo(position, speed?)` |  |
| `TaskGoToEntity` | S | `ped:Follow(target, distance?, speed?)` |  |
| `TaskPlayAnim` | S | `ped:PlayAnimation(dictionary, name, options?)` | `options = { duration, flags, aiFlags }`; the unused blends are gone. |
| `TaskStandStill` | S | `ped:StandStill()` |  |
| `TaskWanderStandard` | S | `ped:Wander()` |  |

**`crates/romevi-script/src/api.api.toml`** (25)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `AddSafeZone` | S | Removed (no safe zones) |  |
| `DespawnPlayer` | S | `player:Despawn()` |  |
| `DropPlayer` | S | `player:Kick(reason)` |  |
| `ExecuteCommand` | S | `Command.Run(line)`, `player:RunCommand(line)` | As the resource, or as a player. |
| `GetEntityCoords` | S | `entity:GetPosition()`, `player:GetPosition()` |  |
| `GetNumPlayerIdentifiers` | S | removed | `#player:GetIdentifiers()`. |
| `GetPlayerHealth` | S | `player:GetHealth()` |  |
| `GetPlayerIdentifier` | S | removed | `player.Account` is the portal account; `player:GetIdentifiers()` the list. |
| `GetPlayerIdentifiers` | S | `player:GetIdentifiers()` |  |
| `GetPlayerName` | S | `player.Name` |  |
| `GetPlayerPing` | S | `player:GetPing()` | Nil, not 0, for a player who is not here. |
| `GetPlayerPed` | S | removed | Pass the `Player` wherever an entity is wanted: natives and ped orders take it. |
| `GetPlayers` | S | `Player.All()` | Objects, not ids. |
| `IsAceAllowed` | S | `Resource.IsAllowed(object)` |  |
| `IsPlayerAceAllowed` | S | `player:IsAllowed(object)` |  |
| `IsPlayerAdmin` | S | `player:IsAdmin()` |  |
| `IsPlayerDead` | S | `player:IsDead()` | `false` before the game reported. |
| `IsPrincipalAceAllowed` | S | `Permission.IsAllowed(principal, object)` |  |
| `RegisterCommand` | S | `Command.Register(name, handler, options?)` | `restricted` moves into `options`; the handler gets a `Player` or nil. |
| `RemoveSafeZone` | S | Removed (no safe zones) |  |
| `SetEntityCoords` | S | `entity:SetPosition(position)`, `player:SetPosition(position)` |  |
| `SetFriendlyFire` | S | `Fight.SetFriendlyFire(enabled)` |  |
| `SetPlayerTeam` | S | `player:SetTeam(team?)` |  |
| `SetWeaponDamage` | S | `Fight.SetWeaponDamage(weapon, damage?)` |  |
| `SpawnPlayer` | S | `player:Spawn(position, heading?)` | Heading in degrees now (was radians). |
| `ExecuteCommand` | L | removed | Client scripts are gone. A page sends the line to `Nui.OnCallback`, which calls `player:RunCommand(line)`. |

**`crates/romevi-script/src/natives.api.toml`** (7)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `AwaitNative` | S | `player.Native.Await.<Domain>.<NAME>(...)` | Waits and returns the results. |
| `Citizen.InvokeNative` | S | removed | It only raised an error on the server. |
| `GetHashKey` | SIL | `Hash.Of(name)` | In a game too. |
| `GetModelKey` | SIL | `Hash.Model(name)` | In a game too. |
| `InvokeNative` | S | `player.Native.<Domain>.<NAME>(...)` | Sends and forgets. No `-1`: loop over `Player.All()`. No callback form. |
| `NativeOut` | S | `Native.Out(kind?)` | In a game too. |
| `Citizen.InvokeNative` | IL | removed | No call by hash. Natives are `Native.<Domain>.<NAME>(...)`; the bare globals are gone too. |

**`crates/romevi-script/src/presence.api.toml`** (9)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `ClearDiscordRichPresence` | S | `Discord.ClearPresence(player)`, `Discord.ClearDefaultPresence()` |  |
| `SetDiscordAppId` | S | `Discord.SetPresence(player, { appId = ... })` | For everyone: `Discord.SetDefaultPresence`. |
| `SetDiscordRichPresenceAction` | S | `Discord.SetPresence(player, { buttons = { ... } })` |  |
| `SetDiscordRichPresenceAsset` | S | `Discord.SetPresence(player, { largeImage = ... })` |  |
| `SetDiscordRichPresenceAssetSmall` | S | `Discord.SetPresence(player, { smallImage = ... })` |  |
| `SetDiscordRichPresenceAssetSmallText` | S | `Discord.SetPresence(player, { smallText = ... })` |  |
| `SetDiscordRichPresenceAssetText` | S | `Discord.SetPresence(player, { largeText = ... })` |  |
| `SetDiscordRichPresenceDetails` | S | `Discord.SetPresence(player, { details = ... })` |  |
| `SetRichPresence` | S | `Discord.SetPresence(player, { state = ... })` |  |

**`crates/romevi-server/src/resources/vehicles.api.toml`** (31)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `CreateVehicle` | S | `Vehicle.Create(model, position, heading?)` |  |
| `DeleteEntity` | S | `entity:Delete()` |  |
| `DoesEntityExist` | S | `entity:Exists()` | By id: `Entity.Get(id) ~= nil`. A player: `player:IsConnected()`. |
| `GetAllVehicles` | S | `Vehicle.All()` |  |
| `GetEntityCreator` | S | `entity:GetCreator()` |  |
| `GetEntityHeading` | S | `entity:GetHeading()`, `player:GetHeading()` |  |
| `GetEntityModel` | S | `entity.Model` |  |
| `GetEntityPopulationType` | S | `entity:IsFromStreets()` | A boolean, not 5 and 7. |
| `GetEntitySpeed` | S | `entity:GetSpeed()`, `player:GetSpeed()` |  |
| `GetEntityType` | S | `entity.Kind` | `'vehicle'`, `'ped'`, `'object'` or `'pickup'`. |
| `GetEntityVelocity` | S | `entity:GetVelocity()`, `player:GetVelocity()` |  |
| `GetIsVehicleEngineRunning` | S | `vehicle:IsEngineOn()` |  |
| `GetPedInVehicleSeat` | S | `vehicle:GetOccupant(seat)` | A `Player`, a `Ped` or nil. |
| `GetPedVehicleSeat` | S | `player:GetSeat()`, `ped:GetSeat()` |  |
| `GetVehicleBodyHealth` | S | `vehicle:GetBodyHealth()` |  |
| `GetVehicleDoorLockStatus` | S | `vehicle:GetCondition()` | `VehicleCondition` | Its broken parts: `{ doorsOff, tyresBurst, windowsGone }`, lists of the game's numbers in rising order; empty for a vehicle that is gone. **New.** |
| `vehicle:SetCondition(condition)` | `boolean, reason?` | Exactly these parts are broken in every game; a held part left out comes back with a repair of the whole car. Raises on a number out of range (doors and tyres 0 to 5, windows 0 to 11). `'destroyed'` for a wreck. |
| `vehicle:Repair()` | `boolean, reason?` | No part broken, no dents, engine and body health full, in every game. `'destroyed'` for a wreck. |
| `vehicle:IsLocked()` |  |
| `GetVehicleEngineHealth` | S | `vehicle:GetEngineHealth()` |  |
| `GetVehiclePedIsIn` | S | `player:GetVehicle()`, `ped:GetVehicle()` | nil for none, not 0. |
| `IsVehicleDestroyed` | S | `vehicle:IsDestroyed()` |  |
| `NetworkGetEntityOwner` | S | `entity:GetSimulator()` | A `Player` or nil, not -1. |
| `SetEntityHeading` | S | `entity:SetHeading(heading)` |  |
| `SetEntityRotation` | S | `entity:SetRotation(rotation)` | Degrees: pitch, roll, heading; `entity:GetRotation()` reads it. |
| `SetEntityOrphanMode` | S | `entity:SetLifetime(mode)` | `'resource'`, `'creator'` or `'forever'`, not 0, 1 and 2. |
| `SetEntityVelocity` | S | `entity:SetVelocity(velocity)` |  |
| `SetPedIntoVehicle` | S | `player:PutInVehicle(vehicle, seat?)`, `ped:PutInVehicle(vehicle, seat?)` |  |
| `SetStreetModelAllowed` | S | `Streets.SetModelAllowed(model, allowed)` |  |
| `SetVehicleBodyHealth` | S | `vehicle:SetBodyHealth(health)` |  |
| `SetVehicleDoorsLocked` | S | `vehicle:SetLocked(locked)` | A boolean, not 1 and 2. |
| `SetVehicleDoorOpen`, `SetVehicleDoorShut` | S | `vehicle:SetDoorOpen(door, open)` | One door, open or shut; `vehicle:IsDoorOpen(door)`, `vehicle:GetOpenDoors()` read them. |
| `SetVehicleEngineHealth` | S | `vehicle:SetEngineHealth(health)` |  |
| `SetVehicleEngineOn` | S | `vehicle:SetEngineOn(on)` |  |
| `TaskLeaveVehicle` | S | `player:LeaveVehicle()`, `ped:LeaveVehicle()` |  |
| `WreckVehicle` | S | `vehicle:Destroy()` |  |

**`crates/romevi-server/src/resources/buckets.api.toml`** (14)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `DeleteRoutingBucket` | S | `bucket:Close()` |  |
| `FreezeRoutingBucketTime` | S | `bucket:SetTimeFrozen(frozen)` | On bucket 0 with the owner's `resources_set_weather_time` (protocol 26). |
| `GetEntityRoutingBucket` | S | `entity:GetBucket()` |  |
| `GetPlayerRoutingBucket` | S | `player:GetBucket()` | A `Bucket`. |
| `GetPlayersInRoutingBucket` | S | `bucket:GetPlayers()` |  |
| `GetRoutingBucketTime` | S | `bucket:GetTime()` |  |
| `GetRoutingBucketWeather` | S | `bucket:GetWeather()` |  |
| `GetRoutingBuckets` | S | `Bucket.All()` |  |
| `SetEntityRoutingBucket` | S | `entity:SetBucket(bucket)` |  |
| `SetPlayerRoutingBucket` | S | `player:SetBucket(bucket)` |  |
| `SetRoutingBucketEntityLockdownMode` | S | `bucket:SetEntityLockdown(mode)` |  |
| `SetRoutingBucketPopulationEnabled` | S | `bucket:SetPopulationEnabled(enabled)` |  |
| `SetRoutingBucketTime` | S | `bucket:SetTime(hour, minute)` | On bucket 0 with the owner's `resources_set_weather_time` (protocol 26). |
| `SetRoutingBucketWeather` | S | `bucket:SetWeather(weather, seconds)` | The weather's name or its hash; `seconds` (optional, 0 to 600) changes it over a while. |

**`crates/romevi-script/src/ingame/server.api.toml`** (13)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `DisableControls` | S | `player:DisableControls(controls, pad?)` | No `-1`: call it per player. |
| `InGameFunction` | S | `InGameFunction(fn)` | Unchanged. |
| `InGameFunction:run` | S | `fn:Run(player, ...)`, `fn:RunForAll(...)` | `RunForAll` replaces `run(-1, ...)`. |
| `Preload` | S | `player:Preload(what)` | No `-1`: call it per player. |
| `RegisterKeyMapping` | S | `Key.OnPressed(key, fn)`, `Key.OnReleased(key, fn)` | No event name, description or mapper. |
| `Task:await` | S | `task:Await()` |  |
| `Task:cancel` | S | `task:Cancel()` |  |
| `Task:onDone` | S | `task:Then(onDone?, onFailed?)` | A task is a promise. |
| `Task:onReport` | S | `task:OnReport(fn)` |  |
| `Task:send` | S | `task:Send(data)` |  |
| `TaskGroup:cancel` | S | `group:Cancel()` |  |
| `TaskGroup:onReport` | S | `group:OnReport(fn)` | The handler gets `player, data`. |
| `TaskGroup:send` | S | `group:Send(data)` |  |

**`crates/romevi-server/src/resources/storage.api.toml`** (9)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `GetGameMode` | S | removed | It only ever said `free-roam`: modes are resources. |
| `GetResourceKvp` | S | `Storage.Get(key)` |  |
| `MySQL` | S | `Database` | The group. |
| `MySQL.insert` | S | `Database.Insert(sql, params?)` |  |
| `MySQL.query` | S | `Database.Query(sql, params?)` | One form: it returns the rows. No `.await`, no callback. |
| `MySQL.scalar` | S | `Database.Scalar(sql, params?)` |  |
| `MySQL.transaction` | S | `Database.Transaction(statements)` | Each statement is `{ sql = ..., params = ... }`. |
| `MySQL.update` | S | `Database.Execute(sql, params?)` |  |
| `SetResourceKvp` | S | `Storage.Set(key, value)` | Takes any JSON value, not only text. |

**`crates/romevi-script/src/profiles.api.toml`** (1)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `GetPlayerProfile` | S | `player:GetProfile(fields)` | Returns a promise of `{ shared, refused }`. |

**`crates/romevi-script/src/http.api.toml`** (2)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `PerformHttpRequest` | S | `Http.Request(options):Then(fn)` | Also `Http.Get`, `Http.Post`. One response table. |
| `PerformHttpRequestAwait` | S | `Http.Request(options):Await()` |  |

**`crates/romevi-script/src/nui.api.toml`** (6)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `RegisterNUICallback` | SIL | `Nui.OnCallback(name, fn)` | The handler gets `player, data` (in a game: `data`) and answers by returning. |
| `RegisterNuiCallback` | SL | `Nui.OnCallback(name, fn)` | A second name for the same thing. |
| `SendNUIMessage` | S | `Nui.Send(player, data)`, `Nui.SendAll(data)` | `SendAll` replaces `-1`. |
| `SetNuiFocus` | S | `Nui.SetFocus(player, focus, cursor?)` | No `-1`. |
| `SendNUIMessage` | IL | `Nui.Send(data)` | In a game. |
| `SetNuiFocus` | IL | `Nui.SetFocus(focus, cursor?)` | In a game. |

**`crates/romevi-script/src/ingame/game.api.toml`** (5)

| Today | Where | New home | Note |
| --- | --- | --- | --- |
| `IsKeyDown` | I | `Key.IsDown(key)` | In a game. |
| `IsKeyJustPressed` | I | `Key.WasPressed(key)` | In a game. |
| `IsKeyJustReleased` | I | `Key.WasReleased(key)` | In a game. |
| `OnMessage` | I | `Server.OnMessage(fn)` | In a game. |
| `Report` | I | `Server.Report(data)` | In a game. |

### 2.2 Classes (7)

| Today | New home | Note |
| --- | --- | --- |
| `InGameFunction` | `InGameFunction` | Methods in PascalCase. |
| `Promise` | `Promise` | `state` and `value` become `promise:GetState()` and `promise:Await()`. |
| `Task` | `Task` | A `Promise` with `Send`, `OnReport`, `Cancel`; `player` becomes `task.Player`, `state` `task:GetState()`. |
| `TaskGroup` | `TaskGroup` |  |
| `vector2` | `Vector2` | `#v` becomes `v:Length()`. |
| `vector3` | `Vector3` | `#v` becomes `v:Length()`; `.xy` becomes `v:ToVector2()`. |
| `vector4` | `Vector4` | `.xy` and `.xyz` become `v:ToVector2()` and `v:ToVector3()`. |

### 2.3 Events (44)

The 28 events resources hear become hooks. `source` is gone from all of them: the player it named
is an argument, or a field (`reporter`) where there may be none.

| Event today | Heard by | New home | Note |
| --- | --- | --- | --- |
| `onResourceStart` | resources | `Resource.OnStarted(fn(name))` |  |
| `onResourceStop` | resources | `Resource.OnStopping(fn(name))` | The one hook whose handler cannot wait. |
| `playerDropped` | resources | `Player.OnLeft(fn(player, reason))` |  |
| `playerJoining` | resources | `Player.OnJoining(fn(player))` |  |
| `romevi:commandReply` | resources | `Command.OnReply(fn(player, text))` |  |
| `romevi:enteredVehicle` | resources | `Vehicle.OnEntered(fn(vehicle, player, seat, fromSeat))` |  |
| `romevi:enteringVehicle` | resources | `Vehicle.OnEntering(fn(vehicle, player, seat))` | Asks. |
| `romevi:entityCreated` | resources | `Entity.OnCreated(fn(entity, creator))` | `creator` is a `Player`, a resource's name or nil. |
| `romevi:entityRemoved` | resources | `Entity.OnRemoved(fn(entity, reason))` |  |
| `romevi:entitySimulatorChanged` | resources | `Entity.OnSimulatorChanged(fn(entity, simulator, previous))` | Players or nil. The generation count is not handed over. |
| `romevi:explosion` | resources | `World.OnExplosion(fn(explosion))` | `explosion = { type, position, scale, owner, weapon, projectile, vehicle, reporter }`. |
| `romevi:fire` | resources | `World.OnFire(fn(fire))` | `fire = { position, owner, player, vehicle, weapon, reporter }`. |
| `romevi:leftVehicle` | resources | `Vehicle.OnLeft(fn(vehicle, player, seat))` |  |
| `romevi:pedDamaged` | resources | `Ped.OnDamaged(fn(ped, hit))` | `hit = { attacker, weapon, damage, health, bone, part }`. |
| `romevi:pedDied` | resources | `Ped.OnDied(fn(ped, death))` | `death = { killer, weapon, bone, part }`; `killer` is a `Player`, a `Ped` or nil. |
| `romevi:pedLeftVehicle` | resources | `Vehicle.OnPedLeft(fn(vehicle, ped, seat))` |  |
| `romevi:pedRevived` | resources | `Ped.OnRevived(fn(ped))` |  |
| `romevi:pedTaskEnded` | resources | `Ped.OnTaskEnded(fn(ped, task, number))` |  |
| `romevi:pickingUp` | resources | `Pickup.OnPickingUp(fn(pickup, player))` | Asks. |
| `romevi:pickupCollected` | resources | `Pickup.OnCollected(fn(pickup, player))` |  |
| `romevi:pickupRespawned` | resources | `Pickup.OnRespawned(fn(pickup))` |  |
| `romevi:playerDamaged` | resources | `Player.OnDamaged(fn(player, hit))`, asked before the damage is dealt | `hit = { attacker, weapon, damage, health, bone, part, cause }`; `attacker` is a `Player`, a `Ped` or nil. |
| `romevi:playerDied` | resources | `Player.OnDied(fn(player, death))` | `death = { killer, weapon, bone, part }`; `killer` is a `Player` or nil. |
| `romevi:playerSpawned` | resources | `Player.OnSpawned(fn(player))` | The token is not handed over. |
| `romevi:projectile` | resources | `World.OnProjectile(fn(player, projectile))` | `projectile = { id, weapon, position, velocity }`. |
| `romevi:streetEntity` | resources | `Streets.OnProposed(fn(player, proposal))` | Asks. `proposal = { model, kind, position }`. |
| `romevi:vehicleDestroyed` | resources | `Vehicle.OnDestroyed(fn(vehicle))` |  |
| `romevi:vehiclePlateChanged` | resources | `Vehicle.OnPlateChanged(fn(vehicle, plate, previous))` |  |
| `romevi:vehicleFilledUp` | resources | `Vehicle.OnFilledUp(fn(vehicle, player, fillUp))` | Protocol 42; `fillUp = { from, to, cost }`. |
| `romevi:vehicleConditionChanged` | resources | `Vehicle.OnConditionChanged(fn(vehicle, condition, previous))` |  |
| `romevi:vehicleAlarmChanged` | resources | `Vehicle.OnAlarmChanged(fn(vehicle, on, reason, player))` | `reason` `game`, `resource`, `timeout` or `destroyed`; `player` the one whose game said it. |
| `romevi:vehicleProposed` | resources | `Vehicle.OnProposed(fn(player, proposal))` | Asks. `proposal = { model, position, heading }`. |
| `routingBucketClosed` | resources | `Bucket.OnClosed(fn(bucket))` |  |
| `romevi:teleport` | game | internal: not part of the API | As above. |
| `romevi:world` | game | internal: not part of the API | The server's word to the games' framework. No script hears it. |
| `romevi:blastRefused` | internal | internal: not part of the API |  |
| `romevi:command` | internal | removed | Only a client script's `ExecuteCommand` sent it. |
| `romevi:damage` | internal | internal: not part of the API |  |
| `romevi:pickup` | internal | internal: not part of the API |  |
| `romevi:proposal` | internal | internal: not part of the API |  |
| `romevi:refused` | internal | internal: not part of the API |  |
| `romevi:relationships` | internal | internal: not part of the API |  |
| `romevi:seat` | internal | internal: not part of the API |  |
| `romevi:seatOrder` | internal | internal: not part of the API |  |
| `romevi:spawn` | internal | internal: not part of the API |  |
| `romevi:spawned` | internal | internal: not part of the API |  |
| `romevi:appearance` | internal | internal: not part of the API |  |
| `romevi:street` | internal | internal: not part of the API |  |
| `romevi:streets` | internal | internal: not part of the API |  |

Since protocol 19 the rows marked "game" and "internal" are no events at all: the server's word
to a game is a typed order (`ToClient::Order`, `romevi-session/src/order/`) named after the event
that carried it (`romevi:spawn` is the order `spawn`; `romevi:street` is `streetAnswer`,
`romevi:appearance` `appearances`), and the answer to a spawn is the packet `spawned`. The
reference has no events (`docs/api/romevi-api.json` schema 3): what resources hear is in the
hooks, and the hooks' payloads are `[[shape]]`s.

### 2.4 Manifest keys (41)

| Key today | Today | New | Note |
| --- | --- | --- | --- |
| `after_level_meta` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `author` | ignored | `author` | Text for people. |
| `before_level_meta` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `client_scripts` (`client_script`) | read | removed | Client scripts are gone. |
| `clr_disable_task_scheduler` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `convar_category` | ignored | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `data_file` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `dependencies` | read | `dependencies` (`dependency`) |  |
| `dependency_escrow` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `description` | ignored | `description` | Text for people; `resources` shows it. |
| `disable_lazy_natives` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `escrow_ignore` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `export` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `exports` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `files` | read | `files` (`file`) | No longer sent to players for scripts; a page's files still are. |
| `fx_version` | ignored | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `game` | ignored | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `games` | ignored | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `legacy_client_scripts` | read | removed | Client scripts are gone. |
| `loadscreen` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `loadscreen_cursor` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `loadscreen_manual_shutdown` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `lua54` | ignored | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `name` | ignored | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `node_version` | ignored | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `provide` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `provides` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `rdr3_warning` | ignored | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `replace_level_meta` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `repository` | ignored | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `server_export` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `server_exports` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `server_only` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `server_scripts` (`server_script`) | read | `scripts` (`script`) | There is one kind of script. |
| `shared_scripts` (`shared_script`) | read | removed | List them first in `scripts`. |
| `this_is_a_map` | ignored, with a warning | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `ui_page` | read | `ui_page` |  |
| `ui_sites` | read | `ui_sites` (`ui_site`) |  |
| `use_experimental_fxv2_oal` | ignored | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `use_fxv2_oal` | ignored | removed | An unknown key now: the resource does not start, and the error names the key and its line. |
| `version` | ignored | `version` | Text for people. |

### 2.5 Natives (one rule for 6,829)

| Today | New | Note |
| --- | --- | --- |
| `InvokeNative(player, 'NAME', ...)`, `AwaitNative(player, 'NAME', ...)` | `player.Native.<Domain>.NAME(...)`, `player.Native.Await.<Domain>.NAME(...)` | 6,816 callable natives, each under its one domain. |
| `NAME(...)` as a global in an in-game function | `Native.<Domain>.NAME(...)` | |
| The `PascalCase` spelling of each native (`SetPedArmour`) | removed | One spelling: the game's. |
| The 465 natives' older names (aliases) | removed as callable names | Search still finds the native by them. |
| A call by hash (`0x...`) | removed | A native without a name is not in the API: 11 unnamed ones, and the 2 that crash the game on purpose. |
| The drawable and texture counts (`GetNumberOfPedDrawableVariations`, `GetNumberOfPedPropDrawableVariations`, `GetNumberOfPedTextureVariations`, `GetNumberOfPedPropTextureVariations`, `GetNumHairColors`, the head overlay counts) | `#Wardrobe.GetPieces(model, category)`, the `count` of `Wardrobe.GetCategories(model)` | This game has no drawable or texture numbers: a component or prop slot is a category, a drawable is a piece, and another colour of a shop garment is another piece of the same category. The game's own kit listing natives hand over script arrays a resource cannot read, and are refused (3.39). |

---

## 3. Classes and groups

Every class and group in full. In the signatures `?` marks an optional argument, `A|B` a choice,
`T[]` a list. **New** marks what the server cannot do today (section 11 says in which phase it is
built); everything else is today's behaviour under its new name. Limits are today's unless said.

Shared argument types:

| Type | Accepts |
| --- | --- |
| `position` | A `Vector3`, a `Vector4` (its `w` is ignored unless said), or a table with `x`, `y`, `z`. |
| `model` | A model's name (`'airbus'`) or its 64-bit key (`Hash.Model(name)`). |
| `weapon` | A weapon's `WEAPONSPEC_` name or its 32-bit hash. |
| `bucket` | A `Bucket` or its number, 0 to 4294967295. |
| `target` | A `Player`, a `Ped` or a `Vehicle`, or its id. |

### 3.1 `Player`

A player connected to the server. Server scripts only.

| Find | Returns | Meaning |
| --- | --- | --- |
| `Player.Get(id)` | `Player?` | The player with this id; nil when there is none. |
| `Player.GetByAccount(account)` | `Player?` | The connected player of this portal account. **New.** |
| `Player.All()` | `Player[]` | Every player in the server's world, by id. |
| `Player.Count()` | `integer` | How many there are. **New.** |
| `Player.GetArrivals()` | `Arrival[]` | Everyone connecting now, while resources decide on them, oldest first (3.1.4). **New (protocol 27).** |
| `Player.GetMoney(account)` | `{ cash, bank }?` | The balances of a portal account, connected or not; nil when the server never saw it. **New.** |
| `Player.SetMoney(account, cash, bank)` | `boolean, reason?` | Sets both for a portal account, connected or not. `invalid`, `limit`. **New.** |

| Property | Type | Meaning |
| --- | --- | --- |
| `player.Id` | `integer` | The server's id for this connection. |
| `player.Name` | `string` | Their name. |
| `player.Account` | `string` | Their portal account (`account:3f2a-77`): the same on every server and across name changes. Save a player's data under it. |
| `player.Native` | natives | The natives of this player's game (section 4.5). |

| Method | Returns | Meaning |
| --- | --- | --- |
| `player:IsConnected()` | `boolean` | Whether they are still here. |
| `player:GetPing()` | `integer?` | The round trip to their game in milliseconds, as the connection measures it. |
| `player:GetTimeOnline()` | `integer?` | Whole seconds since their game joined; a seat taken back keeps its time. **New.** |
| `player:GetIdentifiers()` | `string[]` | Their identifiers, the account first. Put `identifier.` in front of one to name the player in an ACE. |
| `player:IsAdmin()` | `boolean` | Whether they are in `group.admin`. |
| `player:IsAllowed(object)` | `boolean` | Whether they are allowed an ACE object (`'command.kick'`). |
| `player:Kick(reason)` | `boolean` | Disconnects them; the text is shown to them ("You were removed from this server: <reason>", protocol 27). |
| `player:RunCommand(line)` | `boolean` | Runs a command line as this player, with their permissions. |
| `player:Spawn(position, heading?)` | `boolean` | Orders their game to put them in the world there. `Player.OnSpawned` follows when the game has. Also brings a dead player back. A `Vector4` gives the heading. |
| `player:Despawn()` | `boolean` | Takes them out of the world; they stay connected, hidden. |
| `player:IsSpawned()` | `boolean` | Whether they are in the world. **New.** |
| `player:GetSpawnState()` | `string?` | Whose turn their spawn is: `'none'`, `'held'` (by any resource), `'ordered'` or `'spawned'`; nil once they left. **New.** |
| `player:GetPosition()` | `Vector3?` | Where they are; nil before their game reported. |
| `player:GetHeading()` | `number?` | Which way they face, in degrees (0 to under 360); nil before their game reported. |
| `player:GetVelocity()` | `Vector3?` | How they move, in metres per second: their vehicle's while they ride one. |
| `player:GetSpeed()` | `number?` | How fast they move, in metres per second. |
| `player:SetPosition(position)` | `boolean, reason?` | Moves them: their game is ordered to. `not-spawned`. |
| `player:GetHealth()` | `number?` | Their health. |
| `player:SetHealth(health)` | `boolean, reason?` | Sets it, at most their maximum. 0 kills them (nobody's kill). `dead`, `not-spawned`. |
| `player:IsDead()` | `boolean` | Whether they are dead; false before their game reported. |
| `player:GetArmour()` | `number` | Their armour. **New.** |
| `player:SetArmour(armour)` | `boolean, reason?` | Sets it, 0 to 100. The server keeps it and their game applies it. **New.** |
| `player:GiveWeapon(weapon, options?)` | `boolean, reason?` | Puts this weapon in their hands: one weapon, as a ped has. `options.attachments`: the attachments on it, by name or hash. **New.** |
| `player:GiveAmmo(weapon, rounds)`, `player:RemoveAmmo(weapon, rounds)`, `player:SetAmmo(weapon, rounds)` | `boolean, reason?` | The rounds of what the weapon takes, held by the server by kind of ammunition; 0 to 9999. `GiveWeapon`'s `options.ammo` gives some with it. **New.** |
| `player:GetAmmo(weapon)` | `integer` | The rounds of what the weapon takes. **New.** |
| `player:GetAllAmmo()` | `table` | Rounds by kind of ammunition (its hash). **New.** |
| `player:RemoveWeapon(weapon?)` | `boolean` | Takes the weapon the server gave and its attachments, or the one named, out of the inventory. **New.** |
| `player:SetWeaponAttachments(attachments)` | `boolean, reason?` | Replaces the attachments on the server's weapon; every game puts them on. `unarmed`. **New (protocol 21).** |
| `player:GetWeaponAttachments()` | `integer[]` | Their hashes, in the order given. **New (protocol 21).** |
| `player:GetWeapon()` | `integer?` | The hash of the weapon the server gave, or nil. **New.** |
| `player:SetAttributeRank(attribute, rank)` | `boolean, reason?` | Sets one of their character's attribute ranks (the game's number for the stat, 0 to 40; a rank 0 to 100). Kept by this server for their portal account (never shared with other servers) and put on their character at once, at each join, spawn and skin, until the game reads it back (up to 10 seconds). Which number is which stat is not yet checked in the game. Out of range raises. `gone`. **New (protocol 27).** |
| `player:GetAttributeRank(attribute)` | `integer?` | The rank this server keeps for it; nil for the game's own. **New.** |
| `player:ClearAttributeRank(attribute)` | `boolean, reason?` | Forgets the kept rank; their game gives the attribute back its own rank. `gone`. **New.** |
| `player:SetSkin(skin)` | `Promise` | Makes them a person of a model and its wardrobe's pieces (`variants`: a piece's colour key, protocol 23; `height`: one of the game's grown-up heights in centimetres, protocol 39), in their game and for everyone; kept by this server for their portal account once made (never on the portal, never shared with other servers), and made again at their next join before the spawn. Resolves with `{made, missing, reason}` (`reason` `'unsupported'`: made without its height); `gone`, `timeout`. **New (protocol 20).** |
| `player:GetSkin()` | `Skin?` | The skin they have, or nil for the story character. **New.** |
| `player:ClearSkin()` | `Promise` | Back to the story character; the kept skin is removed. **New.** |
| `player:PreviewSkin(skin?, position?, heading?)` | `Promise` | A still person only they see (a preview before a skin is chosen); nil removes it; it goes when the resource stops. **New.** |
| `player:SetSpawnHold(held)` | `boolean` | Holds their spawn while this resource needs it (a screen before the world); goes with the resource. **New.** |
| `player:SetTeam(team?)` | `boolean` | Their team, for friendly fire: a name of 1 to 64 bytes, or nil for none. |
| `player:SetCollidesWith(other, collides)` | `boolean` | `false`: they and `other` pass through each other in every game, on foot and in cars; `true` lets go. Held per resource; the server keeps at most 4,096 pairs; each game applies the nine nearest. **New** (protocol 21). |
| `player:HasCollisionWith(other)` | `boolean` | False while any resource makes them pass, by pair or by `SetCollidesWithPlayers`. **New.** |
| `player:SetCollidesWithPlayers(collides)` | `boolean` | `false`: they pass through every other player, later joiners too; `true` lets go. Held per resource. **New** (protocol 21). |
| `player:HasCollisionWithPlayers()` | `boolean` | False while any resource makes them pass through every player. **New.** |
| `player:Spectate(target, look?)` | `boolean, reason?` | Their game watches a place (looking at `look`), another player or a shared entity from a camera the server places, their body parked; their view follows the feed and no rule picks their game for a place. Held by one resource; goes with it. `gone`, `not-spawned`, `bucket`, `not-yours`, `refused`. **New** (protocol 27). |
| `player:StopSpectating()` | `boolean, reason?` | Their camera and body back. `gone`, `not-yours`. **New** (protocol 27). |
| `player:IsSpectating()` | `boolean` | Whether a resource made them a spectator. **New.** |
| `player:GetTeam()` | `string?` | Their team. **New.** |
| `player:Carry(other)` | `boolean, reason?` | They pick `other` up with the game's own carry, seen in every game; the server checks (both in the world, alive, on foot, one bucket, within 3 m, neither in a carry) and ends it on a drop, the resource's stop, a death, a leave, a vehicle, a bucket change, a teleport or 10 m apart. `gone`, `not-spawned`, `dead`, `in-vehicle`, `bucket`, `too-far`, `taken`. **New** (protocol 27). |
| `player:Drop()` | `boolean` | Ends the carry they are in, either side. **New.** |
| `player:GetCarrier()`, `player:GetCarried()` | `Player?` | Who carries them, whom they carry. **New.** |
| `player:GetCash()`, `player:GetBank()` | `integer` | Their cash and bank balance, as the server keeps them per portal account (3.1.2). **New.** |
| `player:SetCash(amount)`, `player:AddCash(amount)`, `player:RemoveCash(amount)` | `boolean, reason?` | Change their cash. `invalid`, `limit`, `not-enough` (remove), `gone`, `no-account`. **New.** |
| `player:SetBank(amount)`, `player:AddBank(amount)`, `player:RemoveBank(amount)` | `boolean, reason?` | The same for the bank. **New.** |
| `player:Deposit(amount)`, `player:Withdraw(amount)` | `boolean, reason?` | Cash to bank and back, both balances in one change. `invalid`, `not-enough`, `limit`, `gone`, `no-account`. **New.** |
| `player:SetOnFire(owner?)` | `boolean, reason?` | Sets them alight; `owner` is the player blamed. |
| `player:SetGameSystem(name, enabled?)` | `boolean, reason?` | Turns one game system or place type (a `server.toml` switch's name: `phone`, `weapon_wheel`, `atms`, ...) on or off in this player's game only, as this resource's rule; nil takes the rule back. A player's rule beats their bucket's (`bucket:SetGameSystem`), a bucket's beats the owner's; between resources the later call wins. Kept with the seat, gone when they leave or the resource stops. An unknown name is a Lua error naming the closest one. `gone`. **New.** |
| `player:IsGameSystemEnabled(name)` | `boolean` | What this player's game is told now: their rules, else their bucket's, else the owner's setting. **New.** |
| `player:GetGameSystems()` | `table?` | Every game system and place type with its value for this player; nil once they left. **New.** |
| `player:SetUnlock(item, unlocked?)` | `boolean, reason?` | This resource's rule for one item (its name or hash; a vehicle part's shop item, `vehiclemod_...`) in this player's game: true unlocked, false the game's own lock even while its kind (`unlock_...`) is on, nil takes the rule back. Between resources the later call wins. Kept with the seat, gone when they leave or the resource stops. `gone`, `unknown-item`, `limit` (4,096 items). **New (protocol 42).** |
| `player:IsUnlocked(item)` | `boolean` | What the server tells their game about the item: a rule, else its kind's switch; false for an item of no known kind and once they left. **New (protocol 42).** |
| `player:GetUnlocks()` | `table?` | The rules in force, item hash to boolean; nil once they left. **New (protocol 42).** |
| `player:GetBucket()` | `Bucket` | The routing bucket they are in. |
| `player:SetBucket(bucket)` | `boolean` | Moves them to another bucket. |
| `player:GetVehicle()` | `Vehicle?` | The vehicle they sit in. |
| `player:GetSeat()` | `integer?` | The seat they sit in. |
| `player:PutInVehicle(vehicle, seat?)` | `boolean, reason?` | Seats them at once (the driver's seat if left out); whoever had the seat is put out. `bucket`, `too-far`. |
| `player:LeaveVehicle()` | `boolean` | Orders them out of their vehicle. |
| `player:GetProfile(fields)` | `Promise` | Asks the portal for fields of their profile (3.1.1). |
| `player:Preload(what)` | `Task` | Loads models, animation dictionaries and collision in their game (5.5). |
| `player:DisableControls(controls, pad?)` | `Task` | Disables game controls in their game until the task is cancelled (5.5). |
| `player:SetInvincible(on)` | `boolean, reason?` | Nothing in the world hurts them: the referee refuses every hit, explosion and fire, their game takes no damage; `SetHealth` still works. One value per player, last call wins, kept with the seat (respawns, skins, buckets, `RESUME`), gone on leave. `gone`. **New (protocol 28).** |
| `player:IsInvincible()` | `boolean` | False once they left. **New.** |
| `player:SetFrozen(on)` | `boolean, reason?` | Their game holds them in place, and the vehicle they drive. Kept like `SetInvincible`; the server does not police the motion. `gone`. **New (protocol 28).** |
| `player:IsFrozen()` | `boolean` | False once they left. **New.** |
| `player:AttachTo(target, options?)` | `boolean, reason?` | Fastens them to a `Player`, `Ped`, `Vehicle` or `Object` (or its id); every game shows it; replaces what they had. `options`: `bone` (a name or a 32-bit tag; nil the origin), `offset`, `rotation` (`Vector3`), `collision` (false). `gone`, `not-spawned`, `dead`, `bucket`, `too-far` (50 m), `invalid` (themselves, a ring). **New (protocol 36).** |
| `player:Detach()` | `boolean` | Lets them go where they are; false when fastened to nothing. **New.** |
| `player:GetAttachedTo()` | `Player\|Entity?, AttachOptions?` | What they are fastened to and how. **New.** |
| `player:GetAttached()` | `Player[]` | The players fastened to this player. **New.** |
| `Player.OnDetached(fn)` | `Handler` | `fn(player, target, reason)`: `detached`, `target-gone` (target nil), `target-died`, `bucket`, `spawned`, `moved`. Their own death keeps it; their leaving is `Player.OnLeft` alone. While fastened their game takes no seat (`attached`); `PutInVehicle` lets go first. Chains up to 8 deep. **New.** |
| `player:IsAiming()` | `boolean` | Their last sample said they aim. **New (protocol 37).** |
| `player:GetAimPosition()` | `Vector3?` | The world point they aim or shoot at; nil while they do neither. **New.** |
| `player:GetAimTarget()` | `Player\|Ped\|Vehicle\|Object?` | The shared thing they aim at (their game's word, taken within 300 m and in their bucket); nil for nothing or the game's own. **New.** |
| `Player.OnShot(fn)` | `Handler` | `fn(player, shot)`: every shot the server takes from their game, before the referee judges it. `shot = { weapon, origin, direction, hit, target, position, bone, part }`. Does not ask; not for peds' shots, a spectator or a player out of the world. **New.** |
| `Player.OnAimingAt(fn)` | `Handler` | `fn(player, target, previous)`: what they aim at changed; `target` nil when nothing shared or they stopped. **New.** |
| `player:GetHeldWeapon()` | `integer?` | The 32-bit hash of the weapon in their hand, as their game last reported it (a claim, as a shot's weapon is); nil before the first report since their spawn, when it reported none (0), while they spectate or are out of the world. Bare hands come back as the game's own value. **New.** |
| `Player.OnHeldWeaponChanged(fn)` | `Handler` | `fn(player, weapon, previous)`: the weapon in their hand changed; either may be nil. The first report after a spawn is the start and is not told; a seat taken back keeps it; at most 4 changes a second (burst 4), the newest told once there is room. Does not ask; not for a spectator or a player out of the world. No method selects a weapon: scripts call the native. **New.** |

A `Player` is also accepted wherever an entity of their game is wanted: as a native's ped or
entity argument, as a ped's target, as an argument of an in-game function. There is no separate
"player ped" to ask for.

| Hook | Handler | When |
| --- | --- | --- |
| `Player.OnConnecting(fn)` | `fn(arrival)` | **Asks.** Their game asked to join and passed the server's own checks; they have no seat yet (3.1.4). **New (protocol 27).** |
| `Player.OnConnectingEnded(fn)` | `fn(arrival, outcome)` | A wait a resource held or refused ended: `'joined'` (just before `OnJoining`), `'refused'` or `'left'`. **New (protocol 27).** |
| `Player.OnJoining(fn)` | `fn(player)` | Their game reached the server's world. They are hidden until a resource spawns them. |
| `Player.OnLeft(fn)` | `fn(player, reason)` | They are gone. `reason` is `'left'`, `'disconnected'`, `'reconnected'`, `'kicked'` or `'crashed'`. The object's properties still read. |
| `Player.OnSpawned(fn)` | `fn(player)` | Their game confirmed a spawn: they are in the world and others see them. |
| `Player.OnDamaged(fn)` | `fn(player, hit)` | The server lowered their health. `hit = { attacker, weapon, damage, health, bone, part, cause }`: `attacker` a `Player`, a `Ped` or nil; `cause` `'explosion'`, `'fire'` or nil for a hit. |
| `Player.OnDied(fn)` | `fn(player, death)` | They died. `death = { killer, weapon, bone, part }`: `killer` a `Player`, a `Ped` or nil. |
| `Player.OnCarried(fn)` | `fn(carrier, carried)` | A carry started (`player:Carry`). **New.** |
| `Player.OnCarryEnded(fn)` | `fn(carrier, carried, reason)` | A carry ended: `reason` `'dropped'`, `'stopped'`, `'died'`, `'left'`, `'in-vehicle'`, `'bucket'`, `'teleported'` or `'too-far'`. Either may have left; their objects' properties still read. **New.** |
| `Player.OnSightGained(fn)` | `fn(viewer, target)` | The server started sending `target` to `viewer`'s game (3.42). **New.** |
| `Player.OnSightLost(fn)` | `fn(viewer, target)` | The server stopped sending `target` to `viewer`'s game (3.42). **New.** |
| `Player.OnMoneyChanged(fn)` | `fn(player, change)` | A balance of theirs changed. `change = { account, old, new, cause }`: `account` `'cash'` or `'bank'`; `cause` `'script'`, `'purchase'`, `'transfer'`, `'gain'`, `'spend'` or `'console'`. Heard after the call that made it, once per balance. **New.** |
| `Player.OnAmmoChanged(fn)` | `fn(player, change)` | Rounds changed other than by a shot: `{ ammo, old, new, cause }`, `cause` `'script'` or `'gain'`. **New.** |
| `Player.OnAmmoChanging(fn)` | `fn(player, change)` | **Asks.** The game's own world gave rounds. They are taken back unless a handler returns `true`: the one hook where silence refuses. **New.** |
| `Player.OnMoneyChanging(fn)` | `fn(player, change)` | **Asks.** Their game changed its own money (a transfer, a gain, a spend). Return `false` to refuse: the server's balances stay. A resource's own change and the console's are not asked. **New.** |
<!-- bone: the game's bone tag (a joaat hash of the bone's name), 0 unknown. part: 'head', 'neck', 'torso', 'pelvis', 'leftArm', 'rightArm', 'leftHand', 'rightHand', 'leftLeg', 'rightLeg', 'leftFoot', 'rightFoot', or nil; the server names it from the tag. A death's bone and part are the killing blow's. -->

#### 3.1.1 Profiles

`player:GetProfile({ 'username', 'avatar' })` returns a promise of
`{ shared = { username = 'ana' }, refused = { 'avatar' } }`. The fields are `avatar`, `username`,
`nickname`, `email` and `about`. The values come from the portal, never from the player's PC; the
player decides field by field for this server, is asked at most once per field in a play session,
and has two minutes to answer. A shared but empty field is `''`. The promise rejects only when the
portal cannot be reached. The consent rules are today's and are not changed by this design.

#### 3.1.2 Money

The server keeps two balances per portal account and per server: cash and bank, each a whole
number from 0 to 2,147,483,647 (the game's own counter). A change past it is refused with
`limit` and nothing changes; there is no silent clamp, and the database's `CHECK` holds the same
range. Taking more than there is gives `not-enough` and takes nothing. A deposit or a withdrawal
is one transaction; the limit counts on the receiving side. An account seen for the first time
starts with the owner's `money_start_cash` and `money_start_bank`, once. The console's `money`
(ACE `command.money`) shows and changes a connected player's balances, heard as cause
`'console'`. `money_from_game` says what the game's own gains need: `on` and `log` nothing, `spend` a handler
that returns `true`, and `off` refuses them before any handler is asked.

`set money_enabled off` (live, default on) turns the server's money off for resources that keep
their own: the changing methods answer `false, 'unsupported'`, `GetCash`/`GetBank` give 0 and
`Player.GetMoney` nil, `Player.OnMoneyChanged` and `Player.OnMoneyChanging` are never heard
(the game's own changes are refused unasked), no account is first seen and no start amounts
are given, and the console's `money` answers "Money is off on this server (set money_enabled
on)." The stored balances stay untouched in `world.sqlite`. The features order lays
`money_hud = false` over what every player is sent, whatever the owner or `player:SetGameSystem`
set; the order differs, so it is sent again at once. Resources read it with
`Server.GetSetting('money_enabled', true)`; no new method.

#### 3.1.3 Data

Named values per player that every resource shares, on the server only. **New.**

| Method | Returns | Meaning |
| --- | --- | --- |
| `player:SetData(key, value, { persist })` | `true`, or `false, why` | Sets a key (1 to 64 bytes) to a JSON value (up to 64 KiB); nil removes it. At most 256 keys (`limit`). `persist = true` saves it for the portal account (`no-account` without one); the latest setting of a key decides whether it is saved. |
| `player:GetData(key)` | `any` | A copy of the value, or nil. |
| `player:GetAllData()` | `table` | Every key and value. |
| `player:IsDataPersisted(key)` | `boolean` | Whether it is saved. |
| `player:ClearData(key?)` | `true`, or `false, why` | One key, or all, saved ones included. |

Saved values live in `world.sqlite` (table `player_data`, per account and key) and are back before
`Player.OnJoining` at the next join. `Player.OnDataChanged(fn(player, change))` runs in every
resource after each real change: `change` has `key`, `value`, `old`, `persisted` and `resource`.
Nothing is sent to games: a resource sends what a page should show.

#### 3.1.4 Arrivals

A player while they connect, before their seat: an `Arrival` (no global name, like `Handler`),
handed to `Player.OnConnecting`. **New (protocol 27).** A held arrival has no player id, takes no
slot of `sv_maxclients`, is not in `Player.All()` and not in the roster: queues exist because a
server is full, so a held player must not need a seat.

| Entry | Returns | Meaning |
| --- | --- | --- |
| `arrival.Name` | `string` | The name they will have. |
| `arrival.Account` | `string?` | Their portal account (`account:...`); nil without one. |
| `arrival:GetIdentifiers()` | `string[]` | As `player:GetIdentifiers()`. |
| `arrival:IsWaiting()` | `boolean` | True until they are let in, refused or gone. |
| `arrival:Hold(message?, progress?)` | `boolean, reason?` | This resource holds them. Only inside its `OnConnecting` handler before the first wait (elsewhere a Lua error). `message` 1 to 128 bytes, `progress` 0 to 1 or nil for no bar. `full` past `sv_connecting_max`. |
| `arrival:SetMessage(message, progress?)` | `boolean, reason?` | Changes what this resource shows. `gone`; a Lua error when this resource does not hold. Sent at most 4 times a second; the latest wins. |
| `arrival:Allow()` | `boolean, reason?` | This resource lets go; the last hold's `Allow` seats them now. `full`: no free seat, the hold stays; `gone`. |
| `arrival:Refuse(message?)` | `boolean` | They are not let in; up to 256 bytes, shown by the launcher. Any resource may refuse a waiting arrival. |
| `arrival:GetPlayer()` | `Player?` | The player they became; nil before and when refused. |

- Returning `false` or `Event.Cancel()` before the first wait refuses with the general text; a
  handler that neither holds nor refuses before it first waits has allowed. It fires again when
  a game whose seat was lost joins anew, not on a seat taken back.
- Holds are per resource; they are let in when no resource holds and none refused. A stopped
  resource lets go. No time limit; every 60 s the debug log names each held arrival and its
  holders. What several holders show is the message of the one that set it last.
- The framework draws the message and bar over the game's loading screen (its own notice panel,
  no page). `set sv_connecting_max` (0 to 2048, default 128): the most held at once; 0 turns
  holding off (`Hold` answers `full`, refusals alone decide).
- `tostring(arrival)` is `Arrival 12 (Ana)`. One object per arrival; across resources it arrives
  as the other's object for the same arrival; it does not cross to an in-game function.

### 3.2 `Entity`

What vehicles, peds, objects and pickups have in common. Each of them is an `Entity`: everything
here works on all four. Players are not entities. Server scripts only.

| Find | Returns | Meaning |
| --- | --- | --- |
| `Entity.Get(id)` | `Vehicle\|Ped\|Object\|Pickup\|nil` | The entity with this id, as an object of its own class. |
| `Entity.All()` | `Entity[]` | Every shared entity. **New.** |

| Property | Type | Meaning |
| --- | --- | --- |
| `entity.Id` | `integer` | Its id, the same in every resource. |
| `entity.Kind` | `string` | `'vehicle'`, `'ped'`, `'object'` or `'pickup'`. |
| `entity.Model` | `integer` | Its 64-bit model key. |

| Method | Returns | Meaning |
| --- | --- | --- |
| `entity:Exists()` | `boolean` | Whether it is still in the world. |
| `entity:Delete()` | `boolean` | Removes it for everyone. |
| `entity:GetPosition()` | `Vector3?` | Where it is. |
| `entity:SetPosition(position)` | `boolean, reason?` | Puts it there in every game. |
| `entity:GetHeading()` | `number?` | Its heading. |
| `entity:SetHeading(heading)` | `boolean, reason?` | Turns it; pitch and roll stay. |
| `entity:GetRotation()` | `Vector3?` | Pitch (`x`), roll (`y`) and heading (`z`), degrees from -180 to 180 (the game's order 2). **New (protocol 31).** |
| `entity:SetRotation(rotation)` | `boolean, reason?` | Turns it whole in every game; each part brought into -180 to 180. A ped shows its heading only. **New (protocol 31).** |
| `entity:GetVelocity()` | `Vector3?` | Its velocity. |
| `entity:SetVelocity(velocity)` | `boolean, reason?` | Sets it. |
| `entity:GetSpeed()` | `number?` | Its speed. |
| `entity:GetBucket()` | `Bucket?` | The routing bucket it is in. |
| `entity:SetBucket(bucket)` | `boolean` | Moves it to another bucket. |
| `entity:GetCreator()` | `Player\|string\|nil` | The player who brought it in, the name of the resource that created it, or nil for one of the streets' own. |
| `entity:GetSimulator()` | `Player?` | The player whose game simulates it now. |
| `entity:IsFromStreets()` | `boolean` | Whether it came from the game's own traffic and pedestrians. |
| `entity:SetLifetime(mode)` | `boolean` | When it leaves by itself. `'resource'` (the default): when abandoned and when its resource stops. `'creator'`: also when the player who brought it in leaves. `'forever'`: only when a resource deletes it. |
| `entity:SetHidden(hidden)`, `entity:IsHidden()` | `boolean, reason?`, `boolean` | Sent to no game, but to who sees all (3.42). **New.** |
| `object:AttachTo(target, options?)`, `vehicle:AttachTo(...)`, `:Detach()`, `:GetAttachedTo()`, `entity:GetAttachedEntities()`, `Entity.OnDetached` | as `player:AttachTo` | Fastens an object or a vehicle to a player or an entity; nobody simulates it meanwhile and views show it exactly with its target. **New.** |
| `object:SetCollision(on)`, `object:HasCollision()` | `boolean, reason?`, `boolean` | Whether anything collides with it. **New.** |
| `vehicle:SetFrozen(on)`, `vehicle:IsFrozen()`, `vehicle:SetInvincible(on)`, `vehicle:IsInvincible()` | `boolean, reason?`, `boolean` | Held in place, or taking no damage, in every game and in what the server takes from them. **New.** |
| `vehicle:SetAlarm(on)` | `boolean, reason?` | Starts or ends the car's alarm in every game; the server ends it at the latest after `ALARM_LONGEST`. `gone`, `destroyed`. **New (protocol 42).** |
| `vehicle:IsAlarmOn()` | `boolean` | Whether its alarm sounds, as the server has it. **New (protocol 42).** |
| `entity:SetShownTo(viewer, true\|false\|nil)`, `entity:GetShownTo(viewer)` | nothing, `boolean?` | As `player:SetShownTo`: always, never or by sight, for one player. **New.** |
| `entity:GetSize()`, `entity:GetBones()`, `entity:GetBonePosition(bone, offset?)` | `Vector3, Vector3`, `string[]`, `Vector3, Vector3`; nil while the model is not known | The model's box and bones (group `Model`), the bone's place turned with the entity. **New.** |
| `entity:AskBone(bone)`, `player:AskBone(bone)` | `Promise` of `{ position, rotation }` | Where a bone is now, from the simulating game. **New.** |
| `vehicle:SetHandling({ power, topSpeed, grip }?)`, `vehicle:GetHandling()` | `boolean, reason?`, the table | How it drives, in percent of its model, in every game; the bounds of its reported movement grow with it. **New.** |
| `entity:SetAlwaysShown(shown)`, `entity:IsAlwaysShown()` | `nil`, `boolean` | Sent to every game in range whatever stands between (3.42). **New.** |

| Hook | Handler | When |
| --- | --- | --- |
| `Entity.OnCreated(fn)` | `fn(entity, creator)` | An entity came into the world. `creator` is a `Player`, a resource's name, or nil. |
| `Entity.OnRemoved(fn)` | `fn(entity, reason)` | It left. `reason`: `'deleted'`, `'abandoned'`, `'owner-left'`, `'resource-stopped'`, `'dead'`, `'collected'`, `'unseen'` or `'bucket-closed'`. The object's properties still read. |
| `Entity.OnSimulatorChanged(fn)` | `fn(entity, simulator, previous)` | Another game simulates it now. Both are a `Player` or nil. |

#### 3.2.1 Data

Named values per entity that every resource shares, on the server only, as the players' (3.1.3)
without saving. **New.**

| Method | Returns | Meaning |
| --- | --- | --- |
| `entity:SetData(key, value)` | `true`, or `false, why` | Sets a key (1 to 64 bytes) to a JSON value (up to 64 KiB); nil removes it. At most 256 keys an entity (`limit`). `gone` when the entity left. |
| `entity:GetData(key)` | `any` | A copy of the value, or nil. |
| `entity:GetAllData()` | `table` | Every key and value; empty once it is gone. |
| `entity:ClearData(key?)` | `true`, or `false, why` | One key, or all. |
| `Entity.OnDataChanged(fn)` | `fn(entity, change)` | After each real change, in every resource. `change = { key, value, old, resource }`. |

No `persist`: an entity does not outlive a restart and has no account to save for (saving
entities is the resources' business, SERVER-AUTHORITY 3.10; a resource saves what it needs with
`Storage`). Data set by a resource stays when that resource stops. The data still reads inside
`Entity.OnRemoved`, like the entity's properties, and is dropped once the removal was handed to
every resource; no `Entity.OnDataChanged` is heard for that.

### 3.3 `Vehicle`

A shared vehicle. An `Entity`. Every game within range shows it; the game of its driver simulates
it.

| Find or make | Returns | Meaning |
| --- | --- | --- |
| `Vehicle.Create(model, position, heading?)` | `Vehicle` | A new vehicle. Raises when the server or the resource is at its entity limit, or the place is off the map. |
| `Vehicle.Get(id)` | `Vehicle?` | The vehicle with this id. |
| `Vehicle.All()` | `Vehicle[]` | Every shared vehicle. |

| Method | Returns | Meaning |
| --- | --- | --- |
| `vehicle:GetEngineHealth()` | `number?` | Its engine's health. |
| `vehicle:SetEngineHealth(health)` | `boolean, reason?` | Sets it. |
| `vehicle:GetBodyHealth()` | `number?` | Its body's health. |
| `vehicle:SetBodyHealth(health)` | `boolean, reason?` | Sets it. |
| `vehicle:IsEngineOn()` | `boolean` | Whether the engine runs. |
| `vehicle:SetEngineOn(on)` | `boolean, reason?` | Starts or stops it. A locked engine is not started (`'engine-locked'`). |
| `vehicle:IsEngineLocked()` | `boolean` | Whether its engine is locked. **New.** |
| `vehicle:SetEngineLocked(locked)` | `boolean, reason?` | Locked, the engine is turned off and stays off for everyone, in every game, until unlocked. |
| `vehicle:GetPlate()` | `string?` | Its number plate: a resource's, or the one the game made, read back from the simulating game; nil until known. **New.** |
| `vehicle:SetPlate(text)` | `boolean, reason?` | The plate every game shows: 1 to 8 printable ASCII characters, letters made upper-case. Raises on a text that is not one. |
| `vehicle:GetDirt()` | `number?` | Its dirt, 0.0 to 1.0 in steps of 0.005: a resource's, or the simulating game's last reading; nil until known. **New.** |
| `vehicle:SetDirt(level)` | `boolean, reason?` | The dirt every game shows; 0 also washes the splatter off. Raises outside 0 to 1. |
| `vehicle:GetFuel()` | `number?` | What is in its tank as the server holds it, 0.0 to 1.0 in steps of 0.005; nil until known. **New (protocol 42).** |
| `vehicle:SetFuel(level)` | `boolean, reason?` | Sets it in every game. Raises outside 0 to 1. **New (protocol 42).** |
| `vehicle:IsLocked()` | `boolean` | Whether it is locked. |
| `vehicle:SetLocked(locked)` | `boolean` | Locks or unlocks it: a locked vehicle's seats are refused to anyone outside. |
| `vehicle:GetRadioStation()` | `integer\|'off'\|'server'\|nil` | The station its radio plays; nil when nothing is known. |
| `vehicle:SetRadioStation(station)` | `boolean, reason?` | Tunes it for every game near: a station's name or hash, `'off'`, `'server'` (the server's own station), or nil. |
| `vehicle:IsEmergency()` | `boolean` | Whether traffic gives way to it. |
| `vehicle:SetEmergency(on)` | `boolean, reason?` | Makes it an emergency vehicle: every game's traffic pulls over for it as for a car with its siren on, kept by the server (in its detail, protocol 27) for late joiners and new copies. **New.** |
| `vehicle:Destroy()` | `boolean` | Wrecks it; it stays in the world as a wreck. |
| `vehicle:IsDestroyed()` | `boolean` | Whether it is a wreck. |
| `vehicle:GetOccupant(seat)` | `Player\|Ped\|nil` | Who sits in a seat. |
| `vehicle:IsDoorOpen(door)` | `boolean` | Whether the server has door `door` (0 to 5) open. **New (protocol 31).** |
| `vehicle:GetOpenDoors()` | `integer[]` | The open doors, rising. **New (protocol 31).** |
| `vehicle:SetDoorOpen(door, open)` | `boolean, reason?` | Opens or shuts one door in every game; `destroyed` for a wreck. The driving game takes up that door alone. **New (protocol 31).** |
| `vehicle:SetParts({ preset, parts })` | `boolean, reason?` | A version of its model and the game's own parts, fitted in every game (paint at once, body parts when it stands, a version when it is empty too); a part a new list leaves out comes off. A name's `vehiclemod_` / `vehiclepreset_` prefix is dropped. **New.** |
| `vehicle:GetParts()` | `{ preset, parts }?` | The parts a resource gave it. |
| `vehicle:ClearParts()` | `boolean` | Forgets the parts; every game takes off the parts resources gave (the version stays). |
| `vehicle:AddParts(parts)`, `vehicle:RemoveParts(parts)` | `boolean, reason?` | Single parts on or off; the rest stays. **New.** |
| `vehicle:GetAllParts()` | `integer[]?` | Everything on it, as its simulating game read it. **New.** |
| `vehicle:SetPaint(paint)`, `vehicle:GetPaint()` | `boolean, reason?`; `VehiclePaint?` | Colours, finishes, tints and lights by the game's own names. **New.** |
| `vehicle:SetLivery(livery, layer?)`, `vehicle:GetLivery(layer?)` | `boolean, reason?`; `integer?` | The game's liveries, two layers. **New.** |
| `Vehicle.GetPaints(field)` | `VehiclePaintName[]` | The names one field of a paint takes, with their colour. **New.** |
| `Vehicle.GetUpgrades(model)` | `VehicleUpgrades` | A model's performance parts by slot (engine, transmission, induction by family, intakes by family, brakes), lowest level first, from the server's own table. **New.** |

| Hook | Handler | When |
| --- | --- | --- |
| `Vehicle.OnProposed(fn)` | `fn(player, proposal)` | **Asks.** A player's game wants to share a car it drove off in from the streets. `proposal = { model, position, heading }`. Return `false` to refuse. |
| `Vehicle.OnEntering(fn)` | `fn(vehicle, player, seat)` | **Asks.** A player is about to take a seat. Return `false` to refuse. |
| `Vehicle.OnEntered(fn)` | `fn(vehicle, player, seat, fromSeat)` | A player sits in a seat. `fromSeat` is the seat they moved from inside the vehicle, or nil. |
| `Vehicle.OnLeft(fn)` | `fn(vehicle, player, seat)` | A player left a seat. |
| `Vehicle.OnPedLeft(fn)` | `fn(vehicle, ped, seat)` | A ped left a seat. |
| `Vehicle.OnDestroyed(fn)` | `fn(vehicle)` | It was wrecked. |
| `Vehicle.OnFilledUp(fn)` | `fn(vehicle, player, fillUp)` | A fill-up at a gas station that was paid (`from`, `to`, `cost`); the payment is asked with `Player.OnMoneyChanging`, cause `'purchase'`. **New (protocol 42).** |
| `Vehicle.OnConditionChanged(fn)` | `fn(vehicle, condition, previous)` | A part broke in the simulating game, or a resource changed them. **New.** |
| `Vehicle.OnAlarmChanged(fn)` | `fn(vehicle, on, reason, player)` | Its alarm started or ended, and why. **New (protocol 42).** |
| `Vehicle.OnPlateChanged(fn)` | `fn(vehicle, plate, previous)` | Its plate became known or changed; `previous` is nil the first time. Not for a car of the streets, which arrives with its plate. **New.** |

### 3.4 `Ped`

A shared ped the server keeps: its health, armour, weapon and task. An `Entity`.

| Find or make | Returns | Meaning |
| --- | --- | --- |
| `Ped.Create(model, position, heading?)` | `Ped` | A new ped with all its health. Raises as `Vehicle.Create` does. |
| `Ped.CreateInVehicle(model, vehicle, seat?)` | `Ped` | A new ped already seated (the driver's seat if left out). Raises when the seat is taken. |
| `Ped.Get(id)` | `Ped?` | The ped with this id. |
| `Ped.All()` | `Ped[]` | Every shared ped. |

| Method | Returns | Meaning |
| --- | --- | --- |
| `ped:GetHealth()` | `number?` | Its health. |
| `ped:SetHealth(health)` | `boolean, reason?` | Sets it; 0 kills it. `dead`. |
| `ped:GetMaxHealth()` | `number?` | Its maximum health. |
| `ped:SetMaxHealth(max)` | `boolean` | Sets it, up to 1000. |
| `ped:GetArmour()` | `number?` | Its armour. |
| `ped:SetArmour(armour)` | `boolean` | Sets it, 0 to 100. |
| `ped:IsDead()` | `boolean` | Whether it is dead or dying. |
| `ped:IsInvincible()` | `boolean` | Whether hits leave its health alone. |
| `ped:SetInvincible(on)` | `boolean` | Makes it so. |
| `ped:IsFrozen()` | `boolean` | Whether it is held in place. |
| `ped:SetFrozen(on)` | `boolean` | Holds it in place, or lets it go. |
| `ped:GiveWeapon(weapon)` | `boolean` | The weapon it holds: one. |
| `ped:RemoveWeapon()` | `boolean` | Takes it. |
| `ped:GetWeapon()` | `integer?` | The hash of the weapon it holds, or nil. |
| `ped:SetSkin(skin)` | `boolean, reason?` | A skin of its own model, worn in every game (kept by the server). **New (protocol 28).** |
| `ped:GetSkin()` | `Skin?` | The skin a resource gave it. **New (protocol 28).** |
| `ped:ClearSkin()` | `boolean, reason?` | Takes the skin away. **New (protocol 28).** |
| `ped:Revive(health?)` | `boolean, reason?` | Brings a dead ped back to life in every game, with `health` or its maximum, standing. `alive` for one that is not dead. |
| `ped:GetGroup()` | `RelationshipGroup?` | Its relationship group. |
| `ped:SetGroup(group)` | `boolean` | Puts it in a group: a `RelationshipGroup`, a group's name or the 32-bit hash of one of the game's own. |
| `ped:SetFightStyle(style?)` | `boolean, reason?` | How it fights hand to hand: a style's name or 32-bit hash, nil its own. Kept by the server and given in every game, again to a re-made copy. `gone`. |
| `ped:GetFightStyle()` | `integer?` | The style's hash a resource gave it, or nil. |
| `ped:KnockDown(duration)` | `boolean, reason?` | It falls for `duration` milliseconds (250 to 10000; out of range raises) and gets up by itself. Not a task: its task goes on once it is up. `gone`, `dead`, `in-vehicle`, `down`, `unsupported` (no game simulates it, or that game is older). |
| `ped:GetVehicle()` | `Vehicle?` | The vehicle it sits in. |
| `ped:GetSeat()` | `integer?` | The seat it sits in. |
| `ped:PutInVehicle(vehicle, seat?)` | `boolean, reason?` | Seats it at once. `taken`, `bucket`. |

Orders. A ped has one task at a time: a new order replaces the one before. The game of the player
who simulates the ped carries it out. Each returns `true`, or `false, reason` (`dead`, `taken`).

| Order | Meaning |
| --- | --- |
| `ped:StandStill()` | Stands where it is. |
| `ped:Wander()` | Walks around as the streets' people do. |
| `ped:GoTo(position, speed?)` | Goes there by whatever way it finds. `speed` 1 walks (the default), 2 runs. |
| `ped:Follow(target, distance?, speed?)` | Follows a player, a ped or a vehicle, `distance` metres behind (1 if left out), until another order. |
| `ped:FollowAtOffset(target, offset, speed?)` | Follows keeping to an offset from it: a `Vector3` of metres to the right, ahead and up. |
| `ped:EnterVehicle(vehicle, seat?)` | The seat is the ped's at once (refused when taken), and it gets in. |
| `ped:LeaveVehicle()` | Gets out. |
| `ped:PlayAnimation(dictionary, name, options?)` | Plays a clip, by the game's dictionary and clip names. `options = { duration, flags, aiFlags }`: milliseconds, and the game's two flag sets, each passed as it is. |
| `ped:Attack(target)` | Fights a player or another ped. Its game decides how; the server decides what its hits do. |
| `ped:ClearTask()` | Stops what it does. |
| `ped:GetTask()` | Returns `name, number, ended`: `'stand'`, `'wander'`, `'goTo'`, `'follow'`, `'enterVehicle'`, `'leaveVehicle'`, `'animation'` or `'combat'`; a count of the orders it was given; and whether this one ended. Nil when it has none. |

| Hook | Handler | When |
| --- | --- | --- |
| `Ped.OnDamaged(fn)` | `fn(ped, hit)` | The server lowered its health. `hit = { attacker, weapon, damage, health, bone, part }`. |
| `Ped.OnDied(fn)` | `fn(ped, death)` | It died. `death = { killer, weapon, bone, part }`. |
| `Ped.OnTaskEnded(fn)` | `fn(ped, task, number)` | Its task ended: the task's name and its number, as `ped:GetTask()` gives them. |
| `Ped.OnRevived(fn)` | `fn(ped)` | A resource brought it back to life (`ped:Revive`). |

### 3.5 `Object`

A shared object: a prop every game shows in the same place. An `Entity`.

| Find or make | Returns | Meaning |
| --- | --- | --- |
| `Object.Create(model, position)` | `Object` | A new object, exactly there. Raises as `Vehicle.Create` does. |
| `Object.Get(id)` | `Object?` | The object with this id (a `Pickup` for a pickup). |
| `Object.All()` | `Object[]` | Every shared object, pickups among them. |

| Method | Returns | Meaning |
| --- | --- | --- |
| `object:IsFrozen()` | `boolean` | Whether it is held in place. |
| `object:SetFrozen(on)` | `boolean` | Holds it in place, or lets physics have it. |

### 3.6 `Pickup`

An object a player takes by walking into it. An `Object`. What it gives is the resource's to
decide, in `Pickup.OnCollected`.

| Find or make | Returns | Meaning |
| --- | --- | --- |
| `Pickup.Create(model, position, respawnMs?)` | `Pickup` | A new pickup. After it is taken it is hidden and comes back after `respawnMs`; without one it leaves the world. |
| `Pickup.Get(id)` | `Pickup?` | The pickup with this id. |
| `Pickup.All()` | `Pickup[]` | Every pickup. **New.** |

| Method | Returns | Meaning |
| --- | --- | --- |
| `pickup:IsAvailable()` | `boolean` | Whether it is there to take now. |

| Hook | Handler | When |
| --- | --- | --- |
| `Pickup.OnPickingUp(fn)` | `fn(pickup, player)` | **Asks.** A player in the world, alive and within 3 m, claims it. Return `false` to refuse. |
| `Pickup.OnCollected(fn)` | `fn(pickup, player)` | The player has it: give them what it is for. |
| `Pickup.OnRespawned(fn)` | `fn(pickup)` | It is back. |

### 3.7 `Bucket`

A routing bucket: a separate copy of the world. Players and entities in different buckets do not
see or touch each other. Bucket 0 is where everyone starts; it cannot be closed, and it follows the
server's clock and weather unless the owner lets resources set them
(`set resources_set_weather_time on`, protocol 26).

| Find | Returns | Meaning |
| --- | --- | --- |
| `Bucket.Get(number)` | `Bucket` | The bucket with this number. Always an object: a bucket needs no creating, it opens when something is put in it or set on it. |
| `Bucket.All()` | `Bucket[]` | The open buckets. |

| Property | Type | Meaning |
| --- | --- | --- |
| `bucket.Id` | `integer` | Its number. |

| Method | Returns | Meaning |
| --- | --- | --- |
| `bucket:IsOpen()` | `boolean` | Whether it holds anything or has settings. **New.** |
| `bucket:GetPlayers()` | `Player[]` | The players in it. |
| `bucket:SetPopulationEnabled(enabled)` | `boolean` | Whether its players' streets have the game's own traffic and pedestrians. |
| `bucket:SetEntityLockdown(mode)` | `boolean` | What players may bring in. `'inactive'` (the default): cars they drive off in and their streets' population. `'relaxed'`: the population, no cars of their own. `'strict'`: only what resources make. |
| `bucket:GetWeather()` | `integer?` | Its weather's hash. |
| `bucket:SetWeather(weather, seconds)` | `boolean` | Sets its weather, by name (`'CLEAR'`) or hash, at once or over `seconds` (0 to 600; `weather_change_seconds` when left out). On bucket 0 only with `resources_set_weather_time`. |
| `bucket:GetTime()` | `integer, integer` | Its time of day: the hour and the minute. |
| `bucket:SetTime(hour, minute)` | `boolean` | Sets it. On bucket 0 only with `resources_set_weather_time`. |
| `bucket:IsTimeFrozen()` | `boolean` | Whether its clock stands still. **New (protocol 26).** |
| `bucket:SetTimeFrozen(frozen)` | `boolean` | Stops or starts its clock. On bucket 0 only with `resources_set_weather_time`. |
| `bucket:GetTimeSpeed()` | `number` | How many times faster than real time its clock runs; 30 until set. **New (protocol 26).** |
| `bucket:SetTimeSpeed(speed)` | `boolean` | Sets it: above 0, at most 1440; the time goes on from where it is. Speed 0 raises (`SetTimeFrozen` stops a clock). On bucket 0 only with `resources_set_weather_time`. **New (protocol 26).** |
| `bucket:SetGameSystem(name, enabled?)` | `boolean` | This resource's rule for a game system or place type in every game of the bucket; a player's own rule beats it; nil takes it back. Gone when the bucket closes or the resource stops. An unknown name is a Lua error naming the closest one. **New.** |
| `bucket:IsGameSystemEnabled(name)` | `boolean` | What a game in it is told when its player has no rule of their own. **New.** |
| `bucket:GetGameSystems()` | `table` | Every game system and place type with that value. **New.** |
| `bucket:Close()` | `boolean` | Moves its players to bucket 0, removes its entities and forgets its settings. Not bucket 0. |

| Hook | Handler | When |
| --- | --- | --- |
| `Bucket.OnClosed(fn)` | `fn(bucket)` | A bucket was closed. |

Closing bucket 0 is a mistake, and raises. So is setting its weather or time (`SetWeather`,
`SetTime`, `SetTimeFrozen`, `SetTimeSpeed`) while the owner's `resources_set_weather_time` is off:
the server refuses, and the message names the setting. On, the first change starts bucket 0's own
sky from the server's; turning it off gives bucket 0 back to the server at once. Nothing a
resource set is saved. A bucket that opens copies bucket 0's time, weather, speed and stopped or
running clock.

### 3.8 `Door`

A door of the map that the server keeps locked or holds open for everyone. A resource names its
doors; the names are its own.

| Find or make | Returns | Meaning |
| --- | --- | --- |
| `Door.Add(name, model, position)` | `Door` | Puts the map's door of this model at this place under the server's lock. Adding a name again moves that door. |
| `Door.Get(name)` | `Door?` | This resource's door of that name. |
| `Door.All()` | `Door[]` | This resource's doors. **New.** |

| Property | Type | Meaning |
| --- | --- | --- |
| `door.Name` | `string` | Its name. |

| Method | Returns | Meaning |
| --- | --- | --- |
| `door:IsLocked()` | `boolean` | Whether it is locked. |
| `door:SetLocked(locked)` | `boolean` | Locks or unlocks it; every game near it applies that. |
| `door:SetOpen(open?, { seconds }?)` | `boolean, reason?` | Holds it open so far (`true`, `false`, -1 to 1) in every game, evenly over `seconds` or as the game moves it; without `open`, not any more. Opens a locked door; the lock counts again once it is shut. **New.** |
| `door:GetOpen()` | `number?` | How far open it is held; nil when it is not. **New.** |
| `door:Remove()` | `boolean` | Gives the door back to the game. |

### 3.9 `RelationshipGroup`

How groups of peds feel about each other. Players are in the group `PLAYER`.

A feeling is the resource's that set it: another resource's `SetFeeling` or `ClearFeeling` of it
is `false, 'held', holder`. When the resource stops, its feelings go, and so do the groups no
other resource added or named and no feeling names; every game puts back what it had before
(also when the table becomes empty, and when the player leaves the server). A group of the
game's own is named by its 32-bit hash (`Name` is `''`). The group of other players' stand-ins,
`romevi_other_players`, is the games' own: every call refuses it.

| Find or make | Returns | Meaning |
| --- | --- | --- |
| `RelationshipGroup.Create(name)` | `RelationshipGroup` | A new group, or the one of that name. |
| `RelationshipGroup.Get(name)` | `RelationshipGroup?` | The group of that name (once a resource made it), or of that hash (one no resource made is one of the game's own). |

| Property | Type | Meaning |
| --- | --- | --- |
| `group.Name` | `string` | Its name; `''` for one of the game's own named by its hash. |
| `group.Hash` | `integer` | Its 32-bit hash, as natives want it. |

| Method | Returns | Meaning |
| --- | --- | --- |
| `group:SetFeeling(other, feeling)` | `boolean, reason?, holder?` | How this group feels about another (one way): `'companion'`, `'respect'`, `'like'`, `'neutral'`, `'dislike'` or `'hate'`. `other` is a group, a name or a hash. |
| `group:GetFeeling(other)` | `string?` | That feeling, or nil when none was set. |
| `group:ClearFeeling(other)` | `boolean, reason?, holder?` | Forgets it; every game puts back what it had. |

### 3.10 `Fight`

The rules of fights: the server decides what every hit does. Where occluder boxes stand (3.42)
a hit is also checked for cover (`hit_cover`), and an explosion does not hurt a player a box
shields.

| Function | Returns | Meaning |
| --- | --- | --- |
| `Fight.SetWeaponDamage(weapon, damage?)` | `boolean` | A weapon's damage per hit, 0 to 1000 points of a 100-point bar; nil goes back to the server's table. |
| `Fight.SetWeaponAllowed(weapon, allowed)` | `boolean` | Whether hits with a weapon count; `'all'` for every weapon. **New.** |
| `Fight.SetWeaponFireRate(weapon, perSecond?)` | `boolean` | The most shots a second that count, up to 30; nil takes the limit away. **New.** |
| `Fight.SetWeaponRange(weapon, metres?)` | `boolean` | How far hits count, up to 1500 m; nil takes the limit away. **New.** |
| `Fight.SetFriendlyFire(enabled)` | `boolean` | Whether players of the same team (`player:SetTeam`) can hurt each other. |
| `Fight.SetWeaponLoudness(weapon, metres?)` | `boolean` | How far a weapon's shots are heard, 0 to 1000 m; nil goes back to 250 m. A shooter is shown through cover within it (3.40). |
| `Fight.GetWeaponLoudness(weapon)` | `number` | How far a weapon's shots are heard, in metres. |

### 3.11 `World`

Explosions, projectiles and fire; the map's broken and looted objects.

| Function | Returns | Meaning |
| --- | --- | --- |
| `World.CreateExplosion(position, type, options?)` | `boolean` | An explosion of one of the game's types. `options = { scale, owner }`: scale 0 to 4 (1 if left out), and the player blamed. |
| `World.StartFire(position, owner?)` | `boolean` | A fire on the ground. |
| `World.SetExplosionAllowed(type, allowed)` | `boolean` | Whether players' games may cause an explosion type; `'all'` for every type. |
| `World.SetExplosionDamage(type, damage?, radius?)` | `boolean` | A type's damage at its centre (0 to 1000 points) and reach (0.5 to 100 m); nil goes back to the server's table. |
| `World.SetProjectileAllowed(weapon, allowed)` | `boolean` | Whether a weapon's rockets or grenades may be launched; `'all'` for every weapon. |
| `World.SetFireAllowed(allowed)` | `boolean` | Whether players' games may start fires. |
| `World.AddNoBlastZone(name, position, radius)` | `boolean` | A sphere where no explosion or fire is taken. |
| `World.RemoveNoBlastZone(name)` | `boolean` | Removes it. |
| `World.GetMapObjects(position, radius, options?)` | `MapObject[]` | The map's objects the server holds as broken or looted within `radius` (up to 500 m), nearest first. `MapObject = { model, position, broken, looted }`; `options = { bucket }`. |
| `World.SetMapObject(model, position, state, options?)` | `boolean` | Gives one object of the map `state = { broken, looted }` in every game near it; both false puts it back. |
| `World.ResetMapObjects(position?, radius?, options?)` | `integer` | Puts back the held objects within a radius, or all of the bucket; how many. |

| Hook | Handler | When |
| --- | --- | --- |
| `World.OnExplosion(fn)` | `fn(explosion)` | The server took an explosion. `explosion = { type, position, scale, owner, weapon, projectile, vehicle, reporter }`: `owner` the player blamed, `reporter` the player whose game reported it (nil when a resource made it), `projectile` true for a launch's detonation. |
| `World.OnProjectile(fn)` | `fn(player, projectile)` | A player launched a rocket or threw a grenade. `projectile = { id, weapon, position, velocity }`. |
| `World.OnFire(fn)` | `fn(fire)` | The server took a fire. `fire = { position, owner, player, vehicle, weapon, reporter }`: `player` the player set alight, nil for a fire on the ground. |
| `World.OnMapObjectChanged(fn)` | `fn(object, player)` | An object of the map turned broken or looted, or was put back (both false). `object = { model, position, broken, looted, bucket }`; `player` the one whose game reported it, nil for a resource's call, a reset or the timer. |

### 3.12 `Streets`

The game's own traffic and pedestrians, which each player's game proposes to share.

| Function | Returns | Meaning |
| --- | --- | --- |
| `Streets.SetModelAllowed(model, allowed)` | `boolean` | Keeps a model out of the shared streets, or lets it back in. |

| Hook | Handler | When |
| --- | --- | --- |
| `Streets.OnProposed(fn)` | `fn(player, proposal)` | **Asks.** A player's game proposes a pedestrian or a car of the streets. `proposal = { model, kind, position }`, `kind` `'vehicle'` or `'ped'`. Return `false` to keep it out. Raised only while a resource has a handler. |

### 3.12.1 `WorldEvent`

One of the game's own street events. One player's game runs its script; the server keeps the event,
its host, what it made and who takes part, so every method here stores, decides or reads on the
server. No event is on yet.

| Function | Returns | Meaning |
| --- | --- | --- |
| `WorldEvent.All()` | `WorldEvent[]` | Every running event. |
| `WorldEvent.Get(id)` | `WorldEvent?` | The running event with this id. |
| `WorldEvent.GetNames()` | `table[]` | Every event the server knows: `{ name, kind, available }`. |
| `WorldEvent.SetAllowed(name, allowed?)` | `boolean` | The resource's rule for one event by the game's own name; gone when it stops. |
| `WorldEvent.AddFreeZone(name, position, radius)` | `boolean` | A sphere where none starts and none may enter; the resource's own. |
| `WorldEvent.RemoveFreeZone(name)` | `boolean` | Takes it back. |

| Property or method | Returns | Meaning |
| --- | --- | --- |
| `event.Id`, `event.Name`, `event.Kind` | | Its id, the game's own name, what it is about. |
| `event:GetHost()` | `Player?` | Whose game runs it. |
| `event:GetBucket()`, `event:GetPosition()` | `Bucket?`, `Vector3?` | Where it runs. |
| `event:GetEntities()`, `event:GetPlayers()` | `Entity[]`, `Player[]` | What it made, and who has taken part. |
| `event:IsRunning()` | `boolean` | False once it is over. |
| `event:Cancel()` | `boolean, reason?` | Ends it. `gone`. |

| Hook | Handler | When |
| --- | --- | --- |
| `WorldEvent.OnStarting(fn)` | `fn(event, player)` | **Asks.** A player's game began it. |
| `WorldEvent.OnStarted(fn)` | `fn(event)` | It runs. |
| `WorldEvent.OnPlayerTookPart(fn)` | `fn(event, player, how)` | Once a player: `'near'`, `'hit'` or `'vehicle'`. |
| `WorldEvent.OnRewarding(fn)` | `fn(event, player, reward)` | **Asks.** Cash from it, `{ amount, total }`, before `Player.OnMoneyChanging` (whose `change.event` names it). To pay another amount a handler refuses and pays itself: a hook that asks answers yes or no. |
| `WorldEvent.OnEnded(fn)` | `fn(event, reason)` | `'finished'`, `'cancelled'`, `'host-left'`, `'refused'`, `'zone'`. |

### 3.13 `Server`

| Function | Returns | Meaning |
| --- | --- | --- |
| `Server.GetSetting(name, default?)` | `string\|number\|boolean\|nil` | A `set` variable of `server.toml`, or one of the shared world's settings. The result has the default's type: a number default gives a number, a boolean a boolean, a string or none a string. The default when it is not set or does not read as that type. |
| `Server.RandomToken(bytes?)` | `string` | **New.** `bytes` (1 to 64, 16 by default) from the operating system's secure random source, as lower-case hex. For codes nobody may guess; `math.random` can be worked out. Server only. |

| Hook | Handler | When |
| --- | --- | --- |
| `Server.OnTick(fn)` | `fn(elapsedMs)` | Every server tick, with the milliseconds since the one before. **New.** The server's own pace, at most 100 a second; not a clock. A handler that is still waiting when the next tick comes is not started again until it ends. |

In an in-game function, `Server` is the way back to the server: `Server.Report(data)` and
`Server.OnMessage(fn)` (section 5.3).

### 3.14 `Resource`

This resource, and its dealings with the others.

| Property | Type | Meaning |
| --- | --- | --- |
| `Resource.Name` | `string` | This resource's name. Also in an in-game function. |

| Function | Returns | Meaning |
| --- | --- | --- |
| `Resource.LoadFile(path)` | `string?` | The text of one of this resource's own files, as its manifest lists them; nil when there is none. |
| `Resource.Export(name, fn)` | | Offers a function to other resources. At most 128. |
| `Resource.Import(resource)` | `table` | Another resource's exports, as a table of functions: `Resource.Import('bank').GetBalance(player)`. |
| `Resource.IsAllowed(object)` | `boolean` | Whether this resource (`resource.<name>`) is allowed an ACE object. |
| `Resource.GetCaller()` | `string?` | The resource whose call or event the running thread runs for: an export's caller (its own name through its own `Import`), a resource's own event's emitter, the resource calling back a function it was passed; nil in a server hook, a command, a timer, the top level. Per thread, after waits too; a thread made from there has none. **New.** |

| Hook | Handler | When |
| --- | --- | --- |
| `Resource.OnStarted(fn)` | `fn(name)` | A resource started, this one included. |
| `Resource.OnStopping(fn)` | `fn(name)` | A resource is stopping, this one included. The handler cannot wait. |

Calls between resources:

- Exports are called with a dot. There is no `self` and no resource-name argument.
- Arguments and results cross between the two resources' Lua states: numbers, strings, booleans,
  vectors and tables are copied; functions can be called back; API objects arrive as the other
  resource's object for the same thing.
- An export runs in the caller's thread, so it may wait, and the caller waits with it.
- `Resource.Import` of a resource that is not running raises; so does calling an export of a
  resource that has stopped since. Name the resource under `dependencies` in the manifest so it
  starts first.
- The table is live: an export added later is there.
- `Resource.GetCaller()` is kept per thread: the export's thread, a resource's own event's handler
  thread and the thread a called-back function runs on are marked when they are made; the mark is
  not inherited by threads they create (`Thread.Create`, timers), because the callee started
  that work on its own.

### 3.15 `Event`

A resource's own events, between resources on the server. The server's own happenings are hooks,
not events: no event name belongs to the server.

| Function | Returns | Meaning |
| --- | --- | --- |
| `Event.On(name, fn)` | `Handler` | Hears an event: `fn(...)` gets what was emitted. Runs as a thread, for the emitting resource (`Resource.GetCaller()`). |
| `Event.Emit(name, ...)` | | Raises an event for every resource that hears it, this one included. Values cross as for exports. |
| `Event.Cancel()` | | In a handler, before it first waits: refuses a hook that asks, or stops an event from reaching the handlers after it. |

Names are 1 to 64 characters; by convention `resource:what` (`bank:paid`). Nothing reaches a
player's game or a page through events:

| From | To | With |
| --- | --- | --- |
| Server script | Another resource | `Event.Emit`, or an export |
| Server script | A page | `Nui.Send(player, data)` |
| A page | Server script | `Nui.call(name, data)` in the page, heard by `Nui.OnCallback(name, fn)` |
| Server script | A running in-game function | `task:Send(data)`, heard by `Server.OnMessage(fn)` |
| An in-game function | Server script | `Server.Report(data)`, heard by `task:OnReport(fn)` |
| An in-game function | Its page | `Nui.Send(data)`; the page's `Nui.call` is heard by `Nui.OnCallback` in the game |

### 3.16 `Command`

| Function | Returns | Meaning |
| --- | --- | --- |
| `Command.Register(name, handler, options?)` | | Adds a command the console and players can run. One word, up to 64 bytes. At most 64 per resource. What the handler returns answers whoever ran it. |
| `Command.Run(line)` | `boolean` | Runs a command line as this resource (`resource.<name>`). |

`handler(player, args, raw, options)`: `player` is the `Player` who ran it, or nil for the console
and for resources; `args` the words after the name; `raw` the whole line; `options` the
`--options` given. It runs as a thread.

What the handler returns, when it ends (also after waiting), is its answer to whoever ran the
command: a string, a number or a value with `__tostring`, up to 2048 bytes. A player's goes to
`Command.OnReply`; the console's and a resource's are printed on the server console. Nil or `''`
answers nothing; any other value is an error.

`options` of `Command.Register`:

| Field | Meaning |
| --- | --- |
| `restricted` | `true`: only for those allowed `command.<name>` (admins are). False if left out. |
| `help` | What it does, for `help` and the console. |
| `params` | A list of `{ name, type, optional, choices, help }`. `type` is `'string'` (the default), `'number'`, `'integer'`, `'player'`, `'resource'`, `'boolean'` or `'text'` (the rest of the line from its first word, as typed, last only; the options go before it). A `'number'` or `'integer'` param arrives as a number, a `'boolean'` as a boolean and a `'player'` as a `Player`. Wrong input is refused with the usage before the handler runs. |
| `options` | A list of `{ name, value, help }`: `--name` flags, or `--name value` when `value` is set. |

Limits: at most 16 params and 16 options; names, choices and an option's `value` are 1 to 32
letters, digits, `_` or `-`; a param has at most 32 choices; each `help` is one line of at most
200 characters; required params come first.

| Hook | Handler | When |
| --- | --- | --- |
| `Command.OnReply(fn)` | `fn(player, text)` | A command a player ran has something to tell them: a chat resource shows it. |

### 3.17 `Permission`

The server's ACE lists, which the owner writes in `server.toml` and `permissions.toml`. Scripts ask;
they do not change them.

| Function | Returns | Meaning |
| --- | --- | --- |
| `Permission.IsAllowed(principal, object)` | `boolean` | Whether a principal (`'group.mod'`, `'identifier.account:3f2a-77'`, `'resource.bank'`) is allowed an object. |

For a player, `player:IsAllowed(object)` and `player:IsAdmin()`; for this resource,
`Resource.IsAllowed(object)`.

### 3.18 `Storage`

A resource's own small values, kept across restarts in `db/framework.sqlite`. Each resource has
its own keys.

| Function | Returns | Meaning |
| --- | --- | --- |
| `Storage.Set(key, value)` | | Saves a value under a key: a string, a number, a boolean or a table, stored as JSON. Key up to 128 bytes, value up to 64 KiB encoded. `nil` removes the key. |
| `Storage.Get(key)` | `any` | What was saved; nil when nothing is. |

### 3.19 `Database`

SQL, on the resources' database: SQLite, or the MySQL, MariaDB or PostgreSQL database the owner
chose. There is no callback and no awaiting form: the calling thread waits for the answer and the
others run. A call is answered in place while the scripts load, in a handler that must still answer,
where nothing may wait, and when 64 threads of the resource wait already. SQL up to 64 KiB with `?`
placeholders; a statement has `database.timeout_ms` (2 seconds) and gives at most 4096 rows. An SQL
error raises.

| Function | Returns | Meaning |
| --- | --- | --- |
| `Database.Query(sql, params?)` | `table[]` | The rows, each a table by column name. |
| `Database.Scalar(sql, params?)` | `any` | The first column of the first row, or nil. |
| `Database.Insert(sql, params?)` | `integer` | Runs an insert; the new row's id. |
| `Database.Execute(sql, params?)` | `integer` | Runs any other statement; how many rows it changed. |
| `Database.Transaction(statements)` | `boolean` | Runs up to 64 statements together, all or none. Each is `{ sql = '...', params = { ... } }`. |
| `Database.CreateTable(name, columns)` | `boolean` | Makes a table in whichever database it is; false when there is one. |
| `Database.Save(table, row, keys)` |  | Inserts a row, or changes the one with the same keys. |
| `Database.GetType()` | `string` | `sqlite`, `mysql` (MariaDB too) or `postgres`. |
| `Database.HasTable(name)` | `boolean` | Whether the database has that table (a view is not one). |
| `Database.Columns(table)` | `DatabaseColumn[]?` | The table's columns in order (`name`, `type`, `notNull`, `primaryKey`), or nil when there is none. |

A resource reads its schema through `HasTable` and `Columns`, not through SQL: pragmas stay
refused as a whole, so there is no list of "harmless" pragmas to keep, and the answer is in the
API's own shape. A `?` past the last value of `params` is `NULL`: Lua keeps no nil at the end of a
list. A statement with `?`s and no `params`, or with a stated count (`n`) that differs, raises.

### 3.20 `Json`

Also in an in-game function.

| Function | Returns | Meaning |
| --- | --- | --- |
| `Json.Encode(value)` | `string` | The value as JSON. A vector becomes `{ "x": ..., "y": ..., "z": ... }`. An API object, a function or a cycle raises. |
| `Json.Decode(text)` | `any` | The value of JSON text; raises when it is not JSON. |

### 3.21 `Hash`

Also in an in-game function.

| Function | Returns | Meaning |
| --- | --- | --- |
| `Hash.Of(name)` | `integer` | The game's 32-bit hash of a name: weapons, relationship groups, controls, weather. |
| `Hash.Model(name)` | `integer` | A model's 64-bit key: vehicles, peds, objects. Not the same number as `Hash.Of`. |
| `Hash.Texture(name)` | `integer` | A texture's 64-bit key (the model key of the name with `\` read as `/`): what a material names a texture by, and what `Textures.Replace` takes. |

### 3.22 `Thread`

| Function | Returns | Meaning |
| --- | --- | --- |
| `Thread.Create(fn, ...)` | | Runs `fn(...)` as a new thread, from the next server tick. A resource has at most 128 threads; handlers that are waiting count. |
| `Thread.Wait(ms?)` | | Pauses this thread; 0 or nothing waits for the next tick. Also in an in-game function, where the next tick is the next frame. |

A thread may run 100,000 instructions between two waits; a loop that never waits is stopped with
an error that says so.

### 3.23 `Timer`

| Function | Returns | Meaning |
| --- | --- | --- |
| `Timer.After(ms, fn)` | `Timer` | Calls `fn()` once, after `ms`. |
| `Timer.Every(ms, fn)` | `Timer` | Calls `fn()` every `ms` until cancelled. **New.** A call that is still waiting when the next is due is not started again until it ends. |
| `Timer.Now()` | `integer` | Milliseconds since the server started. In an in-game function, the game's timer. |
| `Timer.ServerNow()` | `integer?` | **New.** The server's clock in milliseconds (wrapping at 2^32, as its views carry it), the same on the server and in every player's game. In an in-game function: the views' clock later by half the shortest of the connection's last round trips, never running backwards; nil before the game's first view. |

| Method | Returns | Meaning |
| --- | --- | --- |
| `timer:Cancel()` | `boolean` | Stops it; false when it had already ended. |
| `timer:IsActive()` | `boolean` | Whether it will still call. |

The function runs as a thread. A timer counts as one of the resource's threads.

### 3.24 `Promise`

A value that arrives later.

| Function | Returns | Meaning |
| --- | --- | --- |
| `Promise.New(executor?)` | `Promise` | A new pending promise. `executor(resolve, reject)` is called at once, if given. |
| `Promise.All(promises)` | `Promise` | Resolves with the list of every result, in order; rejects with the first failure. |
| `Promise.First(promises)` | `Promise` | Settles as the first of them to settle does. |
| `Promise.Map(items, fn)` | `Promise` | `Promise.All` of `fn(item)` for each item. |

| Method | Returns | Meaning |
| --- | --- | --- |
| `promise:Resolve(...)` | | Settles it with values. Only the first `Resolve` or `Reject` counts. |
| `promise:Reject(reason)` | | Settles it as failed. |
| `promise:Then(onResolved?, onRejected?)` | `Promise` | Calls one of the two when it settles; returns a promise of what that returns. |
| `promise:Await()` | the values | Waits in this thread until it settles; returns its values, or raises its reason. |
| `promise:GetState()` | `string` | `'pending'`, `'resolved'` or `'rejected'`. |

A rejection that nothing handles by the end of the tick (no `Then`, no `Await`, no promise built on
it) is logged as the resource's error, with the traceback of where it was rejected. A `Task`'s
failures are not: a failure in the game is on the console already, and the others were asked for
or are quiet.

### 3.25 `Http`

Requests from the server to the web. Each returns a promise of a **response**, and never rejects:
no answer is a response too.

| Function | Returns | Meaning |
| --- | --- | --- |
| `Http.Get(url, headers?)` | `Promise` | A `GET`. |
| `Http.Post(url, body, headers?)` | `Promise` | A `POST`. A table body is sent as JSON, with `Content-Type: application/json`. |
| `Http.Request(options)` | `Promise` | Any request. `options = { url, method, body, headers, followRedirects }`: `method` is `'GET'` if left out; `followRedirects = false` answers a redirect instead of following it. |

The response:

| Field | Type | Meaning |
| --- | --- | --- |
| `status` | `integer` | The HTTP status; 0 when there was no answer. |
| `ok` | `boolean` | True for 200 to 299. |
| `body` | `string?` | The body, whatever the status. Nil only when there was no answer. |
| `headers` | `table` | Lower-case names; reading them in any case works. A header sent more than once is a list. |
| `error` | `string?` | Why there was no answer: no such host, refused, timed out, too large, too many redirects. |

Only `http://` and `https://`. A request has 30 seconds, a body up to 16 MiB and 5 redirects; a
resource has 32 going at once and 256 waiting, and one more raises.

Changed from today: the body is there for a status of 400 and more (today it is nil and the text
comes as an error string).

### 3.26 `Nui`

A resource's page in a player's game (`ui_page` in the manifest).

| Function | Returns | Meaning |
| --- | --- | --- |
| `Nui.Send(player, data)` | `boolean` | Sends the player's page a message: its `Nui.onMessage` handler gets `data`. Sent as JSON, up to 256 KiB. |
| `Nui.SendAll(data)` | | Sends it to the page of every player here now. |
| `Nui.SetFocus(player, focus, cursor?)` | `boolean` | Gives the player's page the keyboard, and the mouse too with `cursor`; `false` gives them back to the game. |
| `Nui.OnCallback(name, fn)` | `Handler` | Answers the page's `Nui.call(name, data)`. `fn(player, data)` gets the page's data; what it returns is the answer, as JSON. It runs as a thread, so it may wait before answering. Names of 1 to 64 characters; at most 256. |

`Nui.SetCallbackLimit(name, count?, milliseconds?)` limits each player's page to `count` calls of
`name` in any `milliseconds` (1 to 10,000 in 1 to 3,600,000); a call past it gets status 429 before
any handler hears it. No `count` lifts the limit. **New.** `Nui.SetCallbackSize(name, bytes?)` limits
the data one call carries, as JSON; more gets status 413. **New.**

In an in-game function the same group has no player argument: `Nui.Send(data)`,
`Nui.SetFocus(focus, cursor?)`, and `Nui.OnCallback(name, fn)` with `fn(data)`, which takes the
page's calls of that name in that game while the function runs (at most 64).

#### 3.26.1 In the page

A page is ordinary HTML and JavaScript. ROME VI gives it one object, `Nui`. It is JavaScript, so
its members are in JavaScript's casing:

| Member | Meaning |
| --- | --- |
| `Nui.resource` | The resource's name. |
| `Nui.call(name, data?)` | Calls the resource's callback `name` (`Nui.OnCallback` in Lua) with `data`; returns a promise of the answer, already parsed. Rejects when there is no such callback or its handler failed. |
| `Nui.onMessage(fn)` | `fn(data)` gets each message the resource sends (`Nui.Send` in Lua). |

```js
Nui.onMessage((data) => { document.body.textContent = data.text })
document.onclick = async () => { console.log(await Nui.call('clicked', { at: Date.now() })) }
```

A page's own files are relative paths. A page that wants a library ships it in `files`. The
functions and addresses that pages had for compatibility are removed (7.1).

### 3.27 `Discord`

What a player's Discord profile shows while they play here. A presence is one table:

| Field | Meaning |
| --- | --- |
| `appId` | Your own Discord application's id, 17 to 20 digits: its name shows as "Playing ...", and the images name its assets. |
| `details` | The first line, 2 to 128 characters. |
| `state` | The second line. |
| `largeImage`, `largeText` | The large image's asset name, and its hover text. |
| `smallImage`, `smallText` | The small image's. |
| `buttons` | Up to two `{ label, url }`: label up to 32 characters, an `https://` URL up to 512. |

| Function | Returns | Meaning |
| --- | --- | --- |
| `Discord.SetPresence(player, presence)` | `boolean` | This resource's presence for one player. The table replaces what the resource set for them before. |
| `Discord.SetDefaultPresence(presence)` | | This resource's presence for everyone, now and later. A player's own fields win over it. |
| `Discord.ClearPresence(player)` | `boolean` | Removes what this resource set for a player. |
| `Discord.ClearDefaultPresence()` | | Removes what it set for everyone. |

Between resources, the later name in alphabetical order wins a field both set.

### 3.28 `Key`

Keys of the player's keyboard and mouse: `'E'`, `'F5'`, `'LSHIFT'`, `'RETURN'`, `'MOUSE_LEFT'`, or
a Windows virtual key number. Nothing is pressed while a page has the keyboard or the game is not
in front.

On the server:

| Hook | Handler | When |
| --- | --- | --- |
| `Key.OnPressed(key, fn)` | `fn(player)` | A player pressed the key. For every player, now and later. **New** in this form. |
| `Key.OnReleased(key, fn)` | `fn(player)` | A player let it go. |

In an in-game function, every frame:

| Function | Returns | Meaning |
| --- | --- | --- |
| `Key.IsDown(key)` | `boolean` | Whether it is held now. |
| `Key.WasPressed(key)` | `boolean` | Whether it went down since the frame before. |
| `Key.WasReleased(key)` | `boolean` | Whether it went up since the frame before. |

### 3.29 `InGameFunction`, `Task`, `TaskGroup`

Code of the resource that runs in a player's game. Section 5 has the rules; these are the classes.

| Make | Returns | Meaning |
| --- | --- | --- |
| `InGameFunction(fn)` | `InGameFunction` | Marks a function of the resource's script as one that runs in players' games. Only while the resource loads. |

| Method | Returns | Meaning |
| --- | --- | --- |
| `fn:Run(player, ...)` | `Task` | Runs it in one player's game, as a thread there, with these arguments. |
| `fn:RunForAll(...)` | `TaskGroup` | Runs it in every player's game, and in the game of each player who joins later. |

A `Task` is a `Promise`: everything in 3.24 works on it. It resolves with what the function
returned and rejects with its error.

| Property | Type | Meaning |
| --- | --- | --- |
| `task.Player` | `Player` | The player whose game runs it. |

| Method | Returns | Meaning |
| --- | --- | --- |
| `task:Await()` | the values | Waits until the function ends in the game; returns what it returned. |
| `task:Then(onDone?, onFailed?)` | `Promise` | Without waiting. |
| `task:OnReport(fn)` | `Task` | `fn(data)` gets each `Server.Report(data)` of the run. |
| `task:Send(data)` | `Task` | Hands the running function `data`: its `Server.OnMessage` handler gets it. |
| `task:SetReportLimit(count?, milliseconds?)` | `Task` | At most `count` reports in any `milliseconds`; the rest are dropped before `OnReport`. No `count` lifts it. **New.** |
| `task:Cancel()` | `boolean` | Stops the run in the game. |
| `task:GetState()` | `string` | `'pending'` while it runs, then `'resolved'` or `'rejected'`. |

A `TaskGroup` is the runs of one function in everyone's games. It is not a promise: it has no end.

| Method | Returns | Meaning |
| --- | --- | --- |
| `group:OnReport(fn)` | `TaskGroup` | `fn(player, data)` gets each report, with the player it came from. |
| `group:Send(data)` | `TaskGroup` | Sends `data` to every run. |
| `group:SetReportLimit(count?, milliseconds?)` | `TaskGroup` | The same, for each player's run. **New.** |
| `group:Cancel()` | `boolean` | Stops every run, and stops starting it for players who join. |
| `group:GetTask(player)` | `Task?` | The run in one player's game. **New.** |

### 3.30 `Vector2`, `Vector3`, `Vector4`

Values, not objects: two vectors with the same numbers are equal, and a vector never changes.
Also in an in-game function.

| Make | Meaning |
| --- | --- |
| `Vector2(x, y)`, `Vector3(x, y, z)`, `Vector4(x, y, z, w)` | A vector. |

| Field or operator | Meaning |
| --- | --- |
| `v.x`, `v.y`, `v.z`, `v.w` | Its numbers. |
| `a + b`, `a - b`, `-a` | Sum, difference, opposite. |
| `a * n`, `a / n` | Scaled by a number. |
| `a == b` | Equal numbers. |
| `tostring(v)` | `Vector3(1.0, 2.0, 3.0)`. |

| Method | Returns | Meaning |
| --- | --- | --- |
| `v:Length()` | `number` | Its length. |
| `v:Normalized()` | vector | The same direction, length 1. |
| `v:Distance(other)` | `number` | The distance between two points. |
| `v:Dot(other)` | `number` | The dot product. |
| `v:Cross(other)` | `Vector3` | The cross product (`Vector3` only). |
| `v:Unpack()` | numbers | Its numbers, as separate values. |
| `v:ToVector2()`, `v:ToVector3()` | vector | The first two or three numbers (`Vector3` and `Vector4`). |

### 3.31 `Handler`

What registering a hook, an event or a page callback returns.

| Method | Returns | Meaning |
| --- | --- | --- |
| `handler:Remove()` | `boolean` | Takes the handler off; false when it already was. |

---

### 3.32 `Interaction`

A prompt of the game's own ("press E to buy a coffee", with the player's own key) with one option or
several, at a place, on a shared entity, a player, in an area or on everything of a kind. **New.**

```lua
Interaction.Create(Vector3(-990.0, -2700.0, 20.0), {
    { id = 'buy_coffee', label = 'Buy a coffee', data = { price = 4 },
      canInteract = function(player, interaction, option, target) return shopIsOpen end,
      action = function(player, interaction, option, target) player:Notify('Here you go.') end },
})
```

- `Interaction.Create(target, options, settings?)`: `target` is a `Vector3`, a shared `Vehicle`, `Ped`
  or `Object`, a `Player` or an `Area`. `CreateOnModel(model, ...)`: every object of a model, found by
  each game, and every shared vehicle and ped of it. `CreateOnEvery(kind, ...)`: every shared
  `'Vehicle'`, `'Ped'`, `'Object'`, or other `'Player'`; a game is sent the four nearest.
- An option (`InteractionOption`; the owner's names, 2026-12-28): `id`, `label`, `description`,
  `canInteract`, `action`, `data`, `hold`, `radius`, `enabled`, `visibleTo`, `onFoot`; at most 32. The
  settings (`InteractionSettings`): `label` (what several are called as a whole), `offset`, `facing`,
  `bucket`, `enabled`, `visibleTo`. A single table in place of the list is the form before; it counts
  as one option, with one hint in the log per resource.
- Methods: `GetOptions`, `GetOption(id)`, `AddOption`, `SetOption(id, changes)`, `RemoveOption(id)`,
  `Refresh(player?)`; `Id`, `GetTarget`, `GetPosition`, `SetPosition`, `GetLabel`/`SetLabel` (the
  prompt's), `GetHold`/`SetHold`, `GetRadius`/`SetRadius` (every option's), `IsEnabled`/`SetEnabled`,
  `SetEnabledFor(player, enabled|nil)`, `SetLabelFor(player, label|nil)`,
  `GetVisibleTo`/`SetVisibleTo`, `GetBucket`/`SetBucket`, `Delete`; `Interaction.Get(id)`,
  `Interaction.All()`.
- **What a game shows** (`world/gameui/faces.rs`; the owner, 2026-12-28: "like it works in the
  game"). Each option has a button of its own: in the focus on a person, directly on a thing or a
  place (`GAME-UI.md`, 5.1). `ui.interactions` carries one prompt for each interaction, as before,
  and beside it (`options`) the options of those that have several or a greyed one; `ui.used` names the
  option. Both fields are ignored by a game and a server from before them (protocol 42 stays): an older game
  shows the one prompt, and its use opens the game's list menu with the options, as a menu of the
  server's own. A game names a prompt by a number, and an option by its key there; a press on what
  was shown a moment ago is never taken for something else.
- An option that is not `enabled` is shown greyed with its `description`, and no use of it counts.
- **`canInteract`** (`asking.rs`) runs on the server and is asked when a player comes within the
  option's radius + 4 m, again each second while they are near (on a model's objects every 5 s for
  everyone, as the server does not know who is near one), and right before `action`. Without a yes
  the option is hidden. Each question is a run of its own with the usual instruction limit; one that fails
  counts as no, is logged once and asked again after 10 s. A step (100 ms) spends at most about
  2 ms on questions, the longest unasked first.
- **The server decides.** A game is sent only the 64 nearest it may see within 60 m, and reports
  only "option K of prompt N was used" or "row N was chosen". The option's `action` and then
  `Interaction.OnUsed(fn(interaction, player, position, option, target))` run only when the
  interaction is there, enabled and shown to that player, the player is spawned, alive and within
  `radius` + 2 m by the server's own place for them, on foot when it asks, the hold (at least
  250 ms) has passed since their last use, and `canInteract` says yes.
- `data` and the functions never leave the resource's own Lua state.
- `offset` is in the frame of what it is on (right, front, up). For one on a model the use names the
  object by its prompt's place, as the game says; the server checks that the player is there.
- It goes with its entity, player or area, and with its resource. Limits are settings of server.toml:
  `interaction_limit` (2048 in all) and `interaction_resource_limit` (256 each).
- A game that cannot show them (another build of the title) says so once a session and is sent
  none.

### 3.33 `Menu`

A list of items in the game's own list menu, opened for one player at a time. **New.**

```lua
local menu = Menu.Create({ title = 'Coffee', items = {
    { id = 'espresso', label = 'Espresso', price = 4 },
    { id = 'latte', label = 'Latte', price = 6, description = 'With milk.' },
} })
Menu.OnSelected(function(m, player, selection)
    if m == menu then player:Notify('One ' .. selection.item.label .. '.') end
end)
```

- `Menu.Create(options)`: `title`, `style` (`'list'`; `'shop'` is reserved and answers
  `false, 'unsupported'` until the shop screen is done), `items` (at most 256, 32 categories),
  `currency` (`'$'`). An item (`MenuItem`): `id`, `label`, `description`, `price` (text only),
  `category` (a row that opens the category's items), `disabled`, `data` (kept on the server,
  never sent to a game).
- `menu:Open(player, { at, highlight, perPlayer })`: `true`, or `false` and `'gone'`, `'dead'`,
  `'not-spawned'`, `'too-far'` or `'unsupported'`. `at` is where it hangs (a place, an entity, a
  player or an `Interaction`); it closes past 5 m from it. `perPlayer` changes items for this
  player only.
- `SetItems`, `SetItem(id, changes)` (the players who have it open see the new rows; each send has
  its own serial, and a choice made on old rows is ignored), `Close(player?)`, `IsOpenFor`,
  `GetPlayers`, `GetItems`, `Delete`; `Menu.Get`, `Menu.All`, `Menu.GetOpen(player)`.
- Hooks: `Menu.OnSelected(fn(menu, player, selection))` with `selection = { item, index }`, the
  server's own item as that player was shown it (its `data` too), the menu staying open;
  `Menu.OnHighlighted` (at most five a second); `Menu.OnClosed(fn(menu, player, reason))` with
  `'back'`, `'script'`, `'replaced'`, `'too-far'`, `'died'`, `'left'`, `'busy'` (the game's own
  menu, map or pause menu took over) or `'deleted'`.
- **The server decides.** A game reports only "row N of serial S"; the server checks the menu is
  open for that player with that serial, the row exists and is not greyed, and the player is
  alive and in reach.

### 3.34 `Dialog`

A question to one player with up to five answers, in the game's own list menu. **New.**

```lua
local asked = Dialog.Ask(player, { title = 'Garage', text = 'Sell it?', choices = { 'Yes', 'No' } })
if asked and asked:Await() == 1 then player:Notify('Sold.') end
```

- `Dialog.Ask(player, { title, text, choices, timeout })`: a promise of the choice's number (1 the
  first), or nil when they backed out, it timed out, was closed (`Dialog.Close(player)`) or
  replaced; or `false` and `'gone'`, `'dead'`, `'not-spawned'` or `'unsupported'` at once. When
  the player leaves, a thread waiting on it ends quietly.
- The choices are rows of the list menu, the title above them, the text on a `card` notice. A
  dialog and a `Menu` share the list: each replaces the other.

### 3.35 Notices and the objective

Methods of `Player`. **New.**

| Method | Returns | Meaning |
| --- | --- | --- |
| `player:Notify(text, { kind, title, duration })` | `true`, or `false, why` | A notice of the game's own: `'tip'` (the default), `'toast'`, `'card'`, `'big'` or `'banner'`, always whole (a kind without room gives way to `'tip'`); `text` up to 200 letters; `duration` 1000 to 30000 ms. At most ten a second a player (`'limit'`). |
| `player:ClearNotices(kind?)` | `true`, or `false, why` | Takes down the notices shown, of one kind or all. |
| `player:SetObjective(text?)` | `true`, or `false, why` | The game's objective line; nil clears it. |

### 3.36 `Blip` and `Marker`

Marks kept by the server and given to each game that should see them. **New.**

- `Blip.Create(target, { sprite, scale, radius, flashing, everyZoom, label, colour, visibleTo,
  bucket })`: a mark on the map and radar at a place, or following a player or an entity.
  `label` is its name on the map in the resource's own words (1 to 64 bytes); `colour` one of the
  marker's colour words (protocol 21); `everyZoom` keeps its icon on the big map at every zoom
  (the game's mission style; protocol 42). `Blip.Get`, `Blip.All`; methods `Get`/`Set` for
  `Target`, `Position`, `Sprite`, `Scale`, `Radius`, `Flashing` (`IsFlashing`), `SeenAtEveryZoom`
  (`IsSeenAtEveryZoom`), `Label`, `Colour`, `VisibleTo`, `Bucket`; `Exists`, `Delete`.
- `Marker.Create(position, { shape, radius, height, rotation, colour, alpha, trigger, visibleTo,
  bucket })`: one of the game's markers (`cylinder`, `chevron`, `pink_cylinder`; colours `red`,
  `green`, `blue`, `yellow`, `white`). Methods as the blip's, plus `GetPlayers`.
  `Marker.OnEntered(fn(marker, player))` and `Marker.OnLeft(fn(marker, player))`: the server
  judges who is inside about ten times a second.
- Each belongs to its resource and goes when it stops; 1,024 of each on a server, 256 a resource.

### 3.37 `Area`

A resource's own place in the world, on the server only. **New.**

```lua
local garage = Area.CreateBox(Vector3(-1000.0, -2700.0, 20.0), Vector3(20.0, 30.0, 8.0), { heading = 45 })
Area.OnEntered(function(area, player)
    if area == garage then print(player.Name, 'is in the garage') end
end)
```

- `Area.CreateSphere(center, radius)`, `Area.CreateBox(center, size, { heading })`,
  `Area.CreatePolygon(corners, { floor, ceiling })` (3 to 64 corners, `x` and `y`); sizes above 0
  and at most 10,000 m; edges count as inside. `Area.Get(id)`, `Area.All()`: the resource's own,
  at most 1,024.
- `area.Id`; `area:GetShape()`, `area:Contains(position)`, `area:GetPlayers()`,
  `area:HasPlayer(player)`, `area:Delete()`.
- The runtime checks every area against the players' accepted positions each time the server
  hands it a new list. `Area.OnEntered(fn(area, player))` and `Area.OnLeft(fn(area, player))`
  run in the owning resource only. A player without a position is in no area; one who leaves the
  server, or an area that is deleted, is not heard as leaving. Buckets are not considered.

### 3.38 `Voice`

How far each player's voice carries, and channels. **New.** Speech travels on the `VOICE`
datagram lane (protocol 20); the server's relay hands each frame on at once.

- Ranges: `Voice.SetRange(name, metres)` (1 to 1,000 m; any number of names),
  `Voice.RemoveRange(name)`, `Voice.GetRange(name)`, `Voice.GetRanges()`,
  `Voice.GetDefaultRange()` (`set voice_radius`, the range of a player without one),
  `Voice.SetPlayerRange(player, name?)` (`invalid` for an unknown name),
  `Voice.GetPlayerRange(player)`.
- Channels: `Voice.JoinChannel(player, channel, how?)` with `how` `'talk'` (default), `'radio'`
  (heard only while `Voice.SetTransmitting(player, true)`) or `'listen'`;
  `Voice.LeaveChannel`, `Voice.GetPlayerChannels(player)`, `Voice.GetChannelPlayers(channel)`,
  `Voice.IsTransmitting(player)`. Members hear each other anywhere in the world, across buckets,
  unfaded; no limit on channels or memberships.
- Near voices stay within the speaker's routing bucket and range; the frame tells the listener's
  game the range, so it fades out at the right distance. A listener near the speaker and on a
  shared channel hears them once, near.
- Hearing, per listener and speaker: `Voice.SetMuted(listener, speaker, muted)`,
  `Voice.IsMuted`, `Voice.SetVolume(listener, speaker, percent)` (0 to 200, 100 as spoken),
  `Voice.GetVolume`. A mute stops the relay sending that pair; the volume rides in each relayed
  frame (byte 21). Players have no key or menu for it: a resource opens it up.
- Channel volumes, per listener and channel: `Voice.SetChannelVolume(listener, channel,
  percent)` (0 to 200; kept until changed or the listener leaves, also out of the channel),
  `Voice.GetChannelVolume`, `Voice.GetChannelVolumes(listener)`. A channel frame's volume byte
  is the pair volume times the loudest shared channel's volume over 100, at most 200 (no wire
  change); a near frame keeps the pair volume.
- Who is talking: `Voice.IsTalking(player)` (their voice reached the relay in the last
  300 ms, `TALKING_HANG`), `Voice.GetTalking()`, `Voice.GetHeardChannels(player)` (`talk`
  channels, and `radio` ones while transmitting), `Voice.OnTalkingChanged(fn(player,
  talking))`: the start at the first frame the relay takes, the stop from the resources' turn
  once the hang passed. A speaker the relay refuses is not talking; one muted for everyone is.
  The indicator is the resource's (a page); the framework's own badge stays.
- Effects (protocol 33), optional and off until a resource defines and assigns one:
  `Voice.SetEffect(name, options)` (the whole definition; up to 64), `Voice.RemoveEffect(name)`,
  `Voice.GetEffect(name)`, `Voice.GetEffects()`. An effect is a set of numbers for one fixed chain
  of stages: `highpass`, `drive`, `noise`, `squelch`, `lowpass`, `reverb` and `room`, `volume`, and
  `fade`, the exponent of a near voice's fade. No effect is built in; the guide has recipes.
- Where an effect applies: `Voice.SetChannelEffect(channel, effect?)` (up to 1,024 channels, kept
  while the channel is empty), `Voice.SetPlayerEffect(player, effect?)` (as heard near),
  `Voice.SetListenerEffect(listener, effect?, scope?)` with `scope` `'near'` (default) or `'all'`,
  `Voice.SetPairEffect(listener, speaker, effect)` (a name, `false` for plain, nil to clear), and
  the `Get...` of each. One plays per voice: near, the pair's, else the listener's, else the
  speaker's; on a channel, the listener's with `'all'`, else that of the channel whose volume
  counts. `Voice.GetHeardEffect(listener, speaker, channel?)` answers that rule. An unknown effect
  is `invalid`; an assignment keeps the name, so it plays again once the effect is made again.
- The server decides and the listener's game processes (`romevi-voice`, `effects/`): the order
  `voiceEffects` carries the table to every game when its push stream opens and on a change, and
  each relayed frame names the effect it is heard through (byte 34; 0 for none). An effect is how a
  voice sounds, never whether it is heard: privacy is muting and routing. Effects and channels'
  effects are the server's; a player's go when they leave.
- In-game half (`sides = ["server", "ingame"]`): `Voice.SetLocalMuted(speaker, muted)`,
  `Voice.IsLocalMuted(speaker)`, `Voice.SetLocalVolume(speaker, percent)`,
  `Voice.GetLocalVolume(speaker)`, kept in that game until it leaves the server; they reach the
  game's voice through the runtime's bridge (operation 2). Server and local volumes multiply.
- `Voice.IsEnabled()`; without voice every change answers `false, 'unsupported'`. Ranges and
  channels are the server's (they outlive the resource that set them); a player's choices,
  mutes, volumes and channel volumes go when they leave.

### 3.39 `Wardrobe`

What a ped model can wear, by category, the other colours of its pieces, and the game's outfits
for it. **New.** Server-only;
every function answers at once from the server's own table (`data/wardrobes.txt`, made from the
game catalog), the same for every player, with nobody online: the server knows this without any
game, and no native gives it (the game's kit listing natives hand over arrays of the game's
script machine, and are refused).

| Function | Returns | What it does |
| --- | --- | --- |
| `Wardrobe.GetCategories(model)` | `WardrobeCategory[]` | The categories a model has pieces in, by group (`face`, `hair`, `makeup`, `tattoo`, `clothing`, `jewellery`, `other`), then by word, then by hash. Empty for a model the table does not have. |
| `Wardrobe.GetPieces(model, category, options?)` | `integer[]` | The pieces of one category a model can wear: its own first, then, in a category of styles and for a person, every other style of it. Each once, in a fixed order (named pieces by name, then by key). `options.own = true`: its own only. Empty for an unknown model or category. |
| `Wardrobe.GetOutfits(model)` | `WardrobeOutfit[]` | The game's outfits for the model, in the game's order: `name` (hash), `picked` (the game may pick it by itself), `pieces` (a whole skin with the model; at most 64), `variants` (piece to colour key, or nil). |
| `Wardrobe.GetVariants(model, piece)` | `integer[]` | The colour keys the model's wardrobe has a piece in besides its normal one, in order; empty when only the normal colour is known. A skin wears one through `variants` (protocol 23). |
| `Wardrobe.GetCategory(piece)` | `integer?` | The category of a piece; nil for a piece the table does not have. |

- `WardrobeCategory`: `category` (hash), `name` (its word, or nil), `group`, `zone` (a tattoo
  category's body zone), `count`, `own`, `everyBody` (a category of styles), `several` (a person
  wears several at once: the tattoo categories).
- A person is a model whose wardrobe holds a person's body pieces (the generator marks it); a
  category of styles is hair, facial hair, eyebrows, their colours, make-up, tattoos, piercings,
  grills and nails (the generator marks it). The server holds neither list.
- The table refuses nothing: `SetSkin` and `PreviewSkin` check shape only; a piece the game does
  not put on is in `missing`, and so is a piece it put on in its normal colour because it has not
  the colour key asked for.

### 3.40 `Files`

A resource's own files on the server, for maps, saved layouts and other documents too large for
`Storage`: one folder per resource in `db/files/<resource>/`, apart from the resource's shipped
files (which `Resource.LoadFile` reads). Everything returns at once. A name is relative, `/`
between folders, 1 to 4 parts of 1 to 64 of `A-Z a-z 0-9 . _ -`, not starting or ending with a
dot, never a Windows device name. A write goes to a file beside the target first, then takes its
place. The owner's `files_max_file_mb` (default 4, at most 8: a resource has 16 MiB of memory),
`files_max_resource_mb` (256) and `files_max_count` (1000) hold; a bad name, a limit or a disk
error raises.

| Function | Returns | Meaning |
| --- | --- | --- |
| `Files.Write(name, text)` | | Saves text (any bytes) as a file, replacing what it held; its folders are made. |
| `Files.Read(name)` | `string?` | What a file holds; nil when there is none. |
| `Files.Exists(name)` | `boolean` | Whether a file (not a folder) of this name is kept. |
| `Files.Delete(name)` | `boolean` | Removes a file and the folders it leaves empty; false when there was none. |
| `Files.List(folder?)` | `FilesEntry[]` | `{ name, size }` of each file in the folder and those inside it (all when left out), by whole name. |

It is a group of its own, not methods of `Storage` or `Resource`: the server stores and checks
files, which `Storage`'s keys and `Resource`'s shipped files are not.

### 3.41 `Textures`

Which of the game's textures show a texture a resource streams (`stream/<name>.dds`) instead.
**New**. Server-only. The server keeps one map for the
world, `original key -> streamed texture name`, each entry owned by the resource that set it, and
sends the whole map to every game (`textureReplacements`), a joining one too.

| Function | Returns | What it does |
| --- | --- | --- |
| `Textures.Replace(original, texture)` | `boolean` | `original` is a texture's name or its 64-bit key (`Hash.Texture`); `texture` the name of a `.dds` a running resource streams. False, with a console line, when no running resource streams `texture`, `assets_replace off` forbids it, or 4096 entries (or one packet) are reached. Again by the same resource: takes the place of its earlier entry. |
| `Textures.Restore(original)` | `boolean` | Takes the calling resource's entry back; another resource's entry for the same original shows, if there is one. |
| `Textures.GetReplacement(original)` | `string?` | The streamed texture in force for it. |
| `Textures.GetReplacements()` | `table[]` | `{ original, texture, resource }`, ordered by key. |

- Of two resources' entries for one original, the last set wins while it runs. A manifest's
  `replace = ["x.dds"]` is an entry `key(x) -> x` of the resource, below any script's entry.
- A resource's entries go when it stops. The map is the server's: nothing is per player.
- A game binds names through an alias table of its own, so a replacement shows on what the game
  loads after it; something already on screen may keep its texture until it is loaded again.

### 3.42 `Occluder` and sight

What a player can see, on the server only. **New.** A game is not sent what its player cannot
see: a player or an entity an occluder box hides from them is left out of their view (the
server's `world/sight`). Boxes are the owner's (`occluder` in server.toml) and the resources'.

- `Occluder.CreateBox(center, size, { heading, bucket })` (sides above 0 and at most 2,000 m;
  `bucket` nil: every bucket), `Occluder.Get(id)`, `Occluder.All()`: the resource's own, at most
  4,096, gone when it stops. `occluder.Id`, `occluder:Exists()`, `occluder:GetShape()`,
  `occluder:Delete()`.
- Marks, each the resource's own until it lets go, stops, or the player leaves (4,096 in all):
  `entity:SetAlwaysShown(shown)` and `player:SetAlwaysShown(shown)` (to everyone in range),
  `player:SetShownTo(viewer, true|false|nil)` (always, never, by sight; the last resource to set
  a pair decides), `player:SetSeesAll(enabled)`; and their getters `IsAlwaysShown`,
  `GetShownTo(viewer)`, `GetSeesAll()`.
- `entity:SetHidden(hidden)` and `player:SetHidden(hidden)` (`boolean, reason?`: `gone`), with
  `IsHidden()`: sent to no game, a mark like the others. Shown all the same to a viewer named with
  `SetShownTo(viewer, true)` and to one who sees all; hidden beats always shown. A game that is
  never shown an entity does not simulate it.
- `player:CanSee(target)`: whether the server shows that player or entity to this player's game
  now, for a resource that sends places itself.
- `Player.OnSightGained(fn)` and `Player.OnSightLost(fn)`, `fn(viewer, target)`: a player came
  into another's view or left it, each direction its own, players only (`CanSee` for an entity).
  The server looks every 250 ms (`world/sight/watch.rs`, `SIGHT_EVERY`) and only while a running
  resource listens to either; the first look after a handler appears is a baseline that fires
  nothing (a resource seeds itself with `Player.All()` and `CanSee`); a pair that came and went
  between two looks fires neither; nothing when either player leaves (`Player.OnLeft`).
- With `hit_cover` (`log` by default, `refuse`, `off`) a hit is checked against the boxes (3.10).

### 3.43 `PausePage`

A page of sections and rows in the game's own pause (Esc) menu. **New (protocol 35).**

```lua
local page = PausePage.Create({ title = 'Garage', sections = {
    { title = 'My car', rows = {
        { id = 'bring', kind = 'action', label = 'Bring my car' },
        { id = 'lock', kind = 'toggle', label = 'Lock when I leave', value = true },
    } },
} })
PauseEntry.Create({ label = 'Garage', pages = { page } })
PausePage.OnSelected(function(shown, player, selection)
    if selection.row.id == 'bring' then player:Notify('On its way.') end
end)
```

- `PausePage.Create(options)`: `title`, `description`, `sections` (1 to 8, 64 rows together),
  `backLabel`. The page, or `false, 'limit'`. A row (`PauseRow`): `id`, `kind` (`'action'`,
  `'text'`, `'toggle'`, `'slider'` from 0 to 10, `'choice'` of 2 to 16 texts, `'page'`), `label`,
  `description`, `disabled`, `hidden`, `value`, `choices`, `page`, `data` (never sent). There is no
  row to type into, on purpose: no page can ask for a password.
- For everyone: `SetTitle`, `SetDescription`, `SetSections`, `SetRow(id, changes)`, `AddRow`,
  `RemoveRow`, `MoveRow`. For one player: `SetRowFor(player, id, changes|nil)`. Values are kept per
  player: `GetValue(id, player)`, `SetValue(id, value, player?)`.
- `page:Open(player)`: `true`, or `false` and `'gone'`, `'not-spawned'`, `'not-shown'`, `'limit'`
  or `'unsupported'`. `Close(player?)`, `IsOpenFor`, `GetPlayers`, `Delete`; `PausePage.Get`,
  `All`, `GetOpen(player)`.
- Hooks: `OnSelected(fn(page, player, { row, index }))` for `action` rows; `OnChanged(fn(page,
  player, { row, value, previous }))`; `OnOpened(fn(page, player))`; `OnClosed(fn(page, player,
  reason))` with `'back'`, `'script'`, `'deleted'`, `'left'` or `'busy'`.
- **The server decides.** Pages are sent ahead, each version with a serial of its own, at most four
  a second. A game reports "row N of serial S was pressed" or "is now V"; the server checks the
  serial, the row, its kind and the value, at most ten a second.
- A script opens a page at most once in three seconds, and not for ten seconds after the player
  backed out of one a script opened. Escape and back are always the game's.
- Limits are settings of server.toml: `pause_page_limit` (64) and `pause_page_resource_limit` (16).

### 3.44 `PauseEntry`

An entry in the pause menu with one to six pages, a tab each. **New (protocol 35).**

- `PauseEntry.Create({ label, pages, enabled, visibleTo, inSettings })`: the entry, or `false` and
  `'limit'` (four are shown to everyone already) or `'invalid'` (a label that starts with
  `ROME VI`). A player sees at most four, the oldest first.
- `GetLabel`/`SetLabel`, `GetPages`/`SetPages`, `IsEnabled`/`SetEnabled`, `SetEnabledFor(player,
  enabled|nil)`, `GetVisibleTo`/`SetVisibleTo`, `Delete`; `PauseEntry.Get`, `All`.
- `entry:GetPlacement(player)`: `'list'` (a row of the menu's first list), `'settings'` (tabs after
  the game's own in Settings), or nil and `'hidden'`, `'unsupported'` or `'gone'`. The game
  chooses; a script works the same either way.

### 3.45 `PauseMenu`

The game's own entries, the few a player can do without (now `'store'`). **New (protocol 35).**

- `PauseMenu.SetGameEntry(name, { hidden, label })`: `true`, or `false` and `'protected'` or
  `'unknown'`. `GetGameEntries()`, `GetGameEntry(name)`, `ResetGameEntries()`. The later resource
  wins; a stopped resource's change is taken back.
- `PauseMenu.GetSupport(player)`: `{ pages, entries, gameEntries }`.

### 3.46 `AntiCheat` and `Exemption`

A player's flags, a resource's own word, and what a resource lets a player do. **New.** The flags
and their rules are the server's (`guard/`); a script sees a flag's category and state only.

- `AntiCheat.IsDetecting()`; `AntiCheat.GetFlags(player)` (`{ movement = 'suspect' }`),
  `AntiCheat.GetFlag(player, category)` (`'clean'` without one);
  `AntiCheat.OnFlag(fn(player, { category, state }))`: a state rose; does not ask, and runs before
  the server's own action. `AntiCheat.Clear(player, category?)` needs the ACE `anticheat.clear`.
- `AntiCheat.Report(player, name, { level, details })`: category `'resource'`, at most
  `'suspicion'` unless the owner trusts the resource (`anticheat_trust_strong`, `_proof`); 20 a
  minute a player. `AntiCheat.SetTripwire(name)`: a page callback the page never calls; a call is a
  report.
- `AntiCheat.Exempt(player, what, { duration })` and `AntiCheat.ExemptArea(area, what)` give an
  `Exemption` (`End()`, `IsActive()`); `what` is `'movement'`, `'flight'`, `'speed'`,
  `'teleport'`, `'health'`, `'weapons'`, `'combat'` or `'all'`.
  `AntiCheat.GetExemptions(player)`. An exemption speaks to the anti-cheat only, never to the
  server's rules, and ends with its resource.
- The API's own actions need none: every order to a game, every native a resource sends and every
  in-game function it runs is told to the anti-cheat by what it does (`guard/orders.rs`,
  `romevi_natives::effects`). A new order does not compile until it is given its kind there.

### 3.47 `ParticleEffect`

The game's particle effects, from the server alone (protocol 42). **New.** A game never shares
one of its own: some of the game's effects start a real fire.

- `ParticleEffect.Play(asset, name, position, { rotation, scale, alpha, tint, bucket })`: once,
  in the games whose player is within 150 m; returns how many. `asset` and `name` are names (up
  to 64 bytes) or hashes; `tint = { r, g, b }` of 0 to 255.
- `ParticleEffect.Create(asset, name, target, { rotation, offset, scale, alpha, tint, bucket })`:
  a loop at a place or on a vehicle, ped or object. The server keeps it (`world/particles/`) and
  gives it to each game whose player comes within 150 m (`particlesPut`), late arrivals included,
  and takes it out at 175 m (`particlesStop`). One on an entity is seen in its bucket and ends
  with it. At most 256 on the server and 64 a resource; a resource's fade out when it stops.
  `ParticleEffect.Get`, `ParticleEffect.All`; methods `Get`/`Set` for `Scale`, `Alpha`, `Tint`;
  `Exists`, `Stop` (fades out), `Remove` (at once).
- The game loads the asset without blocking its frame (`REQUEST_NAMED_PTFX_ASSET`,
  `HAS_NAMED_PTFX_ASSET_LOADED`) and plays with `USE_PARTICLE_FX_ASSET` and the starters; a
  one-shot waits at most ten seconds for its asset.

### 3.48 `ScreenText`

The resource's texts on a player's screen, in the game's own fonts. **New.** In-game only
(`sides = ["ingame"]`): a group of four functions, `Set(name, text, options?)` (`true`, or
`false, 'unsupported'` on a game that cannot draw text), `Remove(name)`, `RemoveAll()` and
`GetWidth(text, options?)` (0 to 1 of the screen, nil until the fonts are read). Options are one
table: `x`, `y`, `size` (the em in pixels of a 1080 high screen), `font` (`regular`, `bold`,
`condensed`, `heavy`, `mono`, `round`, `title`, `script`), `colour` (`{ r, g, b, a? }`), `align`
(`'left'`, `'centre'`, `'right'`), `wrap`, `outline`, `shadow`.

- It is no wrapper of a native: the game has none that draws text at a point of the screen. The
  framework reads the game's font library while the game starts (a hook on the factory of its
  archive objects, every address checked byte for byte), draws the glyphs into pages in the
  game's picture store, keeps the texts and draws each letter as a sprite every frame.
- Texts are kept per resource by name (at most 64, 512 characters each) until removed, the
  resource stops or the player leaves the server. All texts together draw at most 300 sprites a
  frame (the game draws some 400 script sprites a frame in all); a text that does not fit is left
  out whole.
- The calls reach the framework through the runtime's bridge (operation 4), as `Voice`'s local
  calls do (operation 2). Nothing goes over the network.

### 3.49 `Recording`

A recording of a player's microphone or screen, kept by the server as a file of its resource's.
**New.** `player:RecordVoice({ name })` or `player:RecordScreen({ name, width, fps, kbps, sound })`
asks the player's game, which refuses what they did not allow in their launcher before they joined
(`permissions` in the manifest); it resolves with the `Recording` once their game started it. Nothing in the
game shows it: their launcher lists every recording that runs, with a button to end it,
and none starts before it is listed. The microphone is open, and frames are taken, only while the player
is at the game. Files are Ogg Opus (voice) or H.264 and AAC in fragmented MP4 (screen, encoded by the
player's Windows; the picture Motion JPEG in the same file, within the same bitrate, on a PC without an
H.264 encoder that works) in
`db/recordings/<resource>/`, valid at every part written, within `recordings_max_resource_mb`,
`recordings_max_total_mb`, `recordings_max_at_once`, `recordings_max_minutes` and, for the screen's
bitrate, `recordings_max_screen_kbps`.

- `recording.Id`, `.Player`, `.Kind` (`'voice'` or `'screen'`), `.Name` (`hello.ogg`), `.Active`;
  `recording:Stop()` (a promise of its `RecordingFile`), `recording:GetBytes()`,
  `recording:GetSeconds()`, `recording:GetCodec()` (`'opus'`, `'h264'` or `'mjpeg'`; nil for a
  screen recording until its first part arrived). A `RecordingFile` has `name`, `kind`, `bytes`,
  `seconds` and `codec`.
- `Recording.List()`, `Recording.GetInfo(name)`, `Recording.Read(name, offset, length)` (at most
  1 MiB a call), `Recording.Delete(name)`, `Recording.GetUsage()`: the resource's own recordings.
- `Recording.OnEnded(fn(recording, reason, file))`: `reason` is `stopped`, `player`, `revoked`,
  `hidden`, `length`, `slow`, `microphone`, `left`, `full` or `failed`.

It is a class, not a group of `Files`: the server orders, watches and ends a recording, and keeps
its files apart, with limits of their own.

`VoicePlayback.Play(name, { players | position, range, bucket, effect, volume, from })` plays one
of the resource's voice recordings through the voice relay, as a speaker no player is (ids from
`1 << 62`), a frame every 40 ms; `playback:Stop()`, `.Active`, `.Name`;
`VoicePlayback.OnEnded(fn(playback, reason))` (`finished`, `stopped`, `missing`). At most 16 on
the server and 4 a listener.

### 3.50 `PersonalVehicle`

A vehicle a player owns, in the world or put away. **New.** Server only. The server holds every one
and keeps it by portal account in the world file (table `personal_vehicles`); every resource sees
the same ones. One that is out is an ordinary `Vehicle`: no second sync, tank or hand-over. A game
says nothing about one, so there is no packet for it.

| Function | Returns | Meaning |
| --- | --- | --- |
| `PersonalVehicle.Add(owner, options)` | `PersonalVehicle?, reason?` | A new one, put away. `owner` is a `Player` or an account. `gone`, `full`. |
| `PersonalVehicle.AddFrom(owner, vehicle, options?)` | `PersonalVehicle?, reason?` | A vehicle that stands in the world, which stays out. `gone`, `full`, `taken`, `street`, `destroyed`. |
| `PersonalVehicle.Get(id)`, `.All()`, `.GetOf(owner)` | | One, all, an owner's. |
| `PersonalVehicle.FromVehicle(vehicle)` | `PersonalVehicle?` | Whose vehicle this is. |

| Property or method | Returns | Meaning |
| --- | --- | --- |
| `personal.Id`, `personal.Model` | `integer` | The id holds over restarts. |
| `personal:GetInfo()` | `table?` | Everything in one table. |
| `GetOwner`, `GetAccount`, `SetOwner(owner, options?)` | | Whose it is. |
| `GetName`, `SetName`, `GetPlate`, `SetPlate`, `GetParts`, `SetParts` | | Its looks, changed in the world too. |
| `GetState`, `SetState(state)`, `Repair()` | | Health, fuel, dirt, lock and what is broken, as last seen. |
| `GetData(key)`, `GetAllData()`, `SetData(key, value)` | | Values of the resources' own; a trunk is one, the server does not know the game's. |
| `GetAccess()`, `SetAccess(who)` | | `'everyone'`, `'owner'` or a list; the server refuses the seat to the others. |
| `IsOut()`, `GetVehicle()`, `GetPosition()` | | Where it is, or was last seen. |
| `Spawn(position, heading?, bucket?)` | `Vehicle?, reason?` | Out at once; nobody is asked. |
| `Call()`, `Deliver(position, heading?, bucket?)` | `Promise` | Beside its owner, or to a place; `OnCalling` is asked. |
| `Store()`, `Remove(options?)`, `ShowOnMap(options?)` | `boolean, reason?` | Put away; gone for good; its icon on the owner's map. |
| `Exists()`, `IsPersisted()` | `boolean` | |

| Hook | Handler | When |
| --- | --- | --- |
| `OnAdded`, `OnDestroyed` | `fn(personal)` | |
| `OnRemoved` | `fn(personal, info, reason)` | `'removed'`, `'owner-left'`. |
| `OnChanged` | `fn(personal, what)` | A script changed it; not for wear. |
| `OnCalling` | `fn(personal, how)` | **Asks.** `'call'`, `'deliver'`. |
| `OnCalled` | `fn(personal, vehicle, how)` | |
| `OnStored` | `fn(personal, reason)` | `'stored'`, `'owner-left'`, `'gone'`. |

- `persist = false` keeps one out of the world file; it goes with its owner, and `OnRemoved` hands
  over everything for the resource's own database. A player without an account has only such ones.
- At most 100 an owner, 10 of them out, 16 KB of data each. After a restart none is out.
- The game's own personal vehicles are items of the story character's inventory. No native adds or
  lists them, and in free roam the scripts that offer them do not run, so this class does not fill
  them. The icon is a `Blip`.

### 3.51 `LoadingScreen` and `SkyCamera`

What a join shows, in a resource's hands, for each player and at any time in play: the game's loading
screen, and a camera above the map. They are two parts, each held by one resource, apart from each other and
from the spawn. A server whose resources call neither shows what it always did.

- `player.LoadingScreen` (`PlayerLoadingScreen`): `loadingScreen:Show({ text, limit })` and
  `loadingScreen:Hide()`, promises, resolved once the player's game shows it or not;
  `loadingScreen:SetText(text)`, `loadingScreen:IsShown()`, `loadingScreen:Release()`; `.Player`.
- `player.SkyCamera` (`PlayerSkyCamera`):
  `skyCamera:Rise({ position, height, angle, heading, seconds, limit })`,
  `skyCamera:MoveTo(position, { height, angle, heading, seconds })` and
  `skyCamera:Land(position?, { seconds })`, promises, resolved once the camera is there;
  `skyCamera:GetState()` (`'down'`, `'rising'`, `'up'`, `'moving'`, `'landing'`),
  `skyCamera:Release()`, `skyCamera:IsSupported()`; `.Player`.
- The hooks for every player are the groups', the player first, as `Phone` has them:
  `LoadingScreen.OnShown(player)`, `LoadingScreen.OnHidden(player)`, `SkyCamera.OnUp(player)`,
  `SkyCamera.OnLanded(player)`.
- A promise rejects with `gone`, `not-yours`, `unsupported`, `replaced`, `limit`, `timeout`, `not-up`,
  `not-spawned` or `spectating`.

**The server decides** (`world/sky/`, pure): who holds what until when. It sends a game its whole wish with a
growing number, and the game answers with that number, whether the loading screen shows and where the camera is.
A part ends with its resource, its player and its limit (120 seconds, at most 900); a line on the console says
so, and the game's own course goes on. While a player's camera is held they are out of the world as a
spectator is: hidden, frozen, unhurt, and no position of theirs is taken.

**In the game** (`world/sky/`: `held.rs`, `kept.rs`, `flight.rs`) the camera is a script camera of the
framework's own. The game's switch camera takes one place for each switch, and no height, angle or time.
It takes the picture over where the switch camera has it. It comes down once the player stands at their place and
the ground there is loaded, or after 30 seconds.

**Older games.** The protocol's number stays 42. The server names `sky_camera` among the features' systems; a
game that knows it answers `sky.support`, and only such a game is sent a wish. For any other the calls end with
`unsupported` 15 seconds after the join at the latest, and at once from then on.

### 3.52 `PlayerCharacterSwitcher` and `CharacterSwitcher`

The characters a player may switch to, on the story's own key: `player.CharacterSwitcher`, as
`player.Phone` is their phone. **New**, protocol 42 (older games have none and are never sent it:
`IsSupported` is false). An entry is no object: it is only words, a skin and an id of the script's.
No setting: a player with no entries has no switcher.

- `switcher:Add({ id, name, line, skin, picture, locked, current })`: `true`, or `false` and
  `'exists'`, `'limit'` (512 pictures sent to one game), `'not-png'`, `'too-large'` or `'gone'`.
  `:Change(id, changes)` (false takes a field off), `:Remove(id)`, `:Clear()`, `:Get(id)`, `:All()`,
  `:SetCurrent(id)`, `:GetCurrent()`.
- `:Open()`, `:Close()`, `:IsOpen()`, `:IsSupported()`, `.Player`.
- `switcher:SetOptions({ name, line, counter, slots })` and `:GetOptions()`: what is shown beside the
  portraits (all off at first, as in the game's own) and how many portraits at once (`false`: as many as
  there is room for). The player's, set by the last resource, back to the first when it stops.
  `switcher:Select(id)` moves the highlight. There is no limit on the characters.
- For all players, in the group: `CharacterSwitcher.OnChosen(fn(player, id))`, to the entry's resource
  alone; it changes nothing by itself. `CharacterSwitcher.OnClosed(fn(player, reason))`.

The portrait is made by the player's own game of the entry's skin; no picture leaves their PC.

### 3.53 Entries and own apps on `player.Phone`

What a resource puts in one player's phone. **New**, protocol 42: a game that knows it answers
`phone.apps.support` to the server's `phone_apps`, and only then is sent any of it. An older game is
given the same tiles with a borrowed list screen, and for a page the words that it needs a newer
ROME VI.

- `phone:GetStockApp(word)` (a `PhoneStockApp`) and a list app (`PhoneApp`) hold **entries** with the
  same functions: `AddEntry(entry)`, `SetEntry(id, changes)` (false takes a field off),
  `RemoveEntry(id)`, `ClearEntries()`, `AddMessage(id, message)`, `GetEntry(id)`, `GetEntries()`,
  `Refresh()`, `Open()`, `Close()`. The first entry puts the server's list in a stock app's place.
- An entry is a table of `id`, `label`, `data`, `action`, `canInteract` and what it shows; an option of
  it has the same names. Their functions get `(player, app, entry, option)`. `data` and the functions
  stay in the script; the server keeps what is shown.
- `phone:AddApp({ id, label, icon, badge, order, page = ... | list = ... })`, `FindApp`, `RemoveApp`.
  `Phone.DefineApp(options)` is a design for everybody, given with `phone:AddApp(design, changes?)`.
  A page is one of the resource's `dui_pages`, on the phone's screen through the pages' host, with
  `app:Send(data)` and `app:SetFocus(focus, cursor)`.
- `phone:SetOwner({ name, picture })`: whose phone Settings and Fitness say it is (a character's name, set
  by the script at each switch); without it the
  player's name and the portrait of their look, made in their own game (the switcher's portraits).
- Hooks, to the entry's resource alone: `Phone.OnEntryPicked`, `OnOptionPicked`, `OnEntryButton`,
  `OnCalled`, `OnWritten`, `OnEntryDelete`, each `(player, app, entry, ...)`.
- **The server decides.** A game says "row K in view S of app A"; the server checks it against the
  view it sent and runs the script's function. Nothing is added, sent or removed by a player's act.
- Back always ends at the phone's home screen: the page is asked, and has a moment to answer.

## 4. Natives

The game's own script functions. ROME VI's classes cover what the server keeps and decides; natives
are everything else the game can do, called by the game's names.

### 4.1 The form

```lua
Native.<Domain>.<NAME>(arguments)                  -- in an in-game function: runs in that game, now
player.Native.<Domain>.<NAME>(arguments)           -- on the server: runs in that player's game
player.Native.Await.<Domain>.<NAME>(arguments)     -- on the server: runs there and waits for the result
```

One native has one name and one domain. There is no other way to call one: no global per native,
no second spelling, no call by hash, no function that takes the name as a string.

### 4.2 Domains

A domain is one of the game's namespaces, written with its first letter in upper case and the rest
in lower case. There are 58, with the number of natives in each:

`Aicoverpoint` (1), `Aitransport` (15), `Animscene` (4), `Animscript` (22), `Attribute` (3), `Audio` (307), `Builtin` (2), `Cam` (137), `Camera` (46), `Clock` (41), `Collectable` (43), `Databinding` (20), `Datafile` (17), `Debug` (11), `Decorator` (17), `Dlc` (2), `Entity` (407), `Event` (35), `Fire` (18), `Flock` (4), `Graphics` (256), `Hud` (191), `Ik` (4), `Interior` (29), `Inventory` (98), `Itemdatabase` (81), `Itemset` (7), `Law` (115), `Localization` (1), `Map` (45), `Misc` (714), `Mobile` (22), `Network` (101), `Object` (182), `Pad` (23), `Path` (29), `Pathfind` (70), `Ped` (919), `Perschar` (63), `Physics` (28), `Player` (616), `Population` (40), `Propset` (7), `Script` (262), `Shapetest` (13), `Stats` (99), `Streaming` (130), `System` (4), `Task` (533), `Txd` (10), `Uiapps` (9), `Uievents` (18), `Uilog` (6), `Unlock` (7), `Vehicle` (729), `Volume` (40), `Water` (11), `Weapon` (165)

`Native.Ped` (the game's functions about peds) and `Ped` (ROME VI's class of shared peds) are
different things; `Native.` in front always tells them apart.

### 4.3 Names

- The name is the one name the natives table (`crates/romevi-natives/data/natives.tsv`) gives the
  native, exactly: upper case, underscores. `Native.Ped.SET_PED_ARMOUR`.
- A name that starts with `_` is one ROME VI proposes for a native whose real name is not proven
  yet (4,926 of them today). The underscore is part of the name. When a name is proven, the table
  changes, the old name stops working, and the release notes list it; the old name stays findable
  in search.
- A native's older names (aliases) are for search only. They cannot be called.
- A native without a name cannot be called (11 today), and neither can three others: the two that
  crash the game on purpose, and `_REMOVE_CONFLICTING_OUTFIT_COLLECTION_ITEMS`, which takes a
  script array a script cannot give.
- A name that is built at run time is indexed: `Native.Ped[name](...)`.
- A wrong name is an error that helps: `Native.Ped has no SET_PED_ARMOR. Did you mean
  SET_PED_ARMOUR?`, or `GET_ENTITY_COORDS is in Native.Entity`.
- Each native's reference entry says how sure its name and signature are (`traced`,
  `verified-high`, `corroborated`...), as today. 820 are fully documented; the rest have their
  signature only.

### 4.4 Arguments and results

By the type the table gives each parameter:

| The native's type | Give it | It returns |
| --- | --- | --- |
| `int`, `float` | A number. | A number. |
| `BOOL` | A boolean. | A boolean. |
| `Hash`, `Hash32` | The 32-bit hash, or the name (hashed as `Hash.Of`). | The hash. |
| `Hash64` named `modelKey` | The model's 64-bit key, or its name (as `Hash.Model`). | The key. |
| Any other `Hash64` | The 64-bit number. | The number. |
| `const char*` | A string. | A string. |
| `Vector3` | A `Vector3` (three numbers in a row are accepted too). | A `Vector3`. |
| `Entity`, `Ped`, `Vehicle`, `Object`, `Pickup` | A handle of that game, or an API object: a `Player`, `Ped`, `Vehicle`, `Object` or `Pickup`. | A handle of that game. |
| `Cam`, `Blip`, `Volume`, `Prompt`, `Interior`, `ScrHandle` and the game's other handles | What an earlier native returned. | The handle. |
| `Any` | A number, a boolean or a handle. | A number. |
| A pointer (`int*`, `Vector3*`, `Any*`...) | `Native.Out(kind)`, a `Native.Struct`, or a handle where the native takes a GUID's address (`InventoryGuid*`). | What the native wrote, after its own result; a struct is updated in place and returned in its parameter's place. |
| `void` | | Nothing. |

**Handles.** What a native returns for an entity is that game's own handle for it: an opaque value
that means something only in that one player's game, and only while the entity lives. It can be
given back to natives of the same game. It is not an API object, it is not an id, and it is not
valid in another player's game.

**API objects as arguments.** A `Vehicle`, `Ped`, `Object` or `Pickup` given to a native arrives as
that game's entity for the shared one. A `Player` arrives as that player's ped in the target game:
their own ped in their own game, the ped the game shows for them in someone else's. **New** for
players. If the game does not have the thing (out of range, another bucket), the call is not made:
the sending form drops it with a line in the debug log, the awaiting form raises.

**`Native.Out(kind?)`** stands in for a parameter the native writes into. `kind` is `'int'` (the
default), `'float'`, `'bool'`, `'vector3'`, `'entity'`, `'guid'` (a handle, as `'entity'`), or a
number of 8-byte cells. What was written comes back after the native's own result, in the order
of the parameters.

**`Native.Struct(size, class?)`** is a struct a native reads or fills: `size` bytes (1 to 512)
with the game's 8-byte header at offset 0 and the fields from 8. `struct:Set(offset, kind,
value)` (returns the struct), `struct:Get(offset, kind)`, `struct.Size`; kinds `int`, `float`,
`bool`, `byte`, `hash`, `int64`, `vector3`, `entity`, `string`. `class` (a hash or a name) only
where the native switches on the class. The natives table gives each laid-out pointer parameter
its layout (placement 8 past a 16-byte boundary, how many bytes a resource may fill, pointer
fields that stay zero, the class the call makes or the classes it takes); both ends check a
struct against it. Packing and reading are the natives crate's (`romevi_natives::structs`),
reached through the primitive `structGet` and the wire builder, so both runtimes share them.
On the wire a struct is `{"struct": {"size", "class"?, "bytes"?, "set": [[offset, kind,
value]...]}}` and comes back as `{"struct": "<hex>"}`; an awaited call updates the Lua object.

**Handles on the wire.** Both runtimes send a handle as `{"handle": "<hex>"}`: for an entity
parameter it becomes the plain hex, for a GUID pointer `{"guid": "<hex>"}`; an API object for a
GUID pointer becomes `{"guid": {"entity"|"player": id}}`, resolved in the game. Protocol 25.

Arguments are checked against the native's signature before anything is sent: a wrong count or
type is a mistake and raises at once, on the server too.

### 4.5 From the server

A native runs in one player's game, so on the server it hangs off the player.

| Form | What it does | Returns |
| --- | --- | --- |
| `player.Native.Ped.NAME(...)` | Sends the call and goes on. Calls to one player arrive in the order they were made. Works anywhere, without a thread. | Nothing. |
| `player.Native.Await.Ped.NAME(...)` | Sends the call and waits, in this thread, for the game's answer. | The native's result, then what its `Native.Out` arguments got. |

```lua
player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
local health = player.Native.Await.Entity.GET_ENTITY_HEALTH(player)
```

- The awaiting form raises when the game does not answer within 10 seconds or the native failed
  there. If the player left, the waiting thread ends quietly (1.8).
- A resource has at most 512 calls waiting for an answer and 1024 queued; one more raises.
- There is no call for everyone. Loop: `for _, player in ipairs(Player.All()) do ... end`.
- On the server the global `Native` has only `Native.Out` and `Native.Struct`. `Native.Ped.NAME(...)` there is an error
  that says what to write: `natives run in a player's game: use player.Native.Ped.NAME(...), or
  call it inside an in-game function`.
- Two forms and not one because they cost differently and fail differently, and because a call
  that returned a promise would be true in every `if`.

**Use the class when there is one.** A native changes one game. What the server keeps (health,
armour, weapons, positions, seats, buckets, doors) is changed with the class's methods, so the
server knows and every game agrees. `player.Native.Ped.SET_PED_ARMOUR(player, 100)` shows armour in
one game until the server's own value replaces it; `player:SetArmour(100)` is the armour.

### 4.6 In a player's game

Inside an in-game function `Native.Ped.NAME(...)` calls the game directly, in the frame, and
returns the result. Nothing is sent and nothing waits. API objects that were passed as the
function's arguments have already arrived as handles (5.4). `Native.Out` works the same.

### 4.7 In the editor

`docs/api/lua/natives.lua` is generated from the natives table: one class per domain with every
native as a typed function, its parameters named and its result typed. A second, compact set of
the same functions without results types `player.Native`; `player.Native.Await` uses the first set.
Completion after `Native.Ped.` lists that domain only.

---

## 5. In-game functions

Code of a resource that runs in a player's game, frame by frame: a HUD, a marker, a key. The idea
and the limits are today's. The names inside are the new ones.

### 5.1 Defining and running

```lua
local showHealth = InGameFunction(function(colour)
    while true do
        local ped = Native.Player.PLAYER_PED_ID()
        Nui.Send({ health = Native.Entity.GET_ENTITY_HEALTH(ped), colour = colour })
        Thread.Wait(500)
    end
end)

Player.OnSpawned(function(player)
    showHealth:Run(player, 'green')
end)
```

- `InGameFunction(fn)` only while the resource loads, at the top of a server script, and only a
  function written in the resource's scripts: its text is what the game gets.
- The function cannot use a local variable of the server script. One that does is refused when the
  resource starts, naming the variable. Pass values as arguments.
- A resource defines at most 256, of 64 KiB each and 1 MiB together; it has at most 64 runs going
  in one game and 4096 in all.
- It runs as a thread in the game. A run that never calls `Thread.Wait` is stopped.

### 5.2 What a function sees

Inside an in-game function the globals are these, and nothing else:

| Name | What |
| --- | --- |
| `Native` | Every native, called directly (4.6), `Native.Out` and `Native.Struct`. |
| `Thread.Wait(ms?)` | Pauses the run; 0 waits one frame. |
| `Timer.Now()` | The game's timer, in milliseconds. |
| `Timer.ServerNow()` | The server's clock, as this game reckons it (3.23); nil before the first view. |
| `Key.IsDown(key)`, `Key.WasPressed(key)`, `Key.WasReleased(key)` | The keyboard and mouse (3.28). |
| `Nui.Send(data)`, `Nui.SetFocus(focus, cursor?)`, `Nui.OnCallback(name, fn)` | The resource's page in this game (3.26). |
| `Server.Report(data)`, `Server.OnMessage(fn)` | The way to and from the server (5.3). |
| `ScreenText.Set(name, text, options?)`, `ScreenText.Remove(name)`, `ScreenText.RemoveAll()`, `ScreenText.GetWidth(text, options?)` | The resource's texts on this screen, in the game's own fonts (3.47). |
| `Gfx.Create(file, options?)` | One of the resource's `gfx_movies` drawn over the game by the game's own UI player; driven with `Set`, `Get`, `Call` on paths under its root, never with script in the movie. |
| `MapProp.FindNear(position, radius, models)` | The map's own props of these models near a place, nearest first, at most once a frame. |
| `Drivetrain.Read(vehicle)` | A car's gear, next gear and gear count this frame, or nil; at most 8 vehicles a frame, a repeat answered from the first. |
| `Json`, `Hash`, `Vector2`, `Vector3`, `Vector4` | As on the server. |
| `Resource.Name` | The resource's name. |
| `print`, and Lua's own library | `print` writes to the player's debug log. |
| The resource's other in-game functions | By the global names that hold them in the server script: a plain function there, called in the same run. |
| Globals the resource's in-game functions set | Shared by its functions in that game. |

No `Player`, no entities, no hooks, no events, no files, no network, no storage: those are the
server's. The reference marks each entry with the side it exists on, and the editor shows only
this list inside an `InGameFunction`.

### 5.3 Talking to the server

| In the game | On the server | Meaning |
| --- | --- | --- |
| `Server.Report(data)` | `task:OnReport(fn)` | Sends the server a value, as JSON, up to 16 KiB. At most 30 a second in one game, all functions together: past that it returns `false` and the report is dropped. |
| `Server.OnMessage(fn)` | `task:Send(data)` | `fn(data)` gets what the server sends this run. |
| `return ...` | `task:Await()`, `task:Then(fn)` | What the function returns ends the task with those values. |
| An error | `task:Await()` raises | The task rejects with the message. |

### 5.4 Arguments and results

Arguments and results cross as JSON: tables, strings, numbers, booleans and vectors. Functions do
not cross.

An API object passed as an argument arrives as that game's handle for it, ready for natives: a
`Vehicle`, `Ped`, `Object` or `Pickup` as the game's entity, a `Player` as that player's ped there.
It arrives as nil when that game does not have it. **New.** Handles do not cross back: a handle in
a result or a report is an error, because it would mean nothing on the server.

The player's own ped needs no argument: `Native.Player.PLAYER_PED_ID()`.

### 5.5 ROME VI's own in-game functions

Three things every resource needs are built in, as methods and hooks on the server:

| Call | Returns | Meaning |
| --- | --- | --- |
| `player:Preload(what)` | `Task` | Loads in the player's game what is about to be used. `what = { models, animDicts, collision, timeout }`: lists of models and animation dictionaries (names or numbers), a position whose collision to load, and a timeout in milliseconds (10000 if left out). The task ends when all are loaded, and fails after the timeout, naming what did not load. |
| `player:DisableControls(controls, pad?)` | `Task` | Disables game controls every frame, by name or hash, until `task:Cancel()`. |
| `Key.OnPressed(key, fn)`, `Key.OnReleased(key, fn)` | `Handler` | Watches a key in every game and calls `fn(player)` on the server. |

The first two are per player. For everyone, call them in `Player.OnJoining` or loop over
`Player.All()`.

---

## 6. The manifest

A resource is a folder with a `manifest.toml`: TOML in the style of `server.toml`, read as data, so nothing
in it runs. A folder with only a `manifest.lua` (the manifest of servers up to build 14; build 15 still
read it) or a `manifest.pluto` does not start: the error names `manifest.toml`.

```toml
# manifest.toml
description = "A HUD that shows your health"
author = "Ana"
version = "1.0.0"

scripts = ["server.lua"]

ui_page = "ui/index.html"
files = [
    "ui/index.html",
    "ui/app.js",
]
```

| Key | Takes | Meaning |
| --- | --- | --- |
| `scripts` | A list of paths, `*` allowed | The resource's scripts (`.lua`), run on the server in this order when it starts. `require` finds these. |
| `files` | A list of paths, `*` allowed | Other files of the resource: its page's files, and what `Resource.LoadFile` reads. Page files are what players' games download. |
| `dependencies` | A list of resource names | Resources that must be running first. |
| `ui_page` | A path | The resource's page, shown in every player's game. |
| `ui_sites` | A list of `https://` hosts | The sites on the web the page may reach; none by default. |
| `compatible_mode` | `true` or `false` | Pluto's compatible mode: with `true`, `switch`, `continue`, `enum`, `new`, `class`, `parent` and `export` are plain names in every script and in-game function of the resource. `false` when absent. |
| `description` | Text | What it is, for people; the console's `resources` shows it. |
| `author` | Text | Who made it. |
| `version` | Text | Its version. |

**File names.** A file's name never changes how it is read; only `compatible_mode` does.

- Scripts and maps end in `.lua`. An entry that ends in `.pluto` is an error that says to rename the file; a
  `.pluto` file beside the `.lua` one that is used is named in a warning.
- `require(name)` takes a name that ends in `.lua` as written. Any other has its dots turned into `/` and is
  looked for as `<name>.lua`, among `scripts`.

Changes:

- `server_scripts` becomes `scripts`. There is one kind of script, so the key does not say which.
- `shared_scripts` is gone: there is nothing to share scripts with. List them first in `scripts`.
- `client_scripts` and `legacy_client_scripts` are gone with client scripts.
- Each key has one name. The singular spellings (`script`, `file`) went with `manifest.lua`: a list is a list,
  also with one entry.
- **Every other key is an error.** Today 33 keys of other platforms are read and ignored, some with
  a warning. Now a key that is not in the table above stops the resource from starting, and the
  error names the key and its line (`manifest.toml:2: unknown key 'game'`). For our own renamed key
  the error says so: `'server_scripts' is now 'scripts'`.
- A folder with another platform's manifest and none of ours is simply not a resource. The
  server no longer looks for other names and no longer suggests converting.

---

## 7. What is deleted

### 7.1 Client scripts, as a whole

ROME VI ran scripts of another platform inside players' games ("legacy client scripts"). All of it
goes: the scripts, their events, their download, their host.

| Where | What goes | What stays |
| --- | --- | --- |
| `crates/romevi-script/src/cfxlua.rs` | The source rewriting for another dialect of Lua. | Its Lua tokenizer (`tokens`, `Kind`), which `ingame/source.rs` uses: moved to `lex.rs`. |
| `crates/romevi-script/src/runtime.rs` | `Side::Client` and everything only it reaches. | `Side::Server`, and the in-game runner's own side. |
| `crates/romevi-script/src/surface.rs` | `legacy_client`. | The server and in-game probes, rewritten for classes. |
| `crates/romevi-script/src/natives.rs` | `install_client`: a global per native in two spellings. | The signature model and the `Native` tables. |
| `crates/romevi-script/src/manifest.rs` | `client_scripts`, `legacy_client_scripts`, the lists of ignored keys. | The eight keys of section 6. |
| `crates/romevi-client/src/ingame/scripts.rs` | The client-script half: `Scripts`, `Network`, `Host`. | `Functions`: running in-game functions. |
| `crates/romevi-client/src/ingame/mailbox.rs` | `Taker::Legacy`, `Frame.legacy`. | The rest. |
| `crates/romevi-client/src/settings.rs` | `ROMEVI_SCRIPTS`. | `ROMEVI_SCRIPT_PLUGIN`. |
| `crates/romevi-script-loader` | `host.rs`, `host/network.rs`, `host/runtime.rs`, `bin/romevi-script-player.rs`. | `lib.rs` (`Plugin`) and `functions.rs`. |
| `crates/romevi-script-plugin` | The client-script operations (start, stop, event, tick) and `Runtime::new(Side::Client)`. | The in-game operations (define, forget, run, send, cancel, frame, callback). The C ABI goes from 2 to 3; `include/romevi_script.h` follows. |
| `crates/romevi-session/src/resource` | `client.rs`, and `Cache`'s download of script bundles in `cache.rs`. | `CachedResource` and `version_hash`; the download of page files. |
| `crates/romevi-server/src/resources/host/` | Client events reaching resources through the `EVENT` frame; `romevi:command`; `warn_legacy`; the search for other manifest names. | `RESOURCES` and `UI` for pages; the answer to a spawn is the packet `spawned` (protocol 19, which took the `EVENT` frame away). |
| `crates/romevi-server/src/resources/catalog.rs` | Building script bundles for players; the "convert it" advice. | Page bundles. |
| `crates/romevi-nui/assets/bridge.js`, `src/web.rs`, `assets/jquery.js` | `GetParentResourceName`, `invokeNative`, the second callback address, the `nui://` addresses, the built-in jQuery. | The page's `Nui` object (3.26.1) and the callback transport. |

### 7.2 The old script API

Every global of section 2 that is not Lua's own: the 217 server names, the in-game globals, the
bare native globals, `source`, the `Citizen`, `exports`, `promise`, `json` and `MySQL` tables in
their old shapes, and the named events (`AddEventHandler('playerJoining', ...)`). The primitives
behind them stay; only their names and shapes go. The Lua files that built the old shapes
(`exports.lua`, `vectors.lua`, `promise.lua`, the in-game `builtins.lua`) are replaced by the new
class files.

### 7.3 Tools, files and words

| What | Action |
| --- | --- |
| `tools/convert-fivem.py`, `tools/test_convert_fivem.py` | Deleted. |
| `tools/skills/port-fivem-resource/` | **Kept** (owner's decision, 2026-12-14), rewritten to port a resource written for another platform to this API: it maps old calls to their new homes (section 2) and never suggests a compatibility layer. |
| `docs/api/lua/legacy.lua` (and its copy under `tools/vscode/data`) | Deleted; no longer generated. |
| `docs/PORTING.md`, `docs/site/developers/porting.md`, the "Moving over" section of `docs/site/_nav.yml` | **Kept** (owner's decision, 2026-12-14), rewritten for this API: how to port a resource written for another platform, with a table from its calls to their new homes. |
| `docs/HOSTING.md`, section "Legacy client scripts" | Deleted. |
| `.github/workflows/release.yml`, `scripts/Package-Server.ps1` | The lines that ship the converter (the porting skill still ships). |
| `tools/vscode` | The legacy environment in `luals/plugin.lua`, legacy data and tests, old snippets. |
| `README.md`, `tools/README.md`, `permissions.example.toml`, `docs/framework/*.md`, `docs/design/*.md` (not this file), every `*.api.toml` description, every code comment | Every mention of another platform reworded or removed. 109 tracked files have one today. |
| Example manifests | `fx_version`, `game` lines removed; `server_script` becomes `scripts`. |
| Portal (`romevi-portal`) | The MCP's porting prompt is kept and rewritten for this API; the `legacy` reference kind, search by another platform's spelling, and the same words in its pages. |

After this, a check fails the build when a tracked file contains the name of another platform
(section 8.5). This file is the one exception: it has to name what it deletes.

### 7.4 What each crate is for afterwards

As they stand after the refactor (`docs/design/ARCHITECTURE.md` has the crates each may use).

| Crate | Purpose |
| --- | --- |
| `romevi-abi` | The game runtime's contract with the client DLL. Unchanged. |
| `romevi-api` | The reference: reads every `*.api.toml`, the natives table and the typed lists of `romevi_server::reference` and `romevi_script::reference`, and generates the JSON, the editor's definitions and the checks. Rewritten for classes. |
| `romevi-client` | The in-game client: joins servers, applies the shared world and the server's orders, runs in-game functions and pages. Loses client scripts. |
| `romevi-game` | ROME VI's knowledge of the game: build, hooks, natives by index, memory layout. Unchanged in behaviour; its files are in folders. |
| `romevi-link` | The game's side of the protocol over QUIC: its connection, the push and files streams, the datagram lanes (motion and voice), `inspect`, the in-memory pipe for tests, the pages' file cache. |
| `romevi-natives` | The natives table (`data/natives.tsv`) and its signature model: search by name, the checks of a native's arguments and the layout of a call, the same on the server and in the game. |
| `romevi-nui` | Renders resources' pages for the game. Loses the compatibility layer, gains the page's `Nui` object. |
| `romevi-prompts` | The key prompts' icons (GPL). |
| `romevi-quic` | The QUIC transport under the server and `romevi-link`. |
| `romevi-script` | The sandboxed script runtime (Pluto) of the server's resources, the classes and groups of the API, and the in-game function runner's language side. |
| `romevi-script-loader` | Loads the script runtime DLL into the client, for in-game functions only. |
| `romevi-script-plugin` | The script runtime DLL (`romevi-lua.dll`) that runs in-game functions in a player's game. |
| `romevi-server` | The dedicated server and every rule it decides; the world side of the classes (`Player`, `Vehicle`, `Bucket`...). |
| `romevi-session` | The protocol as plain types and codecs, protocol 20: the packets, the typed orders from the server to a game (`romevi_session::Order`), the state views, the pages' index. No sockets, threads or statics. |
| `romevi-voice` | Voice in the game: the microphone, Opus, and the mixer; its frames travel on the session's `VOICE` datagram lane (protocol 20). |

---

## 8. The reference

One source for everything a script can name. Each class is described beside the code that
implements it, in a `*.api.toml` file, as functions are today. `crates/romevi-api` reads them all
and generates everything else. Unknown fields are refused, as today.

Where they are: the classes and groups in `crates/romevi-script/src/api/<class>.api.toml`, beside
`<class>.lua` and `<class>.examples.toml` (one stem a class, also used by
`romevi-script/src/classes/<class>.rs` and `romevi-server/src/resources/api/<class>.rs`); Lua's
own globals in `romevi-script/src/globals.api.toml`; ACEs and principals in `ace.api.toml`; the
manifest's keys in `manifest.api.toml`; the page's object in `romevi-script/src/ingame/nui.api.toml`;
server.toml's keys and the console's commands in `romevi-server/src/config.api.toml`. There is no
`events.api.toml` any more: since protocol 19 the reference has no events (`schema_version` 3).
What resources hear is described in the hooks, what a hook hands over in a `[[shape]]`; the prose
that only the events' file had (a vehicle proposed or being entered, a hit's `bone`, a death's
`killer`) moved into those hooks and shapes.

### 8.1 The format

```toml
[[class]]
name = "Player"
kind = "class"                      # "class", "group" or "value" (vectors)
sides = ["server"]                  # "server", "ingame"
summary = "A player connected to the server."
description = """Longer text, in Markdown."""

[[class.property]]
name = "Name"
type = "string"
summary = "Their name."

[[class.function]]                  # called with a dot: Player.Get(id)
name = "Get"
params = [{ name = "id", type = "integer", doc = "The player's id." }]
returns = [{ type = "Player?", doc = "Nil when there is none." }]
summary = "The player with this id."

[[class.method]]                    # called with a colon: player:SetHealth(health)
name = "SetHealth"
params = [{ name = "health", type = "number", doc = "In the game's units, at most their maximum." }]
returns = [{ type = "boolean" }, { type = "reason?" }]
reasons = ["gone", "dead", "not-spawned"]
summary = "Sets their health."

[[class.hook]]
name = "OnDamaged"
args = [{ name = "player", type = "Player" }, { name = "hit", type = "PlayerHit" }]
asks = false                        # true: returning false refuses
summary = "The server lowered a player's health."
```

A class that builds on another names it: `extends = "Entity"` on `Vehicle`, `Ped` and `Object`,
`extends = "Object"` on `Pickup`, `extends = "Promise"` on `Task`.

Further tables:

| Table | For |
| --- | --- |
| `[[extend]]` with `class = "Player"` | Adds members to a class from another file, so a member is described beside its code (`player:SetBucket` in `buckets.api.toml`). A member defined twice fails the build. |
| `[[shape]]` | A plain table with named fields: what a hook hands over (`PlayerHit`), an options table (`PreloadOptions`), the HTTP response. Fields have `name`, `type`, `optional`, `doc`. Used by name in `type`. |
| `[[reason]]` | The fixed reason words of 1.8, each with its meaning. |
| `[[global]]` | Lua's own names whose behaviour ROME VI defines: `print`, `require`. |
| `[[page]]` | The members of the page's JavaScript object (3.26.1). |
| `[[manifest]]`, `[[setting]]`, `[[command]]`, `[[directive]]`, `[[principal]]` | As today. |

Members that differ by side (`Nui.Send(player, data)` on the server, `Nui.Send(data)` in a game)
are two entries with `side = "server"` and `side = "ingame"`.

A class that can be called (`Vector3(1, 2, 3)`) has a `call` table: `call = { summary = "...",
params = [...], returns = [...] }`, whose id is the class's own. A value type lists its operators:
`operators = [{ op = "add", with = "Vector3", returns = "Vector3" }, { op = "unm", returns =
"Vector3" }]` (`op` is a Lua metamethod's name without `__`). A hook that takes parameters before
its handler (`Nui.OnCallback(name, fn)`) lists them under `params`, and the handler's under
`args`.

While the old API exists (phases 1 to 5), its globals stay `[[function]]` and its types of value
are `[[old_class]]` (`ref:old_class/Task`), so that `[[class]]` holds only the new API.

Every entry can carry `since`, `see` (ids), and `waits = true` (it needs a thread).
`[[function]]` is gone: nothing lives outside a class.

Ids, used by `see`, the documentation, the MCP and the examples:

| Id | Example |
| --- | --- |
| `ref:class/<Name>` | `ref:class/Player` |
| `ref:function/<Class>.<Name>` | `ref:function/Player.Get` |
| `ref:method/<Class>:<Name>` | `ref:method/Player:SetHealth` |
| `ref:property/<Class>.<Name>` | `ref:property/Player.Name` |
| `ref:hook/<Class>.<Name>` | `ref:hook/Player.OnDamaged` |
| `ref:shape/<Name>`, `ref:reason/<word>`, `ref:page/<name>`, `ref:global/<name>` | `ref:shape/PlayerHit`, `ref:global/print` |
| `ref:native/<NAME>` | `ref:native/SET_PED_ARMOUR` |
| `ref:manifest/<key>`, `ref:setting/<name>`, `ref:command/<name>`, `ref:ace/<object>`, `ref:principal/<name>` | As today. |

A side-specific entry adds `@ingame`: `ref:function/Nui.Send@ingame`.

### 8.2 Examples

Examples stay in `*.examples.toml` files beside the reference, keyed by id. Each has a `title`, the
`lua`, and for a page example a `page` with the JavaScript. Section 10 is the brief for writing
them.

### 8.3 In the runtime

The classes are built by Lua files that ship inside the runtime (`api/*.lua` for the server, one
file for the in-game side), over primitives that Rust registers in a table those files alone can
reach. Each class is declared through one helper that records its functions, methods, properties
and hooks. That record is the runtime's own list of the API, and the surface probe
(`crates/romevi-script/src/surface.rs`, which `romevi-api` reads through
`romevi_script::reference`) reads it, together with every global name.

#### 8.3.1 Adding a class (for the streams of phase 3)

Built in phase 2. The code comments of `crates/romevi-script/src/api/class.lua` and
`crates/romevi-script/src/classes/` say the same at more length.

**Files.** A class is a Lua file in `crates/romevi-script/src/api/` with its reference beside it:
`player.lua` and `player.api.toml`. `build.rs` picks up every `*.lua` there (`class.lua` first,
the rest in name order); nothing else is registered. Members of a class declared in another file
go in that file's own pair with `api.Extend` and `[[extend]]`. Each file is a chunk called with
`(api, P)`: `api` is the helper, `P` the primitives. Scripts can reach neither.

**Primitives.** What a class needs from Rust is a function in `P`. The core ones are registered in
`classes/install.rs` and `classes/exports.rs`; the server adds its own in the initializer it gives
`Runtime::configure`, through `romevi_script::primitives(lua)`, which runs before the class files.
A class file that needs a primitive only the server has checks for it at call time, so the
runtime's own tests (no server) still start.

**The helper.**

```lua
local api, P = ...
local Player = api.Class('Player', { var = 'player' })   -- api.Group(name), api.Value(name)
-- options: extends = 'Entity'; var = the word used in errors ("call it on a player, with a
-- colon: player:Spawn(...)"); noun, when the article's word differs from var.

Player:Function('Get', function(id) ... end)             -- Player.Get(id)
Player:Method('Spawn', function(self, position) ... end) -- player:Spawn(position)
Player:Property('Name', function(self) return api.Data(self).name end)
Player:Hook('OnDied', { asks = false, from = function(id, death)
    return Player.Public.Get(id), death                  -- what Rust passed -> the handler's args
end })
Player:ToString(function(self) return ('Player %d (%s)'):format(...) end)
Player:Transfer(function(player) return api.Data(player).id end,      -- crossing to another
    function(id) return api.Public('Player').Get(id) end)             -- resource: by its id
api.Public('Player')                                     -- the global table scripts call
```

- Objects: `C:New(state)` makes one with its private table (`api.Data(obj)`); `C:Cached(key,
  make)` gives the one object per thing (1.6); `C:Forget(key)` when the thing is gone, so it
  comes back as a new object. `api.Is(value, 'Player')` follows `extends`.
- Objects and classes are closed, dot and colon are checked, and properties are read-only: the
  helper gives the errors of 1.3 and 1.4 with the closest name.
- Errors: `api.Fail(message, ...)` raises at the script's own line. `api.Arg(where, index, value,
  'integer')` checks an argument (a Lua type, `integer`, a class name, `?` for optional) and
  returns it; `api.AsVector(3, where, index, value)` also takes a table with `x`, `y`, `z`.
- Waiting: `api.Wait(ms, where)`, `api.CanWait()`. Promises for other files: `api.NewPromise()`,
  `api.Resolve(p, ...)`, `api.Reject(p, reason)`, `api.Follow(p, onResolved, onRejected)`;
  `Task` (`extends = 'Promise'`) makes its objects with `api.PromiseState()` in their state.
- `api.Player(id)`: the `Player` for an id, nil until 3a sets it; `Command.Register` uses it for
  the player who ran a command and for `'player'` parameters (an integer id until then).
- `api.ToJson[ClassName] = function(obj) return plain end` makes a value class encodable.

**Hooks.** `C:Hook(name, options)` makes `C.<name>(fn)`, which returns a `Handler`. The hook's id
is `'<Class>.<Name>'`. Options: `asks` (a handler returning `false` refuses), `from` (turns what
Rust passed into the handler's arguments, once per resource; returning nothing skips the
resource), `key` (for a hook with parameters before the handler: the handler is kept under
`'<Class>.<Name> <key>'`), `single` (a handler still waiting is not started again), `nowait`.
Rust fires a hook with `runtime.fire(id, &[json args])`, which returns false when a handler of a
hook that asks refused, and asks first with `runtime.listens_to(id)` when the arguments are costly
to make. Every handler runs as a thread; errors are logged with the resource, the hook and the
traceback. A resource's own events are hooks with the id `'event <name>'`.

**The reference.** Every class, member and hook the record has must have its entry, on the same
side, and the other way round; `cargo run -p romevi-api -- --check` names what is missing and
where to add it. Types are LuaLS types made of the basic types, classes and shapes; a
`'player'`-style word list is a union of quoted strings. No description names a file of the
repository (section 9).

**Tests.** Lua-level tests start real resources in a `Runtime` and tick it by hand
(`crates/romevi-script/tests/api.rs`).

#### 8.3.2 Readings taken in phase 2

Where this document left a choice open, phase 2 took these, and phase 3 keeps them:

- A script's top level that waits goes on from the next tick, and the resource's next script
  starts at once. The old `Wait` at the top level stays an error until phase 6.
- `timer:Cancel()` does not stop a call that is already running; it ends normally.
- `promise:Await()` raises the rejection reason as it is (`error(reason, 0)`), without a position.
- `Promise.All` lists each promise's first value; the values of `promise:Resolve(a, b)` are all
  kept for `Then` and `Await`.
- `promise:Then`'s functions run when the promise settles, in the code that settled it, so they
  should not wait.
- `Event.Emit` delivers at the next server tick, not at once.
- An export or event value that cannot cross (a `Timer`, a `Handler`, a coroutine) raises in the
  sending script. A function crossing to another resource can be called back, but cannot wait.
- `Command.Run` returns true once the line is queued; the server checks the resource's ACEs when
  it runs it.
- `Vector3` has `ToVector2`; `Vector4` has `ToVector2` and `ToVector3`.
- `Server.GetSetting` reads `set` variables; the shared world's own settings come with 3a or 4
  (taken there, below).
- `Command.OnReply` needs the server's chat path and comes with stream 3a (taken there, below).
- A class's reference lives beside its Lua file (`src/api/<name>.api.toml`) rather than in
  `runtime.api.toml` and `api.api.toml`, so that the streams of phase 3 never edit the same file.

Stream 3a (`Player`, `Fight`, `World`, `Streets`) took these, and phase 4 the player's spawn
state, team and kit:

- One `Player` object per server id. Ids are never reused while the server runs, so a game that
  reconnects keeps its object: `Player.OnLeft` hears `'reconnected'`, then `Player.OnJoining`
  the same object. `Name` and `Account` are read once, when the object is made.
- `player.Account` is `'account:<id>'`, as the first identifier; nil only on a server that lets
  players in without the portal. `Player.GetByAccount` takes it with or without `account:`.
- `Player.OnLeft`'s reason is `'kicked'` when a resource (`player:Kick`) or the server (`kick`,
  a ban) removed the player, `'reconnected'` when their game came back, otherwise
  `'disconnected'`.
- The members of `Player` that belong to other streams are added there with `api.Extend`:
  `GetVehicle`, `GetSeat`, `PutInVehicle` and `LeaveVehicle` (3b), `GetProfile` (3d),
  `Native` (3e), `Preload` and `DisableControls` (3f). `GetBucket` and `SetBucket` are declared
  in `player.lua` and use what 3c provides (`api.Bucket`, `api.AsBucket`, `P.playerBucket`,
  `P.setPlayerBucket`); without it they raise.
- `api.Player(id)` gives the connected player of an id, or nil. `api.Entity(id)`, which 3b sets,
  turns an entity id into its object; until then a ped that hurt a player, or a vehicle that
  exploded, arrives as nil. Fields that hold a `Ped` or `Vehicle` are typed `any` until those
  classes exist.
- `player:Spawn` takes degrees (a `Vector4`'s `w`, or `heading`); the wire takes radians.
- `player:IsSpawned` is true from the game's confirmation until a despawn, a new spawn order (at
  once, when it is ordered), the game reconnecting, or the player leaving. A dead player is still
  spawned.
- `player:GetTeam` reads what the server keeps: `player:SetTeam` and the old `SetPlayerTeam` both
  change it; the teams a resource set go when it stops.
- A player's kit is the server's: one weapon (`GiveWeapon` replaces it) and armour 0 to 100, as a
  whole number. Both are ordered to the game at once and again at every spawn it confirms. A
  death takes the armour (0 until set again); the weapon stays until `RemoveWeapon` or the
  player leaves. The weapon's attachments (at most 40, each once) are kept with it and sent to
  every game (`weaponAttachments`), which puts them on that player's weapon in hand and back
  whenever one is missing. `RemoveWeapon` orders the game to take it out of the inventory
  (`takeWeapon`), or the weapon it names, which need not be the server's; peds the same.
- `player:SetHealth` answers `'not-spawned'` before the game confirmed a spawn, `'dead'` for a
  dead player and `'gone'` when the server's world does not know the player.
- `World.RemoveNoBlastZone` returns whether this resource added that
  zone with the new call; the removal is sent either way, so a zone added with the old global
  goes too.
- `Server.GetSetting` gives the shared world's settings as the server uses them (`server.toml`,
  else the server's default), `sv_maxclients` as the slots now and `sv_hostname` as the name
  players see.
- `Streets.SetModelAllowed` takes a model's name or its 64-bit key. `Streets.OnProposed` is asked
  only while a handler is registered, as the old event; one `false` keeps the proposal out, and
  a handler that waits before answering has allowed it.
- `Command.OnReply` hears every reply to a player: the server's own and those of commands.

Stream 3c (`Bucket`, `Storage`, `Database`) took these:

- `Bucket.Get(n)` gives the same object for a number always, before the bucket opens and after it
  closed: a bucket is its number, so closing forgets nothing of the object.
- `Bucket.All()` lists bucket 0 too, first, then the others by number.
- The setters (`SetPopulationEnabled`, `SetEntityLockdown`, `SetWeather`, `SetTime`,
  `SetTimeFrozen`, and `SetTimeSpeed` since protocol 26) return `true`; there is nothing that can
  be gone. Since protocol 26 the sky's setters work on bucket 0 when the owner turns
  `resources_set_weather_time` on, and raise the server's refusal, which names the setting, when
  it is off. `bucket:Close()` returns
  whether the bucket was open.
- `bucket:GetWeather()` is nil while the game chooses its own weather (a world with no weather
  set). A weather hash is taken signed or unsigned and given unsigned, as `Hash.Of` gives it.
- `bucket:GetPlayers()` gives `api.Player(id)`, and the id until stream 3a sets `api.Player`; its
  reference type is `any[]` until `Player` exists, when 3a makes it `Player[]`.
- `player:GetBucket`/`SetBucket` and `entity:GetBucket`/`SetBucket` are declared by the `Player`
  and `Entity` classes (3a, 3b) in their own files, not with `[[extend]]` in `bucket.api.toml`:
  extending a class that is not declared yet fails the build. `bucket.lua` gives them
  `api.Bucket(n)`, `api.AsBucket(where, index, value)` (a `bucket` argument as its number) and the
  primitives `P.playerBucket(id)`, `P.setPlayerBucket(id, n)`, `P.entityBucket(id)` and
  `P.setEntityBucket(id, n)` (which returns `false, 'gone'` for no such entity).
- `Bucket.OnClosed` is fired by the resource worker when the server's bucket-closed event reaches
  the resources, after the old event's handlers.
- `Database` lets its thread wait, as 3.19 says: there is no promise form.
- `Database` takes a `params` list with holes as `NULL` (the highest index counts, or `n` as
  `table.pack` sets it) and booleans as 1 and 0; without an `n`, every `?` past the last value is
  `NULL`; a key that is not a positive integer (or `n`) raises. `Database.Scalar` of a statement with no
  columns is nil; `Database.Query` of one is an empty list. A transaction's statements share one
  statement's time.
- `Storage` keeps its values in the same table as the old key-value calls, so a value saved
  before the port is still there: one that is not JSON reads as its text. A key is 1 to 128 bytes.

Stream 3d (web, pages, presence, profiles) took these:

- An argument that takes a player takes a `Player` or a player's id (a whole number of 1 or
  more), and reads the id with `player.Id`.
- `Http`: an address that is not `http://` or `https://`, a method that is not one word, a
  header HTTP cannot carry, or one request past the limits is an error in the script. Everything
  that happens after sending (no such host, refused, timed out, too large, too many redirects) is
  a response with `status` 0 and `error`. An answer with an empty body has `body = ''`.
- `Http.Request` sends a table body as JSON too, as `Http.Post` does. A `Content-Type` the
  headers name, in any case, is kept.
- `Nui.Send`, `Nui.SetFocus`, `Discord.SetPresence` and `Discord.ClearPresence` return false
  when the player is not in the server's world. `Nui.SendAll` sends to every player's page.
- `Nui.OnCallback` names are 1 to 64 letters, digits, `_`, `-`, `.`, `:` or `/` (they are a path
  of the page's address). With two handlers of one name in a resource, the first to finish
  answers. A handler that fails, or whose answer is not JSON, answers the page with a failure and
  is logged. A name with a `Nui.OnCallback` handler is answered by it, before an old
  `RegisterNUICallback` of the same name.
- The page's `Nui` is a frozen object on `window`, itself writable and configurable so that a page
  with a `Nui` of its own still loads. `Nui.call` rejects with an `Error` whose `status` is the
  answer's HTTP status (404: no such callback, 500: its handler failed). `Nui.onMessage` takes
  any number of handlers; the holder's own messages never reach them.
- `Discord`: a field left out or `''` is not set; a key the presence does not have is an error
  naming the closest; a value that breaks Discord's limits is an error naming the field.
- `player:GetProfile` also takes one field name as a string. Its promise rejects only when the
  portal gives no answer to the server's question (the network, or an outage), with the server's
  text (`the portal is unreachable: ...`). No license, no account, a refusal by the portal or a
  poll that never settles is every field refused, as before; the old `GetPlayerProfile` gets
  every field refused in all of these.
- `Nui` in an in-game function (`Nui.Send(data)`, `Nui.SetFocus(focus, cursor?)`,
  `Nui.OnCallback(name, fn)`) is stream 3f's, in the in-game files; stream 3d's `Nui` is the
  server's. 3f adds `"ingame"` to the class's sides and its members with `side = "ingame"`.

Stream 3b (entities) took these:

- The entity classes are built over `P.entities`, which the server adds
  (`romevi-server/src/resources/api/entity.rs` and the class's own file beside it); their hooks are
  fired from what the server hands the resources (an entity created, a ped damaged...), read
  into a notice by `resources/hooks.rs`, so the server's word and the hooks always agree. Each
  entity in a hook's
  arguments is a reference `{ id, kind, model }`, so `Entity.OnRemoved` (and any hook about an
  entity already gone) still gives an object whose properties read.
- A door is not an entity of the API: `Entity.Get`, `Entity.All`, `Object.All` and the entity
  hooks leave doors out. A door's server-side name is a hash of `door:<resource>:<name>`, so two
  resources' doors of one name are two doors. `Door.Add` again moves the door and unlocks it.
- An id the server has given again to another entity is a new object; an object is checked
  against the server's kind and model on every call.
- Out of range is a mistake and raises: a vehicle's engine health -4000 to 1000, its body health
  0 to 1000, a ped's health 0 to 1000 (at most its maximum, as before), maximum health 1 to 1000,
  armour 0 to 100, a seat -1 to 15, a speed 0 to 65, a follow distance 0 to 300, a pickup's
  `respawnMs` 0 to a day. A pickup with `respawnMs` 0 leaves the world when taken.
- `ped:SetHealth` on a dead ped is `false, 'dead'`; so is every order. `ped:LeaveVehicle()` when
  it sits in none is `false` with no reason (as `player:LeaveVehicle`).
- `ped:GetTask()` is nil before the ped's first order. `ped:ClearTask()` is `StandStill`.
- `ped:SetGroup('NAME')` makes the group when there is none. `RelationshipGroup.Get` by name
  finds a group only once a resource made it; `PLAYER` is always there; by hash it always gives
  one (the game's own, named `''`, when no resource made it). `group:ClearFeeling` returns
  whether a feeling was set. There is no method that reads the group of one of the game's own
  peds: an in-game function reads it (`GET_PED_RELATIONSHIP_GROUP_HASH`).
- `entity:GetBucket()` returns `api.Bucket(n)` once the `Bucket` class sets it (a number until
  then); `entity:SetBucket` takes what `api.AsBucket` takes.
- Until the `Player` class sets `api.Player`, a player in an entity hook or result is a stand-in
  with only `Id`. Where the reference would say `Player` (or `Bucket`), it says `any` and names
  the class in the text, because the reference check knows no class another stream declares.

Tying streams 3a to 3d together took these (they replace what the streams above say would hold
"until" another stream's class was there):

- The class files load in name order (`bucket`, `command`, `entity`, ..., `player`, `profile`,
  ...); a file uses another's helpers only when called, never while it loads, so the order does not
  matter. `api.Player` is `player.lua`'s; `command.lua` keeps a default only for that window.
- A player anywhere in the API is `api.Player(id)`: the connected `Player` of an id, or nil. The
  entity classes' stand-in and `api.PlayerOf` are gone, so a player who left is nil in an entity
  hook or result (`entity:GetCreator()`, `vehicle:GetOccupant()`, `Vehicle.OnEntered`...).
- `api.Entity(id)` is `entity.lua`'s `api.EntityOf(id)`, and nil in a runtime without the
  server's entities: a ped that hurt or killed a player arrives in `Player.OnDamaged` and
  `Player.OnDied` as its `Ped`, an exploding or burning vehicle in `World.OnExplosion` and
  `World.OnFire` as its `Vehicle`.
- 3b's `api.PlayerId(where, index, value)` took 3a's name `api.PlayerId(value)` and was never
  called: it is gone. `api.TargetId` reads a `Player` with `api.Is`.
- `bucket:GetPlayers()` lists `Player` objects only: a game in the bucket that the resources have
  not been told of yet (still joining) is left out. The resources are told who is here at every
  turn of the resource worker, and a resource that starts sees them from its first line (phase 5,
  part B, below).
- `entity:GetBucket`/`SetBucket` keep 3b's own primitives (`P.entities.bucket`, `setBucket`):
  they call the same server functions as 3c's `P.entityBucket`/`P.setEntityBucket`, which stay for
  the old globals' file and any later class. `player:GetBucket`/`SetBucket` use 3c's.
- The reference says `Player`, `Ped`, `Vehicle` and `Bucket` where the streams wrote `any`.
- Every name on `P` belongs to one part: the core, a stream's file, or a server initializer
  (`Runtime::configure`, `also_configure`). In debug builds, and so in every test, a part that
  replaces another part's name fails the resource's start naming both (`classes::part`).

Stream 3e (natives) took these:

- **Arguments, shared by natives and in-game functions.** A `Player` crosses as
  `{"player": id}` (a native's argument) or `{"romevi:player": id}` (an in-game function's, at
  any depth); a `Vehicle`, `Ped`, `Object` or `Pickup` (anything built on `Entity`, read through
  its public `Id`) as `{"entity": id}` or `{"romevi:entity": id}`; a `Vector3` or `Vector4` as
  `{x, y, z}`; `Native.Out(kind)` as `{"out": kind}`; a handle as its 32 hex digits (in-game
  argument: `{"romevi:handle": hex}`), and only to the game it came from. Any other API object
  raises. A script's own table that uses a `romevi:` key raises. The game turns a player into
  `PLAYER_PED_ID` in their own game and the ped it shows for them in another; a native naming one
  the game lacks is not made (the sending form logs it in the game's debug log, the awaiting form
  raises), an in-game argument arrives as nil.
- A handle is an opaque table, one per entity and game (per player and guid on the server), so
  that `==` and table keys work. A native's string results are always entity guids (the table's
  `const char*` results come back as booleans), so every string result is a handle.
- The scripting API needs every argument: `prepare_exact` refuses a short call, where the old
  `InvokeNative` fills the rest with nothing.
- Only the native's exact current name in its own domain is callable. The error names the
  closest name in the domain, the domain the native is in, or its current name when an older
  name or the other spelling was used.
- The awaiting form's thread ends quietly when the player leaves: the error it raises starts with
  a marker (`api.Quiet`) that the runtime logs as one debug line instead of an error. Wherever a
  thread raises it (a hook, a timer, a command), the same.
- `class.lua` has one option more, `missing = function(key, object)`, which a class may give for
  names it does not have: `Native.Ped` on the server raises through it.
- `player.Native`'s type in the reference is `romevi.native.Player`, a name that the generated
  `natives.lua` declares (the checker accepts names that start with `romevi.native.`). The
  natives' parameters take `romevi.native.Entity` (a handle, a `Player`, `Ped`, `Vehicle`,
  `Object` or `Pickup`), so the editor needs the classes of stream 3b for those names.
- Until stream 3a's `Player` arrives, `api/player.lua` is a stand-in with `Player.Get` and
  `player.Id` only (a player is there while their game is ready for in-game functions). The
  merge takes 3a's files of the same names.

Stream 3f (in-game functions) took these:

- `InGameFunction` is a class global. The old `fn:run(player, ...)` still works on its objects
  (through `missing`) until the old API is deleted; the old prelude no longer defines the global
  when the class did, and names the new objects too.
- A run of `fn:Run` or `fn:RunForAll` has bit 62 set in its id. The game then hands the function
  the new API's values (`Vector3`, handles) and takes its results and reports the same way; the
  packets do not change. ROME VI's own functions (`player:Preload`, `player:DisableControls`, the
  key watchers) keep the old values, but their tasks are the new API's.
- Every run the new API started settles through its `Task`. A run for a player who is not in the
  server, a player who leaves, and a resource that stops reject the task, and a thread awaiting
  it ends quietly (`task:Await` raises the quiet marker; `task:Then`'s second function gets the
  reason). A failure in the game rejects it with the game's message and is also on the console.
- `task:OnReport` and `group:OnReport` handlers run as threads that may wait. A run's reports
  reach the server before its end: the game sends a run's reports ahead of its result in the
  same frame (the old API's runs gain this too).
- `task:Cancel()` and `group:Cancel()` return false when there was nothing to stop.
  `group:GetTask(player)` gives the same `Task` each time while the run goes on.
- `Key.OnPressed` and `Key.OnReleased` start one watcher per key and resource (ROME VI's
  `romevi:keys`, for everyone) at the first handler; it runs until the resource stops, even when
  every handler is removed.
- In a game the class helper runs `class.lua`, `handler.lua`, `hash.lua`, `json.lua`,
  `vectors.lua` and `ingame/api.lua`, and its record is the reference's `ingame` side. The old
  in-game globals stay beside them. `Timer` is a class there too, with only `Timer.Now` and `Timer.ServerNow`, so that
  both sides declare the same kind.
- In a game `Server.OnMessage(fn)` registers for the running function only; its handlers go when
  the run ends and cannot wait. `Nui.OnCallback(name, fn)`: the first handler's return value is
  the answer; it cannot wait. Both return a `Handler`.
- The in-game `Nui` is described in `ingame/nui.api.toml` as a class of the `ingame` side. When
  stream 3d's `Nui` arrives, that file becomes an `[[extend]]` of it, and 3d's class gains the
  `ingame` side.
- Outside their own files, streams 3e and 3f touched `romevi-client/src/ingame/scripts.rs` (an
  in-game run's API objects are found before the run starts), `classes.rs`, `class.lua`,
  `failure.rs`,
  `runtime.rs`, `surface.rs`, the phase-2 class files' tomls (their in-game members),
  `manifest.api.toml` (a link), and `romevi-api`'s `facts.rs`, `model.rs`, `classes.rs` and
  `luals.rs`.

Merging streams 3e and 3f with the others took these:

- `Player` is 3a's. `Player.Get(id)` and `api.Player(id)` find a player the resources were told
  of (listed), not one whose game is ready for in-game functions (`P.fnJoined`, 3e's stand-in).
  What a listed player's game that is not ready yet is sent waits for it (phase 5, part B,
  below).
  `player.Native` (`natives.lua`), `player:Preload` and `player:DisableControls`
  (`ingamefunction.lua`) attach with `api.Extend('Player')`, which works before `player.lua`
  loads.
- The entity classes are 3b's `Entity`, `Vehicle`, `Ped`, `Object` and `Pickup`, all built on
  `Entity`, so `api.Is(v, 'Entity')` takes each of them as a native's or a run's argument.
- There is one `Nui` in the reference: 3d's class has the sides `server` and `ingame`, its
  members are `side = "server"`, and `ingame/nui.api.toml` is an `[[extend]]` with the in-game
  members (`Send`, `SetFocus`, `OnCallback` there take no player).
- `Server.GetSetting` is `side = "server"` and describes the shared world's settings too.
- `P` of a player's game (`classes::install_game`, `ingame/game.rs`) is checked by part as the
  server's is. Some names are on both sides (`nuiSend`, `nuiFocus`, `keyCode`): they are separate
  tables in separate Lua states.

Phase 5, part B took these:

- `player:GetVehicle`, `GetSeat`, `PutInVehicle` and `LeaveVehicle` are declared in `player.lua`
  (no stream had built them). They read the server's own seats and give the orders the old
  `SetPedIntoVehicle` and `TaskLeaveVehicle` give, through `P.playerSeat`, `P.putPlayerIn` and
  `P.takePlayerOut` (`romevi-server`'s `resources/api/player.rs`, only with the server's world).
  Without them a player sits in nothing and seating one raises.
- `player:PutInVehicle` is the server's forced seat: no lock and no distance stop it, so it never
  answers `too-far` (3.1 listed it). Its reasons are `gone` (the player left, or the vehicle is
  gone), `not-spawned` (the player is listed but not in the server's world) and `bucket` (the
  vehicle is in another bucket). `player:LeaveVehicle` is `false` with no reason when they sit in
  none, as `ped:LeaveVehicle`.
- A resource's scripts see the connected players from their first line: the runtime keeps the
  list the server last gave it (`Runtime::set_players`) and hands it to each resource before its
  scripts run, so `Player.All`, `Player.Get` and `Player.Count` find them at the top level of a
  resource started, restarted or refreshed while they play.
- `Player.OnJoining` does not fire for players already connected when a resource starts, alone or
  by `refresh`: it is for a player who arrives. A script that wants those already here loops
  `Player.All()` at its top level. (The old `playerJoining` is still handed out again on
  `refresh`, as before, until phase 6 deletes it.)
- A player can be listed (a `Player` scripts find) while their game is not ready yet for natives
  and in-game functions (`P.fnJoined` false). A `Player` is "a player connected to the server"
  (3.1), and 4.5 says a native "works anywhere" and arrives in order, so the scripting API queues
  for such a player rather than refusing: `player.Native...` is sent at once and the server keeps
  it for the game (as before); `player.Native.Await...` waits for the answer, under its usual 10
  seconds; `fn:Run(player)` gives a pending `Task` whose run, and what `task:Send` hands it, the
  resource keeps until the game is ready (`Runtime::player_joined`), then sends after the
  definitions. `task:Cancel()` before then drops it. A player who leaves first takes it with
  them: the task rejects and a thread awaiting it ends quietly, as for any run. A player who is
  not listed is not in the server: `fn:Run` rejects at once, quietly, as before. The old
  `fn:run` keeps refusing a game that is not ready until phase 6.
- A `Command.Register` handler that raises the quiet marker before its first wait (awaiting a
  task of a player who already left) ends quietly too, as a handler that waited first does.
- The manifest reads `scripts` (`script`) beside the old keys: its files run first, then those of
  `server_scripts`, in the order written. `manifest.api.toml` describes it. Phase 6 removes
  `server_scripts` and gives its error (section 6).
- The five example resources are rewritten in the new API with `scripts` manifests, and their
  pages use the page's `Nui` object. Their behaviour is kept. Arena's spawn headings are written
  in degrees (`Vector4`'s fourth number), as `player:Spawn` takes them; valet's `/ghost` sends its
  native to every player's game through each `player.Native`, there being no "all games" target.
  `examples_tests.rs` starts all five at once with a server's world, runs a player through them
  and stops them without an error, and checks that no old name or manifest key is left in them.
- The example tests beside the host and the classes (`resources/host/*_tests.rs`,
  `resources/api/*/tests.rs`) that drove the old events by
  `runtime.lifecycle` now hand them over as the server does (`Host::lifecycle` for players,
  `EntityHooks` for entities), so the new hooks hear them. Phase 5, part A moves that file; the
  change is those three tests' event lines only.

Phase 6 took these:

- The wire (protocol 16): `FILES`, `FETCH` and `CHUNK` are gone; a page comes by `UI` and `BLOB`
  only, and a resource's version in `RESOURCES` is the hash of its page's line. `EVENT` takes only
  `romevi:spawned`. Every in-game run uses the API's values, so the task id's API bit (bit 62) and
  the old values' path are gone. `romevi:commandReply` no longer goes to games: a command's reply
  reaches only `Command.OnReply`. The phase-5 notes above that end "until phase 6" are done: the
  old `playerJoining` and `fn:run` are gone with the rest.
- The page's bridge is `Nui.call` alone; a callback nobody registered answers 404.
- In a game, an in-game function's name is found by scanning the globals with `P.fnHashOf`.
- `Runtime::new()` and `Runtime::start(bundle)` take no side and no game: every runtime is the
  server's.
- Manifests are strict (section 6): an error reads `manifest.toml:<line>: <message>`, a key that is
  no more says what to write instead, and a folder without a manifest is refused with "has no
  manifest.toml; every resource needs one, listing its scripts (scripts =
  ["server.lua"])". Only
  `files` is read as data. Wildcards in `scripts` are not supported (left for later).
- A command param may be `'integer'` (`ParamKind::Integer`) beside `'number'`.
- A bare `coroutine.yield` at a script's top level is an error, not a wait.
- The old server globals are gone from `romevi-server` too: KVP, MySQL and `GetGameMode`
  (`resources/api/storage.rs`, `api/database.rs`), and the vehicle, ped, object and bucket globals.
  `api/entity.rs` keeps
  the helpers the classes share.
- The reference: `[[function]]` and `[[old_class]]` are gone. `print` and `require` are
  `[[global]]`s (`crates/romevi-script/src/globals.api.toml`). Rule 1 is exact for each side:
  every global a resource finds is one of the API's own, a class the record has, a `[[global]]`
  of that side, or Lua's baseline; and every `[[global]]` exists on the sides it names. Events lose
  "cancellable" (a hook that returns false refuses); the events that stay (resource-audience) point
  at the hooks and methods in their `see`. `pascal_name` leaves the JSON; `schema_version` stays 2,
  as no reader of it shipped. `natives.lua` has only the domains, and each native's line starts
  with its name. `legacy.lua` is no more.
- The VS Code extension follows: no legacy environment, `scripts` manifests with the server's own
  words for old keys, natives as classes by domain in the LuaLS library, and a bare native name
  pointed at `Native.<Domain>` (in a game) or `player.Native.<Domain>` (on the server). Its native
  string features (`InvokeNative` completion and hints) are gone with `InvokeNative`.
- `tools/convert-fivem.py` and its tests are deleted, and no longer shipped. The porting guide and
  the `port-fivem-resource` skill stay.
- Promises are cheap: a class whose objects have methods only finds them in a table, a method
  checks its own class first, and `Promise` reads its state directly (`api.DataTable`). About
  1,700 promises made and resolved fit in one resume (500 did not).
- A rejection that nothing handles by the end of the tick (no `Then`, no `Await`, no promise built
  on it) is the resource's error, `<resource>/unhandled rejection: <reason>` with the traceback of
  where it was rejected (`P.traceback`: the script's frames only), at most eight a tick and then a
  count. A `Task`'s rejections never are: a failure in the game is on the console already, and the
  others were asked for (cancelled) or are quiet (left, stopped).
- `TriggerClientEvent` needs no replacement: `Nui.Send`/`Nui.SendAll` reach a page,
  `task:Send`/`group:Send` an in-game run, `fn:RunForAll` every game, and `player.Native` a game's
  natives.
- Left for later phases: `crates/romevi-natives/data/natives.examples.toml` (the natives'
  examples, which `natives.lua` and the JSON now show) is still written in the old API and needs
  rewriting in phase 7; events keep their `source` field and the `routingBucketClosed` name; 8.1
  wants `[[event]]` for internal events only; the docs (HOSTING.md, the site, READMEs, the
  extension's README and changelog) are phase 8's.

Phase 7's tooling (before the examples were written) took these:

- Every `*.api.toml` has its `*.examples.toml` beside it, and an entry's example goes in the one
  beside the file that describes it (`defined_in`): `ref:method/Player:GetProfile` in
  `profile.examples.toml`. The natives' examples are one file per domain in
  `crates/romevi-natives/data/natives/examples/` (`ped.toml`; a big domain is split, `ped-1.toml`
  to `ped-3.toml`), and a native's example is in a file of its own domain. The format stays
  `[["<id>"]]` with `title`, `lua` and, for a page, `page`.
- An example still to be written is `todo = true` with its title only: it is neither shown nor
  checked, and counts as missing. The old natives' examples became such entries, their titles
  kept; their old code is gone.
- Rule 4 lives in `crates/romevi-api/src/example_check/`. Besides 8.5's words it checks what 10.1
  says a machine can: no `...`, no weapon, model, weather, key, animation or web address but rule
  5's (or one the entry's own reference text quotes), no world position farther than 30 m from
  rule 5's, none of the deleted API's names (even as a local), no other platform named, and the
  example's length. The length is 3 to 12 non-blank lines, and 16 for an example that defines an
  in-game function: the brief's own model of one (10.2) has 13.
- Each example starts in the server's resource host, as a resource of its own whose manifest is
  `scripts = ["server.lua"]`: it starts, runs one tick and stops (`romevi-server`'s
  `reference::start_scripts`), several hosts at once. Hooks and commands are registered, not fired.
- Coverage (every class, function, method and hook has an example, and no native's is todo) is
  `COVERAGE` in `example_check/report.rs`, on since the examples were written. `-- --missing` lists what is
  missing; `-- --examples <file>...` checks those files alone, for one writer's batch.

Writing the documentation (phase 8) showed gaps, closed with these:

- **A command answers by returning.** What a `Command.Register` handler returns when it ends,
  also after waiting, is the answer to whoever ran it: `command.lua` turns a string, a number or
  a value with `__tostring` into text and gives it to `P.reply`, which queues
  `Outbound::Reply { resource, player, text }`. The server hands a player's to `Command.OnReply`
  (the path its own answers already took, `Host::reply`) and prints the console's; a resource's
  `Command.Run` has player 0, so its answer is printed too. Nil or `''` answers nothing; up to
  2048 bytes go; any other value (a boolean, a plain table) is an error in the script, named
  with the command. No `player:Reply` was added: the return value covers the handler, and a
  resource that wants to tell a player something later has its own page.
- **`Class.Is(value)`.** `api.finish` gives every class that has a global name and objects
  (values, a `call`, or methods or properties, its own or inherited) the function `Is`, the same
  test as `api.Is`, following `extends`. Groups have none, nor `Task`, `TaskGroup` and `Handler`,
  which have no global name; in a game, `Timer` (only `Timer.Now` and `Timer.ServerNow` there) has none. Each class's
  reference has its `Is` entry beside the others.
- **A `'text'` param is the rest of the line as typed**, from its first word to the end,
  spaces and `--` words included. Options are taken out only before it. `CommandSpec::parse`
  takes the line after the command's name instead of its words.
- **`print` writes each value as `tostring` does** (the sandbox's own `tostring`, taken when the
  resource starts, so a script that assigns the global does not change `print`): objects and
  vectors read as their class says, any table with `__tostring` as that gives it, and a float
  keeps its `.0`. A plain table, a function and a thread stay `<table>`, `<function>` and
  `<thread>`, so no address reaches the log; a `__tostring` that fails is the script's error.
- **A listed script runs once.** The resource's start and `require` share one table of what
  ran, by path. A script an earlier one required is skipped in its turn; one that ran in its turn
  is not run again by `require`, which gives what it returned. A script's top level is wrapped in
  a small Lua function (chunk `=api/scripts`, left out of errors and tracebacks) that keeps what
  it returns, so a top level that waits first still gives its value. A required script's chunk is
  named `@<resource>/<path>`, as a listed one is.
- **In-game functions call each other by global name: kept, and documented.** It was built on
  purpose in 3f (a function the server script keeps in a global is defined under that name in
  every game, and the warning for unknown globals already counts those names), and 5.2's list
  left it out. 5.2 now lists the resource's other in-game functions and the globals its
  functions set in the game; the reference (`InGameFunction`) and the in-game functions page say
  so. Removing it would leave a resource no way to share a helper between its in-game functions
  but copying it into each.
- `ensure`'s summary says that it restarts a running resource.

### 8.4 What is generated

| Output | From | For |
| --- | --- | --- |
| `docs/api/romevi-api.json` (`schema_version` 3) and `romevi-api.schema.json` | Everything | The website's reference pages, the MCP, the VS Code extension. |
| `docs/api/lua/server.lua` | Classes with side `server` | Completion and checking in server scripts. |
| `docs/api/lua/ingame.lua` | Classes with side `ingame` | The same inside an `InGameFunction`. |
| `docs/api/lua/natives.lua` | The natives table | `Native.<Domain>` for both sides (4.7). |
| `docs/api/page/nui.d.ts` | `[[page]]` | Completion in a page's JavaScript. Planned: not generated yet (the `[[page]]` entries are in the JSON). |
| The class list and rules block of `tools/skills/romevi-resources/SKILL.md` | Classes | The skill for AI assistants. Planned: today the skill is written by hand and points at the reference. |
| `tools/vscode/data/api` | A copy of `docs/api` | The extension. |

The docs site (the `romevi-docs` repository, https://docs.romevi.net) copies
`docs/api/romevi-api.json` and `docs/site` with its sync script and publishes them to the portal
API, so its pages and the MCP always answer from the same file.

### 8.5 Checks that fail the build

`cargo run -p romevi-api -- --check` and `cargo test -p romevi-api`, as today, with these rules:

1. **The runtime and the reference agree, both ways, on each side.** Every class, function,
   method, property and hook the runtime's record has is in the reference, and the other way
   round. The global names are exactly the 36 of section 1.1 plus Lua's allowed list on the
   server, and exactly the list of 5.2 in a game.
2. **Naming.** Classes and members are `PascalCase`; hooks start with `On`; a member that starts
   with `Is` or `Has` returns one boolean; a property does not start with `Get`; no two members of
   a class differ only by case; no member appears under two names.
3. **Completeness.** Every entry has a summary; every parameter and result a type; every type
   names a class, a shape or a basic type; every `reasons` word is a `[[reason]]`; every `see` id
   exists; every hook says whether it asks.
4. **Examples.** Every class, function, method and hook has at least one example. Each example is
   Pluto that also compiles in compatible mode; every API name and native name in it exists in the
   reference on the side where it is used; a native is called with the right number of arguments;
   and each server example starts as a resource in the test host without an error.
5. **Words.** No tracked file names another platform, except the porting material the owner kept: `docs/site/developers/porting.md` and the `porting-*.md` pages beside it (one for each platform, owner 2026-12-28), `docs/PORTING.md`, `tools/skills/port-fivem-resource/` and the portal's porting prompt. Code blocks in `docs/site` and in the skills
   pass the same name check as examples, so an old name cannot come back in prose. Neither
   `docs/site` nor any description in the reference (what the docs site and the MCP show) names a
   file of the repository: a path under `docs/`, `tools/` or `crates/`, `README.md`, or a `.rs`
   or `.toml` file fails the check (section 9, "Complete on its own").
6. **Nothing drifted.** Every generated file equals what would be generated now.
7. **The natives table and the domains agree**: every callable native is in exactly one domain,
   and a domain's Lua name is unique.

---

## 9. Documentation

The site's pages live in `docs/site` and are served by the docs site (https://docs.romevi.net, the
`romevi-docs` repository), which also generates the
reference pages from `docs/api/romevi-api.json`. No page mentions another platform, and there is
no page about moving from one. Every code block is in the new API and passes the name check
(8.5, rule 5).

**Complete on its own.** What the docs site shows (the pages of `docs/site`, the reference pages and
the MCP's answers, all made from the reference's descriptions) never sends the reader to a file of
the repository: no `docs/...`, `README.md`, `tools/...`, `crates/...`, and no `.rs` or `.toml`
file. A page says what is needed where it is needed, or links to another page of the site. The
words check (8.5, rule 5) fails on a repository path in `docs/site` or in a description of the
reference.

### 9.1 `docs/site/developers`

| Page | Action | What it says |
| --- | --- | --- |
| `index.md` | Rewritten | What a resource is, what runs where (server scripts, in-game functions, pages), where to start. |
| `first-resource.md` | Rewritten | A folder, a `manifest.toml`, a `server.lua` that spawns the player; start it and see it work. |
| `api-overview.md` | **New** | How the API is organised: classes, groups and natives; dot and colon; properties and methods; what is returned when something is wrong; what waits. Section 1 for coders. |
| `manifest.md` | Rewritten | The eight keys, with one manifest that uses them all. |
| `example-game-mode.md` | Rewritten | One small complete game mode, read top to bottom. |
| `server-scripts.md` | Rewritten | How a script runs: load order, `require`, the sandbox and its limits, `print`, reading settings with `Server.GetSetting`. |
| `threads-and-timers.md` | **New** | `Thread`, `Timer`, `Promise`: waiting, repeating, doing two things at once, `Server.OnTick`. |
| `players.md` | Rewritten | The `Player` class: joining, spawning, health, armour, weapons, teams, leaving; keeping data by `player.Account`. |
| `events.md` | Rewritten | Hooks: how to register one, what the handler gets, hooks that ask. Then a resource's own events with `Event`. |
| `commands.md` | Rewritten | `Command.Register`, parameters and options, restricted commands, replies. |
| `permissions.md` | **New** | Asking the server's ACE lists from a script: `player:IsAllowed`, `Permission`, `Resource.IsAllowed`. |
| `storage.md` | **New** | `Storage` for small values and `Database` for SQL. |
| `http.md` | **New** | `Http`: a request, the response table, limits, awaiting or not. |
| `resources-together.md` | **New** | Exports and imports, dependencies, events between resources. |
| `debugging.md` | Rewritten | Reading errors, the debug log, the console, common mistakes with their messages. |
| `in-game-functions.md` | Rewritten | Section 5: defining, running, what is available, reports and messages, keys, preloading. |
| `natives.md` | Rewritten | Section 4: the form, domains, names with an underscore, arguments, handles, the two forms from the server, when to use a class instead. |
| `pages.md` | Rewritten | A page: `ui_page`, the page's `Nui` object, `Nui.Send` and `Nui.OnCallback`, focus, `ui_sites`. |
| `discord-presence.md` | Rewritten | `Discord.SetPresence` and its table. |
| `player-profiles.md` | Rewritten | `player:GetProfile`, the fields, the player's consent. |
| `vehicles.md` | Rewritten | `Vehicle` and the `Entity` methods: creating, seats, locking, lifetime, the hooks. |
| `peds-and-objects.md` | Rewritten | `Ped`, its orders and groups; `Object`, `Pickup`, `Door`. |
| `streets.md` | Rewritten | `Streets`, proposals, lockdown per bucket. |
| `fights.md` | Rewritten | `Fight`: damage, teams; `Player.OnDamaged`, `Player.OnDied`. |
| `explosions-and-fire.md` | Rewritten | `World`: explosions, projectiles, fire, no-blast zones. |
| `routing-buckets.md` | Rewritten | `Bucket`: separate worlds, their weather and time, closing. |
| `security.md` | Rewritten | What the sandbox allows, why the server decides, what never to trust from a page or a report. |
| `telemetry.md` | Edited | Wording only. |
| `porting.md` | Rewritten | Porting a resource written for another platform: what changes, a table from its calls to their new homes, a short before-and-after. The one page that names another platform. |

Navigation (`docs/site/_nav.yml`): Getting started, Scripting, In players' games, The shared world,
Going further. The section "Moving over" stays, with `porting.md`, and since the refactor of
2026-12-16 `migrating.md` (protocol 19: the renamed console commands, schema 3 without events; a
resource's Lua and manifest do not change).

The reference section is generated, not written: one page per class and group (its functions,
methods, properties and hooks, each with its example), the natives by domain, the manifest, the
settings, the commands and the permissions.

### 9.2 `docs/site/owners`

| Page | Action | What changes |
| --- | --- | --- |
| `index.md` | Edited | Wording. |
| `install.md` | Edited | Wording; the package no longer contains a converter. |
| `resources.md` | Rewritten | What a resource folder is, `manifest.toml`, starting and stopping, what players download (pages only). No client scripts, no converting. |
| `server-toml.md` | Edited | Wording of settings' descriptions (generated parts follow the reference). |
| `permissions.md` | Edited | Wording; the system is unchanged. |
| `console.md` | Edited | Wording; the script-related commands' help. |
| `moderation.md` | Checked | No API in it; wording check only. |
| `troubleshooting.md` | Edited | The parts about client scripts removed; new entries for "unknown key" in a manifest and "attempt to call a nil value" from an old resource. |
| `updating.md` | Edited | One section: this version has a new scripting API, resources written for the old one must be updated by their authors, and how the server reports one. |

`docs/site/players` is not about the API; it only goes through the wording check.

### 9.3 Outside the site

| File | Action |
| --- | --- |
| `README.md`, `tools/README.md` | Edited: the API in one paragraph, no converter, no porting. |
| `docs/HOSTING.md` | Edited: the client-scripts section deleted, examples in the new API. |
| `docs/PORTING.md` | Rewritten for this API, like `porting.md`. |
| `tools/skills/romevi-resources/SKILL.md` | Rewritten around classes; its class list is generated (8.4). |
| `tools/vscode/README.md`, snippets | Rewritten: `romevi-manifest`, `romevi-hook`, `romevi-command`, `romevi-page`, `romevi-ingame`, `romevi-native`. |
| Portal `web/docs-pages/ai.md`, the MCP's instructions and its "write a new resource" prompt | Rewritten. |

The MCP keeps its tools. `list_reference` takes the new kinds (`class`, `function`, `method`,
`property`, `hook`, `shape`, and the unchanged ones); `get_reference` of a class returns the class
with all its members; `search_natives` and `get_native` give each native's domain and its three
call forms, and no longer search by another platform's spelling.

---

## 10. Examples brief

For whoever writes the examples (a cheaper model, in batches by class). Everything needed is in
this section, the reference entry of the thing, and section 3.

### 10.1 Rules

1. **One example per reference id**, in the `*.examples.toml` beside the entry, keyed by its id.
   Every function, method and hook gets one; a class gets one that shows its most common use.
2. **It stands alone.** Pasted into the `server.lua` of a resource whose manifest is
   `scripts = ["server.lua"]`, it works. No variable that is not defined in it, no `...`, no "your code
   here", no helper from another example.
3. **It is very basic.** One idea. 3 to 12 lines. One entry point. No configuration tables, no
   framework, no extra features, no error handling unless the entry is about failing.
4. **The entry point is real.** A player comes from a hook (`Player.OnSpawned(function(player)`)
   or from a command (`Command.Register('heal', function(player)`). Never a made-up id. A command
   that needs a player starts with `if not player then return end`.
5. **Only real names.** Use only these, or names the reference entry itself gives:
   - Vehicle model: `'airbus'`.
   - Ped models: `'s_m_x_aa_securityguard_00'`, `'s_m_x_mc_tacticalheavy_00'`.
   - Object models: `'prop_am_barrier_rope_01c'`, `'prop_am_gate_compound_02b_l'` (a gate, for
     doors), `'prop_am_com_bag_firstaid_01a'` (for pickups).
   - Weapon: `'WEAPONSPEC_PISTOL_SERVICE_DEFAULT'`.
   - Weapon attachment: `'weaponmod_pistol_service_muzzle_suppressor_01'` (a suppressor that
     weapon takes).
   - Weather: `'CLEAR'`.
   - Positions: `Vector3(-990.0, -2700.0, 20.0)` and points within 30 m of it.
   - Keys: `'E'`, `'F5'`.
   - Web addresses: `https://example.com/...`.
   - Animations: no real name is known. Use `'your@dictionary'` and `'your_clip'`, and say in the
     title that they are placeholders.
   Never invent a model, a weapon, an animation or a native. Never use a name from another game.
6. **Natives** only by a name that is in the natives table, in its domain, with the arguments its
   reference entry lists. Prefer natives whose confidence is `traced` or `verified-high`. Where a
   class method does the same thing, the example uses the method.
7. **Style.** Four spaces. Single quotes. No semicolons. `local` for every variable, named in
   `lowerCamelCase`. At most one short comment, only where the line would not explain itself.
   `print` is how an example shows a result.
8. **A title**: one line that says what the example does, starting with a verb: "Give every player
   who spawns a pistol".
9. **Never** mention another platform, the old API, or how something "used to" be written.
10. **In-game functions** are defined at the top of the example and run from a hook. Inside, only
    the names of section 5.2.
11. **Page examples** have two parts: `lua` for the server script and `page` for the page's
    JavaScript, which uses only the `Nui` object.
12. **Check before finishing**: `cargo run -p romevi-api -- --check` passes. If the reference does
    not say enough to write an example, do not guess: leave it out and list the id.

### 10.2 Five model examples

**A hook and a method** (`ref:hook/Player.OnJoining`). Spawn every player who joins.

```lua
Player.OnJoining(function(player)
    player:Spawn(Vector3(-990.0, -2700.0, 20.0), 90.0)
end)
```

**A command that makes something** (`ref:function/Vehicle.Create`). Give the player a car and seat
them in it.

```lua
Command.Register('car', function(player)
    if not player then return end
    local vehicle = Vehicle.Create('airbus', player:GetPosition())
    player:PutInVehicle(vehicle)
end)
```

**Waiting for an answer** (`ref:function/Http.Get`). Fetch a page from the web and print it.

```lua
Command.Register('fetch', function()
    local response = Http.Get('https://example.com/hello.txt'):Await()
    if response.ok then
        print(response.body)
    else
        print('No answer:', response.status, response.error)
    end
end)
```

**A native in a player's game** (`ref:native/GET_ENTITY_HEALTH`). Clean the player's ped and read
its health from the game.

```lua
Player.OnSpawned(function(player)
    player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
    local health = player.Native.Await.Entity.GET_ENTITY_HEALTH(player)
    print(player.Name, 'has', health, 'health in their game')
end)
```

**An in-game function that reports** (`ref:method/Task:OnReport`). Tell the server each time the
player presses E.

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

---

## 11. Implementation

The new API is built beside the old one, everything that uses the API is moved, and only then is
the old one deleted. The workspace builds and every test passes at the end of each phase; the
reference check (`cargo run -p romevi-api -- --check`) passes too, in the form each phase leaves
it. Work is on the branch `script-api-v2`.

| Phase | What | Files | Can run in parallel |
| --- | --- | --- | --- |
| **1. The reference learns classes** | The tables of 8.1 and their ids beside today's `[[function]]`; `schema_version` 2 with both kinds of entry; the editor definitions for classes. No runtime change. | `crates/romevi-api/src/{model,build,docs,facts,luals,lib,main}.rs`, `crates/romevi-api/tests/reference.rs` | No: everything after depends on it. |
| **2. The runtime core** | The class helper and its record (8.3); objects with identity, closed objects, errors of 1.3 and 1.4; handlers as threads and hooks that ask; `Thread`, `Timer` (`Every`), `Promise`, `Json`, `Hash`, the vectors, `Event`, `Resource` with exports, `Command`, `Permission`, `Server` (`GetSetting`, `OnTick`), `Handler`. The surface probe reads the record. Old names untouched. | `crates/romevi-script/src/{runtime,scheduler,surface,exports,sandbox}.rs`, new `crates/romevi-script/src/api/*.lua`, `crates/romevi-script/src/{runtime,api,ace}.api.toml`, `crates/romevi-script/tests/runtime.rs` | No: the streams of phase 3 build on it. |
| **3a. Players and fights** | `Player`, `Fight`, `World`, `Streets`, and their hooks. | `crates/romevi-server/src/resources/host/`, `crates/romevi-script/src/{api,blasts}.api.toml`, `crates/romevi-server/src/resources/host/*_tests.rs` | Yes, with the other 3 streams. |
| **3b. Entities** | `Entity`, `Vehicle`, `Ped`, `Object`, `Pickup`, `Door`, `RelationshipGroup`, and their hooks. | `crates/romevi-server/src/resources/{vehicles,peds,objects}.rs` and their `.api.toml` | Yes. |
| **3c. Buckets and data** | `Bucket`, `Storage`, `Database`. | `crates/romevi-server/src/resources/{buckets,storage}.rs` and their `.api.toml` | Yes. |
| **3d. Web, pages, presence, profiles** | `Http`, `Nui` with the page's object, `Discord`, `player:GetProfile`. | `crates/romevi-script/src/{http,nui,presence,profiles}*`, `crates/romevi-nui/assets/bridge.js`, `crates/romevi-server/tests/nui_network.rs` | Yes. |
| **3e. Natives** | `Native` in a game, `player.Native` and `Await`, `Native.Out`, players and API objects as arguments, the generated `natives.lua`. | `crates/romevi-script/src/natives.rs`, `crates/romevi-natives/src/`, `crates/romevi-client/src/natives.rs`, `crates/romevi-api/src/{natives,luals}.rs`, `crates/romevi-server/tests/natives_network.rs` | Yes. |
| **3f. In-game functions** | The in-game globals of 5.2, `fn:Run` and `RunForAll`, `Task` as a promise, object arguments, `Key.OnPressed`, `player:Preload`, `player:DisableControls`. | `crates/romevi-script/src/ingame/*`, `crates/romevi-script-plugin/src/{lib,tests}.rs`, `crates/romevi-server/tests/functions_network.rs` | Yes; shares the argument rules with 3e, so agree on them first. |
| **4. What the server could not do** | A player's weapon and armour kept by the server and applied by their game; `player:IsSpawned`, `GetTeam`, and the other small **New** entries of section 3. | `crates/romevi-server/src/resources/host/` and the player state, `crates/romevi-client/src/world/peds/`, `crates/romevi-session/src/packet.rs` | Yes, with phase 3, after phase 2. |
| **5. Move everything over** | Every test fixture, example resource and bundled resource rewritten in the new API; manifests use `scripts`. | `crates/romevi-server/src/resources/{host,api}/**/*tests.rs`, `crates/romevi-server/tests/*_network.rs`, `crates/romevi-script/tests/*`, `crates/romevi-script/src/http/tests.rs`, `examples/resources/**` | Yes: one agent per test file or example folder. |
| **6. Delete the old** | Sections 7.1 to 7.3: old globals and named events, client scripts, the loader's and plugin's client half (C ABI 3), the manifest's old keys, page compatibility, the converter and its skill, `legacy.lua`. `[[function]]` leaves the reference; the surface check becomes exact (8.5, rule 1). The session protocol number goes up once here, for everything phases 3 to 6 changed on the wire. | The files of 7.1 and 7.3, `crates/romevi-session/src/lib.rs`, `crates/romevi-api/*`, `.github/workflows/release.yml`, `scripts/Package-Server.ps1` | Partly: client scripts (client, loader, plugin, session) and the old script globals (script, server) are two streams. |
| **7. Examples** | One example per id, written from section 10 by a cheaper model, in batches by class; rule 4 of 8.5 turned on. | `crates/**/*.examples.toml` | Yes: one batch per class. |
| **8. Documentation and tools** | The pages of section 9, the skill, the VS Code extension (definitions, snippets, manifest check, in-game environment), the wording everywhere; rule 5 of 8.5 turned on. | `docs/site/**`, `docs/HOSTING.md`, `README.md`, `tools/**`, `permissions.example.toml`, `docs/framework/*`, `docs/design/*` | Yes: pages, extension and wording are three streams. |
| **9. The portal** | The synced reference and pages, the reference pages' generator and search for classes, the MCP's kinds, tools, prompts and instructions. | `romevi-portal`: `scripts/sync-docs.py`, `web/docs-build/generate.ts`, `web/src/docs/*`, `web/docs-pages/ai.md`, `crates/api/src/mcp/*` | After phase 8; the website and the MCP are two streams. |

Notes:

- Phases 1 and 2 are the only ones that cannot be split. From phase 3 on, each stream owns its
  files; `resources/host/` is touched by 3a and 4, which therefore go one after the other.
- While both APIs exist (phases 2 to 5) the reference holds both, and the exact surface check of
  rule 1 runs per kind: the new record against `[[class]]`, the old globals against `[[function]]`.
- A server and a client of this version do not talk to older ones: the protocol number changes in
  phase 6, and the plugin's C ABI with it. They are released together.
- The server repository is finished and green before the portal is changed, because the portal
  builds from the server's `docs/api` and `docs/site`.

---

## 12. Decided (2026-12-14)

The owner approved this spec with every recommendation below, and one change: the porting skill
and the porting docs are kept and rewritten for this API (sections 7.3, 8.5, 9). The converter
(`tools/convert-fivem.py`) is still deleted.

## 12.1 The questions as they were asked

Each has a recommendation; the design above already follows it.

1. **`Thread.Wait(ms)` only, or also a bare `Wait(ms)`?** It is the most typed call in any script.
   Recommendation: only `Thread.Wait`. One exception would be the first of many, and the rule
   "nothing lower-case or bare is ours" is what makes the API readable.
2. **A player's weapon and armour as the server's own state.** The approved example needs
   `player:GiveWeapon` and `player:SetArmour`, which the server cannot do for players today.
   Recommendation: build them in this version (phase 4), one weapon per player as for peds; a
   fuller inventory is a later feature.
3. **Two native forms from the server** (`player.Native...` sends, `player.Native.Await...`
   waits), or one that always waits. Recommendation: two. Most native calls from the server set
   something and need no answer, and waiting for each would cost a round trip and need a thread.
4. **`scripts` in the manifest instead of `server_scripts`.** Recommendation: rename. With client
   scripts gone the word "server" distinguishes nothing, and every manifest is rewritten anyway.
5. **The page's `Nui` object** (`Nui.call`, `Nui.onMessage`, `Nui.resource`) in place of the
   removed page functions. Recommendation: add it. Without it a page has no way to learn its
   resource's name, and every page would repeat the same `fetch` code.
6. **Seat numbers.** The API keeps the game's: -1 is the driver. Recommendation: keep them, because
   natives use the same numbers and two numberings in one script would be worse than one odd one.
