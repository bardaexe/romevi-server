---
title: The API at a glance
description: How the scripting API is organised: classes, groups and natives, names, objects, hooks, errors, waiting and units.
audience: developers
order: 3
section: Getting started
---

# The API at a glance

The rules every part of the API follows. Once you know them, a class you have not used yet
reads the way you expect.

## Homes

A script sees three kinds of names that ROME VI adds, and nothing else:

| Kind | What it is | Called as | Names |
| --- | --- | --- | --- |
| Class | Something with objects: a player, a vehicle, a promise. | `Class.Function(...)` to find or make one, `object:Method(...)` on one. | `Player`, `Entity`, `Vehicle`, `Ped`, `Object`, `Pickup`, `Bucket`, `Door`, `RelationshipGroup`, `WorldEvent`, `Interaction`, `Menu`, `Area`, `InGameFunction`, `Promise`, `Timer`, `Vector2`, `Vector3`, `Vector4` |
| Group | Functions with no object. | `Group.Function(...)` | `Server`, `Resource`, `Event`, `Command`, `Permission`, `Storage`, `Files`, `Database`, `Json`, `Hash`, `Thread`, `Http`, `Nui`, `Discord`, `Fight`, `World`, `Streets`, `Key`, `Dialog`, `Voice`, `Textures` |
| Natives | The game's own functions, by domain. | `player.Native.Ped.NAME(...)` on the server, `Native.Ped.NAME(...)` in an in-game function | `Native` |

Four more classes have objects but no global name, because a script never makes one itself:
[`Task`](ref:class/Task) and [`TaskGroup`](ref:class/TaskGroup) (what running an in-game
function gives), [`Handler`](ref:class/Handler) (what registering a hook gives) and
[`Arrival`](ref:class/Arrival) (a player while they connect, handed to
[`Player.OnConnecting`](ref:hook/Player.OnConnecting)).

The language's own names stay as [Pluto](pluto.md) and Lua have them: [`print`](ref:global/print),
[`require`](ref:global/require), `pairs`, `ipairs`, `tostring`, `pcall`, `string`, `table`,
`math` and the rest of what the sandbox keeps ([Server scripts](server-scripts.md) lists it).
Those are the only lower-case globals. Any other name does not exist, and using it is an
ordinary Lua error:

```text
attempt to call a nil value (global 'GetPlayers')
```

## Casing

| What | Casing | Example |
| --- | --- | --- |
| Classes, groups | `PascalCase` | `RelationshipGroup` |
| Functions, methods, properties, hooks | `PascalCase` | `Player.All()`, `player:SetHealth(200)`, `player.Name`, `Player.OnDied(fn)` |
| Natives | The game's own: `UPPER_SNAKE_CASE`, with a leading `_` where the name has one | `player.Native.Ped.SET_PED_ARMOUR` |
| Native domains | The game's namespace, first letter upper case | `Ped`, `Entity`, `Shapetest` |
| Fields of plain tables (options, what a hook hands over, an HTTP response) | `camelCase` | `{ followRedirects = false }`, `hit.damage`, `response.status` |
| Vector fields | Lower case | `position.x` |
| Words for a fixed choice | Lower case, `-` between words | `'strict'`, `'owner-left'` |
| Server settings | As on the console | `Server.GetSetting('sv_maxclients', 32)` |
| The game's names for its things | As the game has them | `'WEAPONSPEC_PISTOL_SERVICE_DEFAULT'`, `'airbus'` |

Abbreviations are words: `Http`, `Nui`, `Json`, `Id`.

## Dot and colon

- A dot on a class or a group: `Player.Get(3)`, `Http.Get(url)`, `Vector3(1, 2, 3)`.
- A colon on an object: `player:Spawn(position)`, `promise:Await()`.
- Dots all the way for natives: `player.Native.Ped.SET_PED_ARMOUR(player, 100)`.

