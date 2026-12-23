---
title: Anti-cheat
description: React to a player's flag, report what only your resource knows, set tripwires, and exempt players your scripts let fly.
audience: developers
order: 8
section: Going further
---

# Anti-cheat

The server holds a **flag** against a player it was given reason to doubt: a category
(`'movement'`, `'combat'`, `'entity'`, `'economy'`, `'protocol'`, `'integrity'`,
`'environment'`, `'resource'`) and a state (`'watch'`, `'suspect'`, `'confirmed'`). With
[`AntiCheat`](ref:class/AntiCheat) a resource reads flags, reacts to them, adds what only it can
know, and tells the anti-cheat what it lets players do.

It never says what led to a flag. Don't tell a player that they have one.

By default a server only records and raises no flags; its owner switches with
`mode = "live"` under `[anticheat]`.

## React to a flag

```lua
AntiCheat.OnFlag(function(player, flag)
    if flag.state ~= 'suspect' then return end
    for _, admin in ipairs(Player.All()) do
        if admin:IsAdmin() then
            admin:Notify(player.Name .. ' is suspect: ' .. flag.category)
        end
    end
end)
```

The hook runs before the server does what its owner set for the state, which for `'confirmed'` is
a ban unless they chose otherwise. `AntiCheat.GetFlag(player, 'movement')` reads one at any time,
and `AntiCheat.GetFlags(player)` all of them.

## Report what only your resource knows

Your shop knows its prices; the server does not. When a page asks for something it never
offers, say so:

```lua
local PRICES = { water = 5, bread = 8 }

Nui.OnCallback('buy', function(player, data)
    local item = type(data) == 'table' and data.item
    if not PRICES[item] then
        AntiCheat.Report(player, 'unknown item', { details = { item = tostring(item):sub(1, 64) } })
        return false
    end
    return true
end)
```

Refuse first, then report. A report alone puts a player on `'watch'` at most, however sure
you say you are, until the server's owner trusts your resource with more
(`anticheat_trust_strong`, `anticheat_trust_proof`). Report what an honest player's page cannot do.
A slow connection, a double click or an old page is not a cheat.

## Tripwires

A cheat's user often tries every callback name they find or guess. Give them one your page never
calls:

```lua
AntiCheat.SetTripwire('addMoney')
```

No file of your page may contain the name. Whoever calls it was not using your page, and the call
is a report about them.

## Exempt what your scripts allow

What the script API does needs nothing from you. `player:Teleport`, `player:SetInvincible`,
`player:SetFrozen`, `player:Carry`, `vehicle:SetVelocity`, a native you run with `player.Native`
and an in-game function whose code names such natives are all known to come from you, for as long as
they last.

Exempt a player when your script lets them do something in another way. Flying for admins, for
example:

```lua
local flying = {}

Command.Register('noclip', function(player)
    if not player or not player:IsAdmin() then return 'Admins only.' end
    local exemption = flying[player.Id]
    if exemption and exemption:IsActive() then
        exemption:End()
        flying[player.Id] = nil
        return 'You walk again.'
    end
    flying[player.Id] = AntiCheat.Exempt(player, 'movement')
    return 'You fly.'
end)
```

A zone where everyone may fly:

```lua
local zone = Area.CreateSphere(Vector3(-990.0, -2700.0, 100.0), 200.0)
AntiCheat.ExemptArea(zone, 'flight')
```

And a boost that lasts ten seconds:

```lua
Command.Register('boost', function(player)
    AntiCheat.Exempt(player, 'speed', { duration = 10000 })
end)
```

An exemption speaks to the anti-cheat alone. The server's own rules go on: a player it would not
believe to be somewhere is still not shown there, unless your resource moved them. Exempt as little
as you need, for as short as you need it: `'speed'` rather than `'all'`, and end it with
`exemption:End()`. It ends by itself when the player leaves or your resource stops.

## Clear a flag

An admin menu may clear flags once the owner allows its resource to:

```toml
[permissions.resource.adminmenu]
allow = ["anticheat.clear"]
```

```lua
Command.Register('clearflags', function(admin, args)
    if not admin or not admin:IsAdmin() then return 'Admins only.' end
    local player = Player.Get(tonumber(args[1]) or 0)
    if not player then return 'No such player.' end
    return AntiCheat.Clear(player) and 'Cleared.' or 'They have no flag.'
end)
```

Clearing a flag does not lift a ban.
