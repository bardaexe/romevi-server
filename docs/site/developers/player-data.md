---
title: Player data
description: Values the server keeps about each player and every resource shares. Setting and reading them, saving them on this server across visits per portal account, and hearing every change.
audience: developers
order: 17
section: The shared world
---

# Player data

Each player on your server can carry **data**: named values your resources set and read, such as
a job, a rank, a gang or a level. The server keeps them, not the player's game: one resource sets
`job`, and every other resource reads the same `job` for that player at once, without events
between them. Nothing of it reaches the player's game unless a resource sends it.

A value can also be **saved**: the server keeps it in its own database under the player's portal
account (another server has its own), and the player has it again when they next join, after
restarts too. Whether a value is saved is decided each time it is set.

```lua
Command.Register('hire', function(player)
    if not player then return end
    player:SetData('job', 'mechanic', { persist = true })
    print(player.Name, 'is now a', player:GetData('job'))
end)
```

## Setting and reading

| Method | Returns | What it does |
| --- | --- | --- |
| [`player:SetData(key, value, options?)`](ref:method/Player:SetData) | `boolean, reason?` | Sets `key` to `value`; `nil` removes it. `{ persist = true }` saves it for their account. |
| [`player:GetData(key)`](ref:method/Player:GetData) | `any` | The value, or `nil` when there is none. |
| [`player:GetAllData()`](ref:method/Player:GetAllData) | `table` | Every key and its value. |
| [`player:IsDataPersisted(key)`](ref:method/Player:IsDataPersisted) | `boolean` | Whether the value of `key` is saved for their account. |
| [`player:ClearData(key?)`](ref:method/Player:ClearData) | `boolean, reason?` | Removes `key`, or with no key every value, saved ones included. |

- A key is a string of 1 to 64 bytes.
- A value is anything [`Json.Encode`](ref:function/Json.Encode) takes: a string, a number, a
  boolean, or a table of those, up to 64 KiB as JSON. Vectors become tables of their fields; an
  API object in it is an error (keep its id instead). What you read back is a copy: change it,
  then set it again.
- A player has at most 256 keys. One more is refused with [`'limit'`](ref:reason/limit), and
  nothing changes.
- A player who left is refused with [`'gone'`](ref:reason/gone).

## Saving

`{ persist = true }` saves the value for the player's portal account
([`player.Account`](ref:property/Player.Account)) on this server, in the server's own database.
The next time that account joins, the value is there before
[`Player.OnJoining`](ref:hook/Player.OnJoining) runs.

**The latest setting of a key decides.** Set a saved key again without `persist` and the value is
no longer saved: it stays for this visit and is gone at the next one. Set it again with
`persist = true` to save it once more.

```lua
Command.Register('quitjob', function(player)
    if not player then return end
    -- Saved: the player is a mechanic on every visit.
    player:SetData('job', 'mechanic', { persist = true })
    -- For this visit only: the saved job is forgotten.
    player:SetData('job', 'unemployed')
end)
```

- A player who joined without a portal account keeps values for their visit, but a value set
  with `persist = true` is refused with [`'no-account'`](ref:reason/no-account). A server that
  requires the portal has no such players.
- Values that are not saved go when the player leaves.
- Removing a key with `nil`, or [`player:ClearData()`](ref:method/Player:ClearData), removes it
  from the database too.

## Hearing changes

[`Player.OnDataChanged`](ref:hook/Player.OnDataChanged) runs in every resource after each change,
whichever resource made it: `fn(player, change)`, where `change` has the `key`, the new `value`
(`nil` when removed), the `old` value, whether it is `persisted`, and the `resource` that changed
it. A setting that changes nothing (the same value, saved the same way) is not heard. Values a
player brings back from the database when they join are not heard as changes: read them in
[`Player.OnJoining`](ref:hook/Player.OnJoining).

```lua
Player.OnDataChanged(function(player, change)
    if change.key == 'job' then
        Nui.Send(player, { job = change.value })
    end
end)
```

## Showing it on a page

The data stays on the server. To show it, send it to the player's page with
[`Nui.Send`](ref:function/Nui.Send) when it changes, as above, and when the page asks:

```lua
Nui.OnCallback('profile', function(player)
    return player:GetAllData()
end)
```

Vehicles, peds, objects and pickups carry data the same way, for as long as they are in the
world: see [Entity data](entity-data.md).

## Who may change it

Only your resources set data: a player's game cannot. Every resource on the server reads and sets
every key, so agree on key names between your resources, for example by starting each with the
resource's name (`garage.slots`) for values only one resource should change.