A method called with a dot, or a class function called with a colon, is an error that says what
to write:

```text
Player.Spawn: call it on a player, with a colon: player:Spawn(...)
Player.Get: call it on Player, with a dot: Player.Get(...)
```

## Property or method

- A **property** is a fact that cannot change while the object lives. No parentheses:
  [`player.Id`](ref:property/Player.Id), [`player.Name`](ref:property/Player.Name),
  [`player.Account`](ref:property/Player.Account), [`vehicle.Model`](ref:property/Entity.Model),
  [`bucket.Id`](ref:property/Bucket.Id). Properties are read-only: assigning one is an error.
- Everything that can change is a **method**: [`player:GetHealth()`](ref:method/Player:GetHealth),
  [`vehicle:IsLocked()`](ref:method/Vehicle:IsLocked).
- Objects are closed. Reading or assigning a name the class does not have is an error that
  names the closest one: `Player has no 'name'. Did you mean 'Name'?`. Keep your own data in
  your own table, keyed by the object.

```lua
Player.OnSpawned(function(player)
    print(player.Id, player.Name, player:GetHealth())
end)
```

## Method names

The first word of a name says what it does and what it returns:

| Name | Meaning | Returns |
| --- | --- | --- |
| `Get...` | Reads a value. | The value, or nil when there is none. |
| `Is...`, `Has...` | Reads a yes or no. | A boolean. |
| `Set...(value)` | Changes one value. | `true`, or `false, reason`. |
| A verb (`Spawn`, `Kick`, `Delete`, `GoTo`) | Does something. | `true`, or `false, reason`; a few give a `Task` or a `Promise`. |
| `Class.Create(...)` | Makes a new one in the world. | The object. Never nil: it raises when it cannot. |
| `Class.Get(id)` | Finds one. | The object, or nil. |
| `Class.All()` | Lists them. | A list of objects, by id. |
| `Group.Add...(name, ...)`, `Group.Remove...(name)` | A named thing that is not an object, such as a zone. | `true`; removing gives whether it was there. |
| `Class.On...(fn)` | Registers a hook. | A `Handler`. |

No name has two spellings.

## Objects and ids

**One object per thing.** `Player.Get(3)` gives the same object every time, so objects compare
with `==` and work as table keys. A player who leaves and joins again is a new object.

```lua
local joinedAt = {}

Player.OnJoining(function(player)
    joinedAt[player] = Timer.Now()
end)

Player.OnLeft(function(player)
    local since = joinedAt[player]
    if since then
        print(player.Name, 'played for', Timer.Now() - since, 'ms')
    end
    joinedAt[player] = nil
end)
```

**An object or its id.** Every argument that takes an API object also takes its id:
`player:PutInVehicle(vehicle)` and `player:PutInVehicle(vehicle.Id)` do the same. Results are
always objects.

**Names or hashes.** Every argument that takes a weapon, a model, a relationship group, a
weather or a control takes its name or its number. Results are numbers (a model its 64-bit key,
the others their 32-bit hash), because the game gives no way back from a number to a name.
[`Hash.Of`](ref:function/Hash.Of), [`Hash.Model`](ref:function/Hash.Model) and
[`Hash.Texture`](ref:function/Hash.Texture) give the numbers.

```lua
Player.OnSpawned(function(player)
    player:GiveWeapon('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')
    print(player.Name, 'holds weapon', player:GetWeapon())
end)
```

**Positions are vectors.** Every position, offset and velocity is one
[`Vector3`](ref:class/Vector3), never three numbers. A table with `x`, `y` and `z` is taken as
an argument too. Where a heading can follow a position, a [`Vector4`](ref:class/Vector4) gives
both: its `w` is the heading.

```lua
Command.Register('far', function(player)
    if not player then return end
    local position = player:GetPosition()
    if position then
        print('Metres from the spawn:', position:Distance(Vector3(-990.0, -2700.0, 20.0)))
    end
end)
```

