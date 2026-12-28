---
title: Hooks and events
description: Hear what happens on the server with hooks, refuse what the server asks about, and send a resource's own events.
audience: developers
order: 7
section: Scripting
---

# Hooks and events

A **hook** is how the server tells a script that something happened: a player spawned, a vehicle
was wrecked, a resource started. Each hook is a function on its class, named `On...`. A
resource's own happenings are **events**, which it raises with `Event.Emit` and hears with
`Event.On`.

## Registering a hook

Call the hook with a function. The function is the handler:

```lua
Player.OnDied(function(player, death)
    Thread.Wait(5000)
    player:Spawn(Vector3(-990.0, -2700.0, 20.0))
end)
```

- The handler's first argument is the object the hook is about: a `Player`, a `Vehicle`, a
  `Bucket`. Players, entities and buckets come as objects, never as ids.
- What does not fit in plain arguments comes as one table, last: `death` above is a
  [`PlayerDeath`](ref:shape/PlayerDeath), a hit is a [`PlayerHit`](ref:shape/PlayerHit). Its
  fields are `camelCase`, and a field that does not apply is nil.
- A few hooks take something before the function: the key of
  [`Key.OnPressed`](ref:hook/Key.OnPressed) (`Key.OnPressed('E', function(player) ... end)`),
  the name of [`Nui.OnCallback`](ref:hook/Nui.OnCallback).

```lua
Player.OnDamaged(function(player, hit)
    if hit.attacker then
        print(tostring(hit.attacker) .. ' hit ' .. player.Name .. ' for ' .. hit.damage)
    end
end)
```

One object stands for one thing, so objects compare with `==` and work as table keys. Keep a
resource's own data in its own table, keyed by the object:

```lua
local joinedAt = {}

Player.OnJoining(function(player)
    joinedAt[player] = Timer.Now()
end)

Player.OnLeft(function(player, reason)
    print(player.Name .. ' left (' .. reason .. ') after ' .. (Timer.Now() - joinedAt[player]) .. ' ms')
    joinedAt[player] = nil
end)
```

## Taking a handler off

Registering a hook returns a [`Handler`](ref:class/Handler).
[`handler:Remove()`](ref:method/Handler:Remove) takes it off, and returns false when it was off
already:

```lua
local handler
handler = Player.OnSpawned(function(player)
    print(player.Name .. ' is the first to spawn')
    handler:Remove()
end)
```

A resource's handlers go when it stops. A resource has at most 256 handlers, hooks and events
together.

## How handlers run

- **Every handler runs as its own thread.** It may wait: `Thread.Wait`, `promise:Await()` and
  every other waiting call work inside it. A handler that waits counts as one of the resource's
  threads until it ends. See [Threads and timers](threads-and-timers.md).
- **The one exception is [`Resource.OnStopping`](ref:hook/Resource.OnStopping).** The resource
  is going, so waiting there is an error.
- **In order.** Handlers run in the order they were registered, the resources in the order they
  started. Each runs until it ends or first waits, then the next one starts.
- **An error stays in its handler.** It is logged with the resource, the hook and the traceback,
  and the other handlers still run.
- **A player who leaves ends the wait quietly.** A handler waiting on something of a player who
  left ends with one line in the debug log, not an error.

## Hooks that ask

Eight hooks are questions: the server asks before it lets something happen. A handler that returns
`false`, or calls [`Event.Cancel()`](ref:function/Event.Cancel), refuses; any other result, or
none, allows.

