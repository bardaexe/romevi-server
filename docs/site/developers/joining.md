---
title: Letting players in
description: Bans, whitelists and queues. Player.OnConnecting, holding a player while they connect with your own words over their loading screen, refusing them with your own text, and the Arrival class.
audience: developers
order: 16
section: The shared world
---

# Letting players in: bans, whitelists and queues

Before a player has a seat on your server, your resources can decide on them. When their game
asks to join and passes the server's own checks (the server's key, the portal sign-in, the
server's bans and the launcher), resources hear
[`Player.OnConnecting`](ref:hook/Player.OnConnecting) with an [`Arrival`](ref:class/Arrival):
the player while they connect. A resource can:

- **let them in**: do nothing, or return nothing;
- **refuse them**: [`arrival:Refuse(message?)`](ref:method/Arrival:Refuse), and their launcher
  shows your message;
- **hold them**: [`arrival:Hold(message?, progress?)`](ref:method/Arrival:Hold) while it checks
  something or while they wait in a queue, then
  [`arrival:Allow()`](ref:method/Arrival:Allow) when they may come in.

While a resource holds them, their game keeps its loading screen up and shows your words over it
in a dark panel, with a percent below when you give a bar. A held player **has no player id
and takes no slot** of `sv_maxclients`: they are not in [`Player.All()`](ref:function/Player.All)
and nobody sees them. That is what lets a queue hold more players than the server has slots.

Without a handler of `Player.OnConnecting`, players join as they always did.

## The hook

`Player.OnConnecting` is a [hook that asks](events.md#hooks-that-ask). Its answer is what the
handler does **before it first waits**:

| Before its first wait, the handler... | Then |
| --- | --- |
| returns `false`, or calls [`Event.Cancel()`](ref:function/Event.Cancel) | They are refused with the general words, `This server did not let you in.` |
| calls `arrival:Refuse('...')` | They are refused with your words. |
| calls `arrival:Hold(...)` | They wait until this resource allows them (or refuses them). |
| none of these | This resource lets them in. |

`arrival:Hold` works only there, before the handler first waits; anywhere else it raises a Lua
error, because by then the player may already be in. So hold first, then wait for the database
or the web, then decide:

```lua
Player.OnConnecting(function(arrival)
    arrival:Hold('Checking your account...')
    Thread.Wait(500)
    arrival:Allow()
end)
```

A player is let in once **no resource holds them and none refused them**. Each resource that
holds lets go itself with `Allow()`. A resource that stops lets go of everyone it held. There is
no time limit on a hold: a queue may hold a player for hours.

`Player.OnConnecting` is heard again when a player whose seat was lost joins anew (their game
lost the connection for longer than the server keeps a seat, or the server restarted). It is not
heard when a game takes its seat back within that time.

## What an arrival is

| Entry | Gives |
| --- | --- |
| [`arrival.Name`](ref:property/Arrival.Name) | The name they will have. |
| [`arrival.Account`](ref:property/Arrival.Account) | Their portal account (`account:3f2a-77`); nil without one. |
| [`arrival:GetIdentifiers()`](ref:method/Arrival:GetIdentifiers) | Their identifiers, the account first, as a player's are. |
| [`arrival:IsAdmin()`](ref:method/Arrival:IsAdmin) | Whether they are in `group.admin`, by their identifiers: what `player:IsAdmin()` will say once they are in. |
| [`arrival:IsAllowed(object)`](ref:method/Arrival:IsAllowed) | Whether they are allowed an ACE object, by their identifiers, so staff can be let past a queue or a closed server. Rules written for `player.<id>` do not count yet: they have no id. |
| [`arrival:IsWaiting()`](ref:method/Arrival:IsWaiting) | True until they are let in, refused, or gone. |
| [`arrival:Hold(message?, progress?)`](ref:method/Arrival:Hold) | This resource holds them. `message` is 1 to 128 bytes; `progress` is 0 to 1, or nil for no bar. |
| [`arrival:SetMessage(message, progress?)`](ref:method/Arrival:SetMessage) | Changes what this resource shows them. Their game is told at most four times a second; the latest wins. |
| [`arrival:Allow()`](ref:method/Arrival:Allow) | This resource lets go. |
| [`arrival:Refuse(message?)`](ref:method/Arrival:Refuse) | They are not let in. Up to 256 bytes, shown by their launcher. Any resource may refuse, holding or not. |
| [`arrival:GetPlayer()`](ref:method/Arrival:GetPlayer) | The [`Player`](ref:class/Player) they became; nil before, and when refused. |
| [`Player.GetArrivals()`](ref:function/Player.GetArrivals) | Everyone connecting now, oldest first. |

`tostring(arrival)` is `Arrival 12 (Ana)`. There is one object per arrival, so arrivals work as
table keys. When several resources hold one player, the player sees the words and bar of the
resource that set them last.

`Hold`, `SetMessage` and `Allow` give `true`, or `false` and a reason:

- [`'full'`](ref:reason/full): from `Allow`, the server has no free seat, and **the hold
  stays**: call `Allow` again when a seat frees (`Player.OnLeft`). From `Hold`, the server
  already holds as many players as the owner's `connecting_max` (under `[players]`) allows (128 when not set; 0 turns
  holding off): the player is then decided by refusals alone.
