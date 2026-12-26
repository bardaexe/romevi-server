---
title: Street events of the game
description: The game's own muggings, accidents and strangers from a resource with WorldEvent. Hear of them, refuse them, keep places free of them, pay who helped.
audience: developers
order: 24
section: The shared world
---

# Street events of the game

The game has street events of its own: a mugging at a cash machine, a crash, a stranger who needs a
ride. One player's game runs each event, and the server keeps it: who hosts it, the people and cars
it made, who takes part. [`WorldEvent`](ref:class/WorldEvent) is how a resource sees them.

**Not yet active.** No street event starts on a server yet, whatever the owner's settings say. You
can write a resource against this page already; its hooks are heard once events come. What the owner
sets, and which events there are, is in [Street events of the game](../owners/world-events.md).

## Hearing of them

```lua
WorldEvent.OnStarted(function(event)
    print(event.Name, 'begins near', event:GetHost().Name)
end)

WorldEvent.OnEnded(function(event, reason)
    print(event.Name, 'is over:', reason)
end)
```

An event says what it is ([`event.Name`](ref:property/WorldEvent.Name), the game's own name, and
[`event.Kind`](ref:property/WorldEvent.Kind): `'crimes'`, `'encounters'`, `'police'`,
`'robberies'` or `'activities'`), and while it runs whose game hosts it, where it is, what it made
and who takes part:

| Method | Returns |
| --- | --- |
| [`event:GetHost()`](ref:method/WorldEvent:GetHost) | The player whose game runs it. |
| [`event:GetBucket()`](ref:method/WorldEvent:GetBucket) | Its routing bucket. |
| [`event:GetPosition()`](ref:method/WorldEvent:GetPosition) | The middle of what it made; where its host stood until there is anything. |
| [`event:GetEntities()`](ref:method/WorldEvent:GetEntities) | Its peds, vehicles and objects. |
| [`event:GetPlayers()`](ref:method/WorldEvent:GetPlayers) | Who has taken part. |
| [`event:IsRunning()`](ref:method/WorldEvent:IsRunning) | `false` once it is over; the others are nil or empty then. |

The reason an event ended is `'finished'` (its script came to its end), `'cancelled'`,
`'host-left'`, `'zone'` (it ran into a place kept free of events) or `'refused'` (a resource did not
let it start; [`WorldEvent.OnStarted`](ref:hook/WorldEvent.OnStarted) never ran for it).

## Refusing them

[`WorldEvent.OnStarting`](ref:hook/WorldEvent.OnStarting) is a hook that asks. Return `false` and
the event does not run; nobody but its host can have seen its first moment.

```lua
-- No events for a player on duty.
local onDuty = {}

WorldEvent.OnStarting(function(event, player)
    if onDuty[player] then return false end
end)
```

To keep one event off the server for good, name it once:

```lua
WorldEvent.SetAllowed('vehiclehitsquad', false)
```

[`WorldEvent.GetNames()`](ref:function/WorldEvent.GetNames) lists every event the server knows. A
whole kind is a [game system](game-systems.md), which you can set for one player or one routing
bucket:

```lua
Player.OnSpawned(function(player)
    player:SetGameSystem('world_events_crimes', false)
end)
```

[`event:Cancel()`](ref:method/WorldEvent:Cancel) ends one that runs. Its people and cars join the
street population where they are, so nothing disappears in front of a player.

## Places without events

```lua
WorldEvent.AddFreeZone('arena', Vector3(-990.0, -2700.0, 20.0), 200.0)
```

None starts in the sphere, and an event is cancelled when one of its people, cars or things gets
into it. The zone is your resource's own and goes when it stops;
[`WorldEvent.RemoveFreeZone(name)`](ref:function/WorldEvent.RemoveFreeZone) takes it back before.

## Who takes part, and what they get

[`WorldEvent.OnPlayerTookPart`](ref:hook/WorldEvent.OnPlayerTookPart) runs once for each player of
an event, when they first come within 15 metres of one of its own (`'near'`), hurt one of its
people or are hurt by one (`'hit'`), or sit in one of its cars (`'vehicle'`). The host counts like
anyone else.

```lua
-- Everyone who took part gets a bonus when the event comes to its end.
local helpers = {}

WorldEvent.OnPlayerTookPart(function(event, player)
    helpers[event.Id] = event:GetPlayers()
end)

WorldEvent.OnEnded(function(event, reason)
    for _, player in ipairs(helpers[event.Id] or {}) do
        if reason == 'finished' then player:AddCash(100) end
    end
    helpers[event.Id] = nil
end)
```

Cash the game itself hands a player who takes part counts as the event's, up to 30 seconds after
its end. Like all money the game hands out, it counts as the owner's
[`money.from_game`](ref:setting/money_from_game) says. The server pays it only up to the owner's `world_event_reward_limit` for each player and
event, and asks first: [`WorldEvent.OnRewarding`](ref:hook/WorldEvent.OnRewarding), then
[`Player.OnMoneyChanging`](money.md#refusing-what-the-game-does), whose `change.event` names the
event. To pay another amount, refuse and give it yourself:

```lua
WorldEvent.OnRewarding(function(event, player, reward)
    player:AddCash(reward.amount // 2)
    return false
end)
```

Weapons and items an event hands out are not rewards yet: they stay in that player's game.

## What a resource cannot do

An event's script belongs to the game. A resource cannot change what its people say or do, start an
event at a place, or show its button prompts and scenes to anyone but the host. The other players
see its people, cars and things, and can step in.