**Options are one table**, last, for anything with more than one optional value:

```lua
Command.Register('put', function(_, args)
    local response = Http.Request({
        url = 'https://example.com/scores',
        method = 'PUT',
        body = { score = args[1] },
    }):Await()
    print(response.status)
end)
```

**Objects stay on the server.** [`Json.Encode`](ref:function/Json.Encode) of an object is an
error that tells you to send what you need of it, such as its id. Passed to another resource (an
export, an event) an object arrives as that resource's object for the same thing. Passed to a
native or to an in-game function, a player or an entity arrives as that game's own handle for
it: see [Natives](natives.md).

**`tostring`** of an object reads well in a log: `Player 3 (Ana)`, `Vehicle 1048590`,
`Bucket 3`. [`print`](ref:global/print) writes each value as `tostring` does, so objects and
vectors print as they read:

```lua
Player.OnSpawned(function(player)
    print(player, 'is at', player:GetPosition())
end)
```

**What kind of object.** Every class with objects tells its own: `Class.Is(value)` is true for
an object of that class, or of one built on it. [`Player.Is`](ref:function/Player.Is),
[`Ped.Is`](ref:function/Ped.Is), [`Vehicle.Is`](ref:function/Vehicle.Is) and the others;
[`Entity.Is`](ref:function/Entity.Is) is true for every vehicle, ped, object and pickup,
[`Object.Is`](ref:function/Object.Is) for a pickup too, and
[`Promise.Is`](ref:function/Promise.Is) for a `Task`. A player is not an entity, an id is not an
object (`Player.Is(3)` is false), and a table with `x`, `y` and `z` is not a `Vector3`. Groups
(`Server`, `Http`...) have no objects and no `Is`.

```lua
Player.OnDied(function(player, death)
    if Player.Is(death.killer) then
        print(player.Name, 'was killed by', death.killer.Name)
    elseif Ped.Is(death.killer) then
        print(player.Name, 'was killed by a ped')
    end
end)
```

## Hooks

```lua
Player.OnDied(function(player, death)
    Thread.Wait(5000)
    player:Spawn(Vector3(-990.0, -2700.0, 20.0))
end)
```

- A hook is registered by calling it with a function. It gives a [`Handler`](ref:class/Handler);
  [`handler:Remove()`](ref:method/Handler:Remove) takes it off. A resource's handlers go when it
  stops; a resource has at most 256.
- The handler's first argument is the object the hook is about: players, entities and buckets
  are objects, never ids. What does not fit in arguments comes as one plain table, last
  ([`PlayerHit`](ref:shape/PlayerHit), [`PlayerDeath`](ref:shape/PlayerDeath)).
- **Every handler runs as its own thread**, so it may wait: `Thread.Wait`, `promise:Await()`
  and every other waiting call work in it. A handler that waits counts as one of the resource's
  threads until it ends. The exception is [`Resource.OnStopping`](ref:hook/Resource.OnStopping):
  the resource is going, so waiting there is an error.
- Handlers run in the order they were registered, the resources in the order they started.
  Each runs until it ends or first waits, then the next starts. An error in one is logged with
  the resource, the hook and the traceback, and the others still run.

```lua
local handler
handler = Player.OnSpawned(function(player)
    print('The first spawn since the start:', player.Name)
    handler:Remove()
end)
```

**Hooks that ask.** Ten hooks are questions: [`Vehicle.OnProposed`](ref:hook/Vehicle.OnProposed),
[`Vehicle.OnEntering`](ref:hook/Vehicle.OnEntering), [`Pickup.OnPickingUp`](ref:hook/Pickup.OnPickingUp),
[`Streets.OnProposed`](ref:hook/Streets.OnProposed), [`Player.OnMoneyChanging`](ref:hook/Player.OnMoneyChanging),
[`Player.OnAmmoChanging`](ref:hook/Player.OnAmmoChanging),
[`Player.OnDamaged`](ref:hook/Player.OnDamaged), [`WorldEvent.OnStarting`](ref:hook/WorldEvent.OnStarting),
[`WorldEvent.OnRewarding`](ref:hook/WorldEvent.OnRewarding) and [`Player.OnConnecting`](ref:hook/Player.OnConnecting). A handler that returns `false`
refuses; any other result allows. One refusal is enough, and every handler still runs. The
answer is what the handler returns before it first waits: a handler that waits first has
allowed.

