---
title: Security
description: What a server may and may not do in players' games, what a player can fake, and how to write resources that cannot be cheated.
audience: developers
order: 18
section: Going further
---

# Security

Two kinds of trust matter when you write a resource:

1. **Players trust ROME VI, not your server.** They join servers run by strangers. ROME VI
   protects their computer from every server, yours included.
2. **Your server trusts nobody's game.** A player controls their own game. Anything that comes
   from it can be faked.

## What a server may do in a player's game

Inside the game, the server is in charge. Your resources can:

- place and move the player, and decide when others see them;
- run any named native of the game, with any arguments;
- show their pages over the game and take the keyboard and mouse for them;
- run their in-game functions in the game;
- with `legacy_client_scripts 'yes'`, run Lua client scripts in the game.

So a server can make its own session unpleasant: kill the player, cover the screen. The
player's answer is to leave, and leaving is always possible.

## What a server may not do

| It cannot | Because |
| --- | --- |
| Run its own machine code in the game | Natives are looked up by name in a table; Lua runs in a sandbox; pages run in a separate program |
| Call a native the reference does not name | Unnamed natives and bare hashes are refused, and so are the two known to crash |
| Hand the game a memory address | Numbers are cut to 32 bits, and the game keeps the memory a 32-bit number could reach empty (see [Natives](natives.md#numbers-memory-and-why-some-calls-are-refused)) |
| Read or write the player's files, start programs, open connections from Lua | The Lua sandbox has no `io`, `os`, `debug`, `package`, `require`, `load` and the rest |
| Freeze the game or eat its memory from Lua | 16 MiB a resource, 100,000 instructions a run, 2 ms a frame for all Lua together |
| Let one resource read another's state | One Lua state per resource; a page is a site of its own |
| Reach files, devices, the clipboard or the network through a page | The page program is locked down, and reaches only the sites `ui_sites` lists |
| Keep anything after the player leaves | Pages, queued natives and Lua states end with the session |
| See the player's telemetry | It goes straight from the game to ROME VI, never through the server |

### Limits

The guard around each native catches the common crash: a bad pointer, a wrong handle. It does
not catch a native that never returns or damages the game's memory without faulting. Which
natives can reach outside the game (files, network) has not been reviewed one by one.

On Linux and the Steam Deck (Wine or Proton), the operating system's locks around the page
program are not there, and more memory below 4 GiB is in use. The
engine's own rules and the checks on numbers still hold.

## What a player can fake

Anything their game sends:

- an in-game function's **reports** and results;
- a **page callback**'s data;
- the answer to a native (`AwaitNative`, callbacks);
- a **key** press;
- with legacy client scripts, every **net event**.

What the server decides itself, a player cannot fake: hits and damage (the server judges them
and computes the amount), seats, pickups, who simulates what, where a spawn goes, and what is
in your scripts' tables and database.

## Rules for resources

**Decide on the server.** Money, items, permissions, prices and positions are decided in the
server script, from what the server knows.

**Check every callback and report.** Treat the data as a request, never as a fact:

```lua
RegisterNUICallback('buy', function(data, cb)
    local player = source
    local item = Items[tostring(data.item)]                  -- our table, not the page's price
    if not item then return cb({ ok = false }) end

    local at = GetEntityCoords(player)                        -- the server's own idea of where they are
    if not at or #(at - SHOP) > 5.0 then return cb({ ok = false }) end

    if not takeMoney(player, item.price) then return cb({ ok = false }) end
    giveItem(player, item)
    cb({ ok = true })
end)
```

**Check permissions with ACEs.** For staff actions, use a restricted command or
`IsPlayerAceAllowed(player, 'your.permission')`. Never trust a page's "is admin" flag.

**Limit rates.** A player can press a key or click a button as fast as their game allows (60
callbacks a second). Keep a timestamp per player:

```lua
local lastAction = {}

local function tooSoon(player, ms)
    local now = GetGameTimer()
    if lastAction[player] and now - lastAction[player] < ms then return true end
    lastAction[player] = now
    return false
end

AddEventHandler('playerDropped', function() lastAction[source] = nil end)
```

**Escape what players write.** Text one player typed and your page shows to others (chat, names,
notes) must be inserted as text (`element.textContent = text`), never as HTML
(`innerHTML`). Otherwise one player can run script in everyone's page.

**Keep SQL parameters positional.** Always `?` with a values list, never text pasted into the
query.

**Use account ids for saved data.** `account:<id>`, `GetPlayerIdentifier(player, 0)`, is tied
to the player's ROME VI account. A player name can change and is not unique.

**Use the shared world.** Vehicles from `CreateVehicle` are shared and owned by the server. What
a native creates in one player's game exists there only, and that player controls it.

## Outgoing HTTP from server scripts

Server scripts can call web services with
[`PerformHttpRequest`](ref:function/PerformHttpRequest). This is your server talking, from your
machine, not a player's game: in-game functions and legacy client scripts have no network at
all.

- **Any `http://` or `https://` address**, the server's own network and `localhost` included,
  because the scripts are yours. A resource you did not write can call anything your server can
  reach: read a resource before you run it, as you would any program.
- **Keep secrets out of scripts.** Put webhook URLs and API keys in `server.cfg` variables
  (`set logs_webhook "https://..."`, read with `GetConvar`), not in files you share.
- **Answers are input.** A web service's answer can be wrong or hostile: check what you decode
  before you act on it, as for a page callback.
- **Limits** keep a script from tying the server up: 30 seconds a request, 16 MiB an answer, 5
  redirects, 32 requests out at once per resource. The requests run beside the server, and their
  callbacks run in the resource's own ticks.
- **Logs** name the method and host of a failed request, at debug level, never the path or
  query, where tokens usually are.

## Legacy client scripts

Everything a legacy client script does happens in the player's game, so the player can change
it. Port it to the server; until then, treat each of its net events like a callback: check
everything. See [Porting](porting.md).

## Further reading

The server package's `docs/framework/SECURITY.md` lists every rule, where it is enforced, and
what it does not cover.