- [`'gone'`](ref:reason/gone): they no longer wait (their game went away, or another resource
  refused them).

`SetMessage` and `Allow` raise a Lua error when this resource does not hold the player.

## How a wait ended

[`Player.OnConnectingEnded`](ref:hook/Player.OnConnectingEnded) tells you how a wait that a
resource held or refused ended: `'joined'` (heard just before
[`Player.OnJoining`](ref:hook/Player.OnJoining), and `arrival:GetPlayer()` gives the player),
`'refused'`, or `'left'` when their game went away while held. A queue uses it to drop the
players who closed their game. It is not heard for players nobody held or refused.

```lua
Player.OnConnectingEnded(function(arrival, outcome)
    print(arrival.Name, 'connecting ended:', outcome)
end)
```

## A ban list in the database

The server's own bans (the console's `ban`) are checked before your resources hear anything.
This one keeps a ban list of the resource's own, with a reason the player is shown:

```lua
Database.Execute('CREATE TABLE IF NOT EXISTS mybans (account TEXT PRIMARY KEY, reason TEXT)')

Player.OnConnecting(function(arrival)
    if not arrival.Account then return end
    arrival:Hold('Checking your account...')
    local reason = Database.Scalar('SELECT reason FROM mybans WHERE account = ?', { arrival.Account })
    if reason then
        arrival:Refuse('Banned: ' .. reason)
    else
        arrival:Allow()
    end
end)

Command.Register('myban', function(_, args)
    local player = args[1]
    Database.Execute('INSERT OR REPLACE INTO mybans (account, reason) VALUES (?, ?)',
        { player.Account, args[2] })
    player:Kick('Banned: ' .. args[2])
end, {
    restricted = true,
    params = { { name = 'target', type = 'player' }, { name = 'reason', type = 'text' } },
})
```

The player's launcher shows `Banned: <reason>`, and the kick shows
`You were removed from this server: Banned: <reason>`.

## A whitelist by account

```lua
local allowed = {
    ['account:3f2a-77'] = true,
    ['account:9c41-0b'] = true,
}

Player.OnConnecting(function(arrival)
    if not allowed[arrival.Account] then
        return arrival:Refuse('This server is whitelisted. Ask on our forum to join.')
    end
end)
```

A refusal needs no hold: it is decided at once.

## A queue with positions and priority

Players wait in order, those with priority before the others, and see their place. When a seat
frees, the first in the queue comes in.

```lua
local queue = {}
local priority = {
    ['account:3f2a-77'] = true,
}

local function place(arrival)
    if not priority[arrival.Account] then return #queue + 1 end
    for index, waiting in ipairs(queue) do
        if not priority[waiting.Account] then return index end
    end
    return #queue + 1
end

local function show()
    for position, arrival in ipairs(queue) do
        arrival:SetMessage(('Position %d of %d'):format(position, #queue), 1 - (position - 1) / #queue)
    end
end

local function letIn()
    while queue[1] do
        local ok, why = queue[1]:Allow()
        if not ok and why == 'full' then break end
        table.remove(queue, 1)
    end
    show()
end

Player.OnConnecting(function(arrival)
    if not arrival:Hold('Joining the queue...') then return end
    table.insert(queue, place(arrival), arrival)
    Thread.Create(letIn)
end)

Player.OnConnectingEnded(function(arrival, outcome)
    for index, waiting in ipairs(queue) do
        if waiting == arrival then
            table.remove(queue, index)
            break
        end
    end
    show()
end)

Player.OnLeft(function()
    letIn()
end)
```

- `Allow` on a full server answers `false, 'full'` and keeps the hold, so the queue keeps its
  first player until a seat frees.
- `Thread.Create(letIn)` runs after the handler, so the hold is in place before the queue moves.
- A player who closes their game leaves the queue through `'left'`.

## For the server owner

- [`sv_connecting_max`](ref:setting/sv_connecting_max) (0 to 2048, 128 when not set) is the most players held at once. The
  console's `status` counts them (`· 3 connecting`), and the debug log names every held player
  and the resources holding them once a minute.
- A held player is not on the server yet: `status` lists them only as a count, and the console's
  `kick` and `ban` work on players with a seat.