```lua
Vehicle.OnEntering(function(vehicle, player, seat)
    if seat == -1 and not player:IsAdmin() then
        return false
    end
end)
```

Hooks are the server's own. A resource's own happenings are custom events
([`Event.On`](ref:function/Event.On), [`Event.Emit`](ref:function/Event.Emit)), which follow
the same rules except that they cannot ask. See [Events](events.md).

## When something is wrong

Three cases, told apart the same way everywhere:

| Case | What happens | Example |
| --- | --- | --- |
| **A mistake in the script**: a wrong type, a value out of range, an unknown name, a limit reached, a call in the wrong place. | A Lua error naming the function, the argument and what was expected. | `player:SetHealth('full')`, `Vehicle.Create` past the entity limit |
| **Nothing there**: no such thing, or the object is gone (the player left, the entity was deleted). | Lookups and `Get...` give nil, `Is...` gives false, and anything that would change it does nothing and gives `false, 'gone'`. Never an error. | `Player.Get(99)`, `vehicle:GetPosition()` after `vehicle:Delete()` |
| **The world says no**: the thing is there and the request is valid, but its state forbids it. | `false, reason`. | `player:SetHealth(100)` on a dead player: `false, 'dead'` |

A mistake reads like this on the console:

```text
player:SetHealth: argument 1 (health) must be a number, not a string
```

`reason` is one word from a fixed list. Each method's reference entry lists the ones it can
give.

| Reason | Meaning |
| --- | --- |
| [`'gone'`](ref:reason/gone) | The object no longer exists: the player left, or the entity was deleted. |
| [`'dead'`](ref:reason/dead) | The player or ped is dead. |
| [`'not-spawned'`](ref:reason/not-spawned) | The player is not in the world yet, or no longer. |
| [`'taken'`](ref:reason/taken) | Someone or something already has it: a seat, a name. |
| [`'locked'`](ref:reason/locked) | It is locked. |
| [`'too-far'`](ref:reason/too-far) | It is too far away. |
| [`'in-vehicle'`](ref:reason/in-vehicle) | The player or ped sits in a vehicle. |
| [`'bucket'`](ref:reason/bucket) | The two are in different routing buckets. |
| [`'not-yours'`](ref:reason/not-yours) | Another resource made it, and only that one may change it. |
| [`'refused'`](ref:reason/refused) | A handler of a hook that asks refused it. |
| [`'invalid'`](ref:reason/invalid) | An amount of money is negative or not a whole number, or a player would be fastened to themselves or in a ring. |
| [`'limit'`](ref:reason/limit) | A balance would pass its most, 2,147,483,647; nothing changed. |
| [`'not-enough'`](ref:reason/not-enough) | They have less money than it takes; nothing was taken. |
| [`'no-account'`](ref:reason/no-account) | The player joined without a portal account, so the server keeps no money for them. |
| [`'full'`](ref:reason/full) | The server has no room: no free seat, or as many players held while they connect as `sv_connecting_max` allows. |

```lua
Command.Register('hurt', function(player)
    if not player then return end
    local ok, reason = player:SetHealth(50)
    if not ok then
        print('Not hurt:', reason)
    end
end)
```

```lua
Command.Register('who', function(_, args)
    local target = Player.Get(args[1])
    print(target and target.Name or 'nobody has that id')
end, { params = { { name = 'id', type = 'integer' } } })
```

