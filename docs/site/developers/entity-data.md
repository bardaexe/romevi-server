---
title: Entity data
description: Values the server keeps on a vehicle, ped, object or pickup that every resource shares. Setting and reading them, hearing every change, and saving them yourself across restarts.
audience: developers
order: 17
section: The shared world
---

# Entity data

Every vehicle, ped, object and pickup on your server can carry **data**: named values your
resources set and read, such as the owner of a car, the fuel left in it, the shop a ped works in
or the loot in a crate. The server keeps them, not the players' games: one resource sets `owner`
on a car, and every other resource reads the same `owner` at once, without events between them.
Nothing of it reaches a player's game unless a resource sends it.

It works as [player data](player-data.md) does, with the same keys, values and limits, on the
[`Entity`](ref:class/Entity) class, so all four kinds have it.

```lua
Command.Register('rent', function(player)
    if not player then return end
    local car = Vehicle.Create('airbus', player:GetPosition())
    car:SetData('renter', player.Account)
    car:SetData('paidUntil', os.time() + 3600)
    print('Rented to', car:GetData('renter'))
end)
```

## Setting and reading

| Method | Returns | What it does |
| --- | --- | --- |
| [`entity:SetData(key, value)`](ref:method/Entity:SetData) | `boolean, reason?` | Sets `key` to `value`; `nil` removes it. |
| [`entity:GetData(key)`](ref:method/Entity:GetData) | `any` | The value, or `nil` when there is none. |
| [`entity:GetAllData()`](ref:method/Entity:GetAllData) | `table` | Every key and its value. |
| [`entity:ClearData(key?)`](ref:method/Entity:ClearData) | `boolean, reason?` | Removes `key`, or with no key every value. |

- A key is a string of 1 to 64 bytes.
- A value is anything [`Json.Encode`](ref:function/Json.Encode) takes: a string, a number, a
  boolean, or a table of those, up to 64 KiB as JSON. Vectors become tables of their fields; an
  API object in it is an error (keep its id instead, such as a player's
  [`Account`](ref:property/Player.Account) or an entity's [`Id`](ref:property/Entity.Id)). What
  you read back is a copy: change it, then set it again.
- An entity has at most 256 keys. One more is refused with [`'limit'`](ref:reason/limit), and
  nothing changes.
- An entity that left the world is refused with [`'gone'`](ref:reason/gone).
- What one resource set stays when that resource stops: the data belongs to the entity, not to
  the resource.

## Hearing changes

[`Entity.OnDataChanged`](ref:hook/Entity.OnDataChanged) runs in every resource after each change,
whichever resource made it: `fn(entity, change)`, where `change` has the `key`, the new `value`
(`nil` when removed), the `old` value and the `resource` that changed it. A setting that changes
nothing (the same value again) is not heard.

```lua
Entity.OnDataChanged(function(entity, change)
    if change.key == 'locked' and Vehicle.Is(entity) then
        print(entity, change.value and 'locked by' or 'unlocked by', change.resource)
    end
end)
```

## Data ends with the entity

An entity's data lasts as long as the entity. When it leaves the world (deleted, abandoned, its
resource stopped, a bucket closed), [`Entity.OnRemoved`](ref:hook/Entity.OnRemoved) still reads
its data, and then the data is gone: no `Entity.OnDataChanged` is heard for it, and the object
answers `nil` and an empty table from then on. A new entity never sees an old one's data, and
entities do not come back after the server restarts.

```lua
Entity.OnRemoved(function(entity, reason)
    local renter = entity:GetData('renter')
    if renter then
        print('The car rented to', renter, 'is gone:', reason)
    end
end)
```

## Saving it yourself

The server does not save entities or their data. To keep something across restarts, save it
under a key of your own with [`Storage`](ref:class/Storage), and put it on the new entity when
your resource makes it again:

```lua
local function park(car, plate)
    Storage.Set('garage.' .. plate, { model = car.Model, fuel = car:GetData('fuel') })
end

local function unpark(plate, position)
    local saved = Storage.Get('garage.' .. plate)
    if not saved then return nil end
    local car = Vehicle.Create(saved.model, position)
    car:SetData('fuel', saved.fuel)
    return car
end
```

## Who may change it

Only your resources set data: a player's game cannot, even the one that simulates the entity.
Every resource on the server reads and sets every key, so agree on key names between your
resources, for example by starting each with the resource's name (`garage.owner`) for values
only one resource should change.