| Hook | What a refusal does |
| --- | --- |
| [`Vehicle.OnProposed`](ref:hook/Vehicle.OnProposed) | A car a player drove off in from the streets stays theirs alone; it is not shared. |
| [`Vehicle.OnEntering`](ref:hook/Vehicle.OnEntering) | The player does not get the seat. |
| [`Pickup.OnPickingUp`](ref:hook/Pickup.OnPickingUp) | The player does not get the pickup. |
| [`Streets.OnProposed`](ref:hook/Streets.OnProposed) | A pedestrian or car of a player's streets is kept out of the shared streets. |
| [`Player.OnAmmoChanging`](ref:hook/Player.OnAmmoChanging) | Rounds the game's own world gave a player are taken back. This one needs a `true`: silence refuses. |
| [`Player.OnMoneyChanging`](ref:hook/Player.OnMoneyChanging) | A change a player's game made to its own money is not taken; the server's balances stay. |
| [`Player.OnDamaged`](ref:hook/Player.OnDamaged) | The hit, explosion or fire does not hurt the player: their health stays, and no game shows it. |
| [`Player.OnConnecting`](ref:hook/Player.OnConnecting) | The connecting player is not let in; their launcher shows the server's general words. [Letting players in](joining.md) has the rest: holds, queues and your own text. |

```lua
Vehicle.OnEntering(function(vehicle, player, seat)
    if seat == -1 and not player:IsAdmin() then
        return false
    end
end)
```

```lua
local spawn = Vector3(-990.0, -2700.0, 20.0)

Vehicle.OnProposed(function(player, proposal)
    if proposal.position:Distance(spawn) < 30.0 then
        return false
    end
end)
```

```lua
Player.OnDamaged(function(player, hit)
    if player:GetTeam() == 'admins' then
        Event.Cancel()
    end
end)
```

- One refusal is enough, and every handler still runs.
- `Event.Cancel()` and `return false` do the same in a hook that asks. In a hook that does not
  ask it is an error.
- **The answer is what the handler returns before it first waits.** A handler that waits first
  has allowed (the debug log says so). Decide at once, then wait if there is more to do.
- The server waits for the answers, so keep these handlers short.

## Every hook

Each hook's page tells what its handler gets and when it runs.