**Awaited work fails by raising**, in the thread that waits: `task:Await()` raises when the
function failed in the game, `promise:Await()` raises the rejection. Two ends are quiet: when
the player left, or the resource is stopping, the waiting thread simply ends, with one line in
the debug log, because nothing the script could do next would matter.

`pcall` works as in Lua for all of this:

```lua
Command.Register('safe', function()
    local promise = Promise.New()
    promise:Reject('no answer')
    local ok, reason = pcall(function() return promise:Await() end)
    print(ok, reason)
end)
```

## At once, or awaited

| Kind of call | Form |
| --- | --- |
| What the server knows or decides: players, entities, buckets, fights, permissions, settings, storage, the database. | Returns at once. |
| What needs an answer from outside the server: HTTP, a player's profile from the portal. | Returns a [`Promise`](ref:class/Promise). [`promise:Await()`](ref:method/Promise:Await) waits for it in a thread; [`promise:Then(fn)`](ref:method/Promise:Then) does not wait. |
| What runs in a player's game: an in-game function, [`player:Preload`](ref:method/Player:Preload), [`player:DisableControls`](ref:method/Player:DisableControls). | Returns a [`Task`](ref:class/Task): a promise that can also be sent messages and cancelled. |
| A native in a player's game. | `player.Native...` sends and returns nothing; `player.Native.Await...` waits for the result. |
| An order to a player's game or a ped: [`player:Spawn`](ref:method/Player:Spawn), [`ped:GoTo`](ref:method/Ped:GoTo). | Returns at once; a hook tells when it happened ([`Player.OnSpawned`](ref:hook/Player.OnSpawned), [`Ped.OnTaskEnded`](ref:hook/Ped.OnTaskEnded)). |
| A person a player's game makes: [`player:SetSkin`](ref:method/Player:SetSkin), [`player:PreviewSkin`](ref:method/Player:PreviewSkin). | Returns a [`Promise`](ref:class/Promise) of what their game made. |

```lua
Command.Register('fetch', function()
    local response = Http.Get('https://example.com/hello.txt'):Await()
    print(response.status, response.body)
end)
```

```lua
Player.OnSpawned(function(player)
    player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
    local health = player.Native.Await.Entity.GET_ENTITY_HEALTH(player)
    print(player.Name, 'has', health, 'health in their game')
end)
```

The first native call ([`CLEAR_PED_BLOOD_DAMAGE`](ref:native/CLEAR_PED_BLOOD_DAMAGE)) is sent and
the script goes on; the second ([`GET_ENTITY_HEALTH`](ref:native/GET_ENTITY_HEALTH)) waits for the
game's answer. [Natives](natives.md) has both forms.

`Await` and `Thread.Wait` need a thread: a handler, a command, a timer, `Thread.Create`, or the
script's own top level while the resource loads. There is nowhere else a script runs, so they
always work, except in `Resource.OnStopping`. [Threads and timers](threads-and-timers.md) has
the details.

## Units

One unit per quantity, everywhere in the API:

| Quantity | Unit |
| --- | --- |
| Distance, position | Metres, in the game's world coordinates. |
| Heading | Degrees, the game's own heading. |
| Duration, timeout, interval | Milliseconds. |
| Speed, velocity | Metres per second. A ped's walking speed is the game's: 1 walks, 2 runs. |
| Health, armour | The game's units, as the natives give them. |
| Weapon and explosion damage | Points of a 100-point health bar. |
| Time of day | Hour (0 to 23) and minute (0 to 59). |
| Seats | The game's numbers: -1 the driver's, 0 and up the passengers'. |
| Ids | Whole numbers. A player's id is small; an entity's is 1048576 and up. |
| Sizes | Bytes. |
| Money | Whole dollars, 0 to 2,147,483,647 a balance. |

Server settings keep their own names and units (`vehicle_abandon_seconds`): they are the
owner's, not the API's.
