---
title: Personal vehicles
description: Vehicles players own with the PersonalVehicle class - giving, calling, delivering and putting them away, their state and your own data, who may enter, keeping them over restarts or in your own database, and what the game's own personal vehicles are.
audience: developers
order: 20
section: The shared world
---

# Personal vehicles

A [`PersonalVehicle`](ref:class/PersonalVehicle) is a vehicle a player owns. The server keeps it by
the player's portal account: its model, plate, parts, damage, fuel and your own data are there after
it was put away, after its owner left and after a restart.

```lua
Command.Register('givebus', function(player)
    local personal, why = PersonalVehicle.Add(player, { model = 'airbus', name = 'Tour bus', plate = 'TOUR 1' })
    if not personal then return player:Notify('No new bus: ' .. why) end
    personal:SetAccess('owner')
    personal:ShowOnMap()
    personal:Call()
end)
```

The server package's example resource `garage` is a small garage built this way: `/givecar`, `/cars`,
`/callcar` and `/storecar`.

Personal vehicles are built on the server and have not been tried by players yet.

## Give one and find it

| Call | What it does |
| --- | --- |
| [`PersonalVehicle.Add(owner, options)`](ref:function/PersonalVehicle.Add) | A new vehicle, put away. The options are `model`, `name`, `plate`, `parts`, `data`, `state` and `persist` |
| [`PersonalVehicle.AddFrom(owner, vehicle, options)`](ref:function/PersonalVehicle.AddFrom) | A vehicle that stands in the world becomes theirs and stays where it is |
| [`PersonalVehicle.GetOf(owner)`](ref:function/PersonalVehicle.GetOf) | Everything an owner has |
| [`PersonalVehicle.Get(id)`](ref:function/PersonalVehicle.Get), [`PersonalVehicle.All()`](ref:function/PersonalVehicle.All) | One by its id, or all of them |
| [`PersonalVehicle.FromVehicle(vehicle)`](ref:function/PersonalVehicle.FromVehicle) | Whose vehicle this is, or nil |
| [`personal:SetOwner(owner)`](ref:method/PersonalVehicle:SetOwner), [`personal:Remove()`](ref:method/PersonalVehicle:Remove) | Give it to somebody else, or take it away for good |

An owner is a `Player`, or a portal account (`player.Account`) for somebody who is not on the server.
Every resource sees the same vehicles.

An owner has at most 100 vehicles, and 10 of them out at once. Past that, `Add` answers
`nil, 'full'` and `Spawn` `nil, 'many-out'`.

## Take it out and put it away

| Call | What it does |
| --- | --- |
| [`personal:Spawn(position, heading)`](ref:method/PersonalVehicle:Spawn) | Takes it out at a place, at once |
| [`personal:Call()`](ref:method/PersonalVehicle:Call) | Brings it beside its owner |
| [`personal:Deliver(position, heading)`](ref:method/PersonalVehicle:Deliver) | Brings it to a place |
| [`personal:Store()`](ref:method/PersonalVehicle:Store) | Puts it away as it stands now |
| [`personal:ShowOnMap(options)`](ref:method/PersonalVehicle:ShowOnMap) | Shows it on its owner's map while it is out |

`Call` and `Deliver` ask every resource first and answer with a promise. An empty vehicle that stands
somewhere else is moved; nobody is thrown out of one that is in use (`occupied`).

```lua
-- Bringing a car costs 50 dollars, and none comes to somebody in handcuffs.
PersonalVehicle.OnCalling(function(personal, how)
    local owner = personal:GetOwner()
    if not owner or owner:GetData('cuffed') or not owner:RemoveCash(50) then return false end
end)
```

While it is out it is an ordinary shared vehicle, and [`personal:GetVehicle()`](ref:method/PersonalVehicle:GetVehicle)
gives it. Everything on [Vehicles](vehicles.md) works on it.

The server puts a vehicle away by itself when its owner left and nobody sits in it. A wrecked one is
no longer out: [`personal:Repair()`](ref:method/PersonalVehicle:Repair) makes it whole, and it can be
called again. After a restart every vehicle is put away; `GetPosition` still says where it was.

## Its state and your own data

[`personal:GetState()`](ref:method/PersonalVehicle:GetState) gives engine and body health, fuel, dirt,
the lock, whether it is a wreck, and which doors, tyres and windows are broken. While the vehicle is
out this is at most a second old. `SetState`, `SetPlate` and `SetParts` change it whether it is out
or not. Paint, liveries and wheels are parts. What the owner bought in the game's own shops is kept
with the vehicle too, and is on it when it comes out again.

`personal:SetData(key, value)` keeps values of your own with it. The server does not know what lies in
the game's own trunk, so a trunk is such a value too:

```lua
local personal = PersonalVehicle.All()[1]
personal:SetData('trunk', { water = 2, tools = 1 })
local trunk = personal:GetData('trunk')
```

## Who may enter

[`personal:SetAccess(who)`](ref:method/PersonalVehicle:SetAccess) takes `'everyone'` (as it starts),
`'owner'`, or a list of players and accounts. The server refuses the seat to anybody else. A locked
vehicle stays locked for its owner too; unlock it with `vehicle:SetLocked(false)`.

## Use your own database

Give `persist = false` and the server does not keep the vehicle. It goes when its owner leaves, and
[`PersonalVehicle.OnRemoved`](ref:hook/PersonalVehicle.OnRemoved) hands you everything about it:

```lua
local function loadCars(account) return {} end      -- your own query
local function saveCar(id, info) end                -- your own query

Player.OnJoining(function(player)
    -- Heard again when their game reconnects: their vehicles are still here then.
    if #PersonalVehicle.GetOf(player) > 0 then return end
    for _, row in ipairs(loadCars(player.Account)) do
        PersonalVehicle.Add(player, {
            model = row.model, plate = row.plate, state = row.state, data = { row = row.id }, persist = false,
        })
    end
end)

PersonalVehicle.OnRemoved(function(personal, info, reason)
    if not info.persist then saveCar(info.data.row, info) end
end)
```

When the server stops, no `OnRemoved` comes: save the vehicles of `PersonalVehicle.All()` in
[`Resource.OnStopping`](ref:hook/Resource.OnStopping) too. A player without a portal account (on a
development server) only ever has vehicles that are not kept.

## The game's own personal vehicles

The game has personal vehicles of its own, with a call prompt, a phone entry and towing. They are
items of the story character, handed out by the story's scripts. Those scripts do not run on a
server, and the game has no function that gives them other vehicles. So `PersonalVehicle` does not
fill the game's own menus: offer it in a [menu](interactions-and-menus.md), on a [page](pages.md) or
with a [command](commands.md). The map icon is the game's own picture for a personal car.

`game.personal_vehicles = false` in `server.toml` (or `SetGameSystem('personal_vehicles', false)`)
takes away what is left of the game's own offers. It changes nothing about the vehicles on this page.