| Hook | Handler | Page |
| --- | --- | --- |
| [`Player.OnJoining`](ref:hook/Player.OnJoining) | `fn(player)` | [Players](players.md) |
| [`Player.OnSpawned`](ref:hook/Player.OnSpawned) | `fn(player)` | [Players](players.md) |
| [`Player.OnLeft`](ref:hook/Player.OnLeft) | `fn(player, reason)` | [Players](players.md) |
| [`Player.OnDamaged`](ref:hook/Player.OnDamaged) (asks) | `fn(player, hit)` | [Fights](fights.md) |
| [`Player.OnDied`](ref:hook/Player.OnDied) | `fn(player, death)` | [Fights](fights.md) |
| [`Player.OnCarried`](ref:hook/Player.OnCarried) | `fn(carrier, carried)` | [Players](players.md#carrying-another-player) |
| [`Player.OnCarryEnded`](ref:hook/Player.OnCarryEnded) | `fn(carrier, carried, reason)` | [Players](players.md#carrying-another-player) |
| [`Player.OnSightGained`](ref:hook/Player.OnSightGained) | `fn(viewer, target)` | [Visibility](visibility.md#hearing-who-comes-into-view) |
| [`Player.OnSightLost`](ref:hook/Player.OnSightLost) | `fn(viewer, target)` | [Visibility](visibility.md#hearing-who-comes-into-view) |
| [`Player.OnShot`](ref:hook/Player.OnShot) | `fn(player, shot)` | [Fights](fights.md) |
| [`Player.OnAimingAt`](ref:hook/Player.OnAimingAt) | `fn(player, target, previous)` | [Fights](fights.md) |
| [`Player.OnHeldWeaponChanged`](ref:hook/Player.OnHeldWeaponChanged) | `fn(player, weapon, previous)` | [Weapons and ammunition](weapons-and-ammunition.md#the-weapon-in-hand) |
| [`Player.OnMoneyChanged`](ref:hook/Player.OnMoneyChanged) | `fn(player, change)` | [Money](money.md) |
| [`Player.OnAmmoChanged`](ref:hook/Player.OnAmmoChanged) | `fn(player, change)` | [Weapons and ammunition](weapons-and-ammunition.md) |
| [`Player.OnAmmoChanging`](ref:hook/Player.OnAmmoChanging) (asks) | `fn(player, change)` | [Weapons and ammunition](weapons-and-ammunition.md) |
| [`Player.OnMoneyChanging`](ref:hook/Player.OnMoneyChanging) (asks) | `fn(player, change)` | [Money](money.md) |
| [`Entity.OnCreated`](ref:hook/Entity.OnCreated) | `fn(entity, creator)` | [Vehicles](vehicles.md) |
| [`Entity.OnRemoved`](ref:hook/Entity.OnRemoved) | `fn(entity, reason)` | [Vehicles](vehicles.md) |
| [`Entity.OnSimulatorChanged`](ref:hook/Entity.OnSimulatorChanged) | `fn(entity, simulator, previous)` | [Vehicles](vehicles.md) |
| [`Vehicle.OnProposed`](ref:hook/Vehicle.OnProposed) (asks) | `fn(player, proposal)` | [Vehicles](vehicles.md) |
| [`Vehicle.OnEntering`](ref:hook/Vehicle.OnEntering) (asks) | `fn(vehicle, player, seat)` | [Vehicles](vehicles.md) |
| [`Vehicle.OnEntered`](ref:hook/Vehicle.OnEntered) | `fn(vehicle, player, seat, fromSeat)` | [Vehicles](vehicles.md) |
| [`Vehicle.OnLeft`](ref:hook/Vehicle.OnLeft) | `fn(vehicle, player, seat)` | [Vehicles](vehicles.md) |
| [`Vehicle.OnPedLeft`](ref:hook/Vehicle.OnPedLeft) | `fn(vehicle, ped, seat)` | [Vehicles](vehicles.md) |
| [`Vehicle.OnDestroyed`](ref:hook/Vehicle.OnDestroyed) | `fn(vehicle)` | [Vehicles](vehicles.md) |
| [`Ped.OnDamaged`](ref:hook/Ped.OnDamaged) | `fn(ped, hit)` | [Peds and objects](peds-and-objects.md) |
| [`Ped.OnDied`](ref:hook/Ped.OnDied) | `fn(ped, death)` | [Peds and objects](peds-and-objects.md) |
| [`Ped.OnTaskEnded`](ref:hook/Ped.OnTaskEnded) | `fn(ped, task, number)` | [Peds and objects](peds-and-objects.md) |
| [`Pickup.OnPickingUp`](ref:hook/Pickup.OnPickingUp) (asks) | `fn(pickup, player)` | [Peds and objects](peds-and-objects.md) |
| [`Pickup.OnCollected`](ref:hook/Pickup.OnCollected) | `fn(pickup, player)` | [Peds and objects](peds-and-objects.md) |
| [`Pickup.OnRespawned`](ref:hook/Pickup.OnRespawned) | `fn(pickup)` | [Peds and objects](peds-and-objects.md) |
| [`Streets.OnProposed`](ref:hook/Streets.OnProposed) (asks) | `fn(player, proposal)` | [Streets](streets.md) |
| [`World.OnExplosion`](ref:hook/World.OnExplosion) | `fn(explosion)` | [Explosions and fire](explosions-and-fire.md) |
| [`World.OnProjectile`](ref:hook/World.OnProjectile) | `fn(player, projectile)` | [Explosions and fire](explosions-and-fire.md) |
| [`World.OnFire`](ref:hook/World.OnFire) | `fn(fire)` | [Explosions and fire](explosions-and-fire.md) |
| [`Bucket.OnClosed`](ref:hook/Bucket.OnClosed) | `fn(bucket)` | [Routing buckets](routing-buckets.md) |
| [`Key.OnPressed`](ref:hook/Key.OnPressed) | `Key.OnPressed(key, fn(player))` | [In-game functions](in-game-functions.md) |
| [`Key.OnReleased`](ref:hook/Key.OnReleased) | `Key.OnReleased(key, fn(player))` | [In-game functions](in-game-functions.md) |
| [`Nui.OnCallback`](ref:hook/Nui.OnCallback) | `Nui.OnCallback(name, fn(player, data))` | [Pages](pages.md) |
| [`Command.OnReply`](ref:hook/Command.OnReply) | `fn(player, text)` | [Commands](commands.md) |
| [`Resource.OnStarted`](ref:hook/Resource.OnStarted) | `fn(name)` | [Resources together](resources-together.md) |
| [`Resource.OnStopping`](ref:hook/Resource.OnStopping) | `fn(name)` | [Resources together](resources-together.md) |
| [`Server.OnTick`](ref:hook/Server.OnTick) | `fn(elapsedMs)` | [Threads and timers](threads-and-timers.md) |

Inside an in-game function, two hooks of its own hear the server and the page:
[`Server.OnMessage`](ref:hook/Server.OnMessage@ingame) and
[`Nui.OnCallback`](ref:hook/Nui.OnCallback@ingame). Their handlers cannot wait. See
[In-game functions](in-game-functions.md).

## A resource's own events

Hooks are the server's. What happens in a resource (a race finished, a player paid) is the
resource's own event: [`Event.Emit(name, ...)`](ref:function/Event.Emit) raises it, and
[`Event.On(name, fn)`](ref:function/Event.On) hears it, in this resource and every other.

```lua
Event.On('race:finished', function(player, timeMs)
    print(player.Name .. ' finished in ' .. timeMs .. ' ms')
end)

Command.Register('finish', function(player)
    if not player then return end
    Event.Emit('race:finished', player, 61500)
end)
```

- **Names** are 1 to 64 characters. Name them `resource:what` (`bank:paid`), so two resources'
  events do not meet. No event name belongs to the server.
- **Delivered at the next server tick**, not inside the call, to every resource that hears the
  name, this one included, in the order the resources started. At most 256 events wait for the
  next tick; one more raises.
- **The handler** gets what was emitted, runs as a thread and may wait, as a hook's does.
  `Event.On` returns a `Handler`, and it counts toward the 256.
- **Values cross** as for exports: numbers, strings, booleans, vectors and tables are copied; an
  API object arrives as the hearing resource's object for the same thing; a function can be
  called back but cannot wait. A value that cannot cross (a `Timer`, a `Handler`) raises in the
  script that emits it. See [Resources together](resources-together.md).
- **Who emitted it.** In the handler, [`Resource.GetCaller()`](ref:function/Resource.GetCaller)
  names the resource that emitted the event (this one's own name for its own). Any resource can
  emit any name, so a handler that trusts an event checks it. See
  [Who is calling](resources-together.md#who-is-calling).
- **Cancelling.** A handler that calls [`Event.Cancel()`](ref:function/Event.Cancel) before it
  first waits stops the event there: no handler after it hears it, in this resource or in the
  resources started after it. What a handler returns is ignored, and the resource that emitted
  the event is not told: it was emitted for the next tick.

```lua
Event.On('shop:buy', function(player, item)
    if item == 'rocket' then
        Event.Cancel()
    end
end)

Event.On('shop:buy', function(player, item)
    print(player.Name .. ' bought ' .. item)
end)
```

## What reaches what

Events stay on the server, between resources. Nothing reaches a player's game or a page through
an event:

| From | To | With |
| --- | --- | --- |
| A server script | Another resource | [`Event.Emit`](ref:function/Event.Emit), or an [export](resources-together.md) |
| A server script | A page | [`Nui.Send(player, data)`](ref:function/Nui.Send) |
| A page | A server script | [`Nui.call(name, data)`](ref:page/call) in the page, heard by [`Nui.OnCallback(name, fn)`](ref:hook/Nui.OnCallback) |
| A server script | A running in-game function | [`task:Send(data)`](ref:method/Task:Send), heard by [`Server.OnMessage(fn)`](ref:hook/Server.OnMessage@ingame) |
| An in-game function | A server script | [`Server.Report(data)`](ref:function/Server.Report@ingame), heard by [`task:OnReport(fn)`](ref:method/Task:OnReport) |
| An in-game function | Its page | [`Nui.Send(data)`](ref:function/Nui.Send@ingame); the page's `Nui.call` is heard by [`Nui.OnCallback`](ref:hook/Nui.OnCallback@ingame) in the game |

See [Pages](pages.md) and [In-game functions](in-game-functions.md).
