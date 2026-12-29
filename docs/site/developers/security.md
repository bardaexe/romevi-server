---
title: Security
description: What a server may and may not do in players' games, what the sandbox allows, what a player can fake, and how to write resources that cannot be cheated.
audience: developers
order: 29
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
- run any named native of the game, with any arguments, through `player.Native`;
- show their page over the game and take the keyboard and mouse for it;
- show the game's own prompts, list menu and notices with their words;
- run their in-game functions in the game.

So a server can make its own session unpleasant: kill the player, cover the screen. The
player's answer is to leave, and leaving is always possible.

## What a server may not do

This is what resources can and cannot do. **One thing is apart from it: a server's mods.** Its owner may choose
mods that are programs. They run in the game with all the player's rights, and nothing below holds for them. A
player is told each by name, its exact file is pinned, none runs before the player's yes, and no resource can add one:
see [Server mods](../owners/mods.md#what-a-program-can-do).

| It cannot | Because |
| --- | --- |
| Run machine code of a resource in the game | Natives are looked up by name in a table; scripts run in a sandbox; pages run in a separate program |
| Call a native the reference does not name | Natives without a name and those the reference says are not available to resources cannot be called; there is no call by hash |
| Hand the game a memory address | Numbers are cut to 32 bits, and a native's arguments are checked against its signature (see [Natives](natives.md)) |
| Read or write the player's files, start programs, open connections from a script | The sandbox has no `io`, `os`, `debug`, `package`, `load` and the rest, and those libraries are not in the program at all |
| Freeze the game or eat its memory from a script | 16 MiB a resource, 100,000 instructions between two waits, 2 ms a frame for all in-game functions together |
| Let one resource read another's state | One state per resource; a page is a site of its own |
| Reach files, devices, the clipboard or the network through a page | The page program is locked down, and reaches only the sites [`ui_sites`](ref:manifest/ui_sites) lists that the player allowed |
| Run script through a game movie | A movie runs inside the game's own UI player, in the game itself, so [`gfx_movies`](ref:manifest/gfx_movies) takes only movies without script: the server refuses ActionScript, buttons and placements with actions, binary data, outside files, imports from anything but the game's font library and icon movie, and compressed movies, and the game checks each movie again before it loads |
| Keep anything after the player leaves | Pages, queued natives and in-game functions end with the session |
| See the player's telemetry | It goes straight from the game to ROME VI, never through the server |

### What the sandbox allows

Scripts are [Pluto](pluto.md), built into ROME VI without the libraries that reach the machine
(files, network, programs, native code). What is left is kept by a list of names: a function that is
not on it is not there. A server script has the `string`, `table`, `math`, `utf8` and `coroutine`
libraries, the clocks of `os`, and ROME VI's own classes and groups. It has no `io`, no `debug`, no
`package`, no `load`, `loadfile` or `dofile`, no `collectgarbage` and no `string.dump`: no bytecode
is ever loaded or made. Pluto can run a few functions while it compiles a script (`$math.max(1,
2)`); only ones that work on numbers and text are there, and `$include` is refused.
[`require`](ref:global/require) runs only the resource's own scripts. A script reaches files only
through [`Resource.LoadFile`](ref:function/Resource.LoadFile) (its own files, as its manifest lists
them), the network only through [`Http`](ref:class/Http), and saved data only through
[`Storage`](ref:class/Storage) and [`Database`](ref:class/Database).

An in-game function's sandbox in the player's game is narrower: no `os` at all, string patterns and
searches that count against the instruction limit, and running out of memory stops the run even when
the script catches the error. It sees only the names of [In-game functions](in-game-functions.md).

### Limits of the protection

The guard around each native catches the common crash: a bad pointer, a wrong handle. It does
not catch a native that never returns or damages the game's memory without faulting. A native
that faults may still hold the game's native lock, which would freeze the game, so after any
fault inside a native the game ends at once instead, naming the resource, the native and its
arguments. A server can make a player's game end this way, as it can by kicking them; it cannot
make the game run anything else. Which natives can reach outside the game (files, network) has
not been reviewed one by one.

On Linux and the Steam Deck (Wine or Proton), the operating system's locks around the page
program are not there, and more memory below 4 GiB is in use. The engine's own rules and the
checks on arguments still hold, and so does the page program's own check of every connection:
pages reach only addresses on the internet, never the player's PC or home network.

### Streamed textures

A `.dds` texture a resource streams is data, never code. The server checks it when the resource
starts and each player's game checks it again before using it: that it is a flat texture in one
of the formats and shapes the game uses, and that the file holds exactly the levels its header
says. The game then lays it out itself and writes it into a texture store on the player's disk,
which it loads with its own loader; the server never sends a store. The checks make sure a file
is the texture it claims to be. They cannot judge the picture: what a texture shows is the
server's responsibility, as everything else it streams.

## Why the server decides

The server keeps the shared world, and its word is final. What it decides, a player cannot
fake: hits and damage (the server judges each hit and computes the amount), seats, pickups, who
simulates what, where a spawn goes, a player's armour and weapon, and what is in your scripts'
tables and database. Use that: decide on the server, from what the server knows.

What a native creates in one player's game exists there only, and that player controls it.
Vehicles from [`Vehicle.Create`](ref:function/Vehicle.Create), peds, objects and pickups are
shared and kept by the server. In the same way, `player:SetArmour(100)` is the armour; a native
that sets armour changes one game until the server's own value replaces it.

## What a player can fake

Anything their game sends:

- what a page sends with `Nui.call`, as [`Nui.OnCallback`](ref:hook/Nui.OnCallback)'s `data`;
- an in-game function's reports ([`task:OnReport`](ref:method/Task:OnReport)) and results;
- the answer to a native (`player.Native.Await...`);
- a key press ([`Key.OnPressed`](ref:hook/Key.OnPressed));
- that they used an interaction or chose a menu row (the server checks that it exists, that they
  may see it, are alive and near, and that the row was in the menu they were sent, but not why
  they chose it);
- what they type: a command's arguments and options;
- a car their game proposes, and the pedestrians and traffic of their streets.

Treat each as a request, never as a fact. When a page or a game says what an honest one cannot,
refuse it, and tell the [anti-cheat](anti-cheat.md) with
[`AntiCheat.Report`](ref:function/AntiCheat.Report).

## What a game is told of other players

A cheat can read everything a game was sent, so the server sends a game only what its player's
view needs:

- **Views**: the players and shared entities near the player, in their routing bucket, that the
  player can see. Nothing about anyone farther away, and nothing about anyone an occluder box
  hides from them ([Visibility](visibility.md)); on doubt the server shows. To hide a player from
  everyone, use [`player:SetHidden`](ref:method/Player:SetHidden): a native that makes them
  invisible in each game still sends them there.
- **Body poses** (how other characters' limbs move): only of the players the view lists at that
  moment. A player the view leaves out is not passed on, however near.
- **Looks**: players' looks and weapon attachments, and vehicles' looks, only of what the view
  shows, as it comes into view.
- **Voice**: with each frame of a voice the listener hears, where its speaker stands, so the
  voice is placed right without the speaker being sent.
- **What is heard**: someone who just fired (within 250 m, or the weapon's range), a moving car
  with its engine on (70 m), a horn or a siren that sounds (150 m) is shown through walls: the ears tell as
  much.
- **The player list**: names and ids of everyone on the server, never a place. Looking at a
  running server from outside (`romevi-server inspect`) reads the same list and needs the
  server's join key.

What your resources send is theirs to limit: an event or a page message with another player's
position reaches that game whatever its view holds. Send positions only to players who should
know them: [`player:CanSee(target)`](ref:method/Player:CanSee) says whether the server shows
that target to that player.

## Rules for resources

**Check every callback and report.** Take the page's word for what the player asked, and the
server's for everything else: the price from your own table, the money from your own record, the
place from [`player:GetPosition()`](ref:method/Player:GetPosition).

```lua
local prices = { water = 5, medkit = 50 }
local money = {}

Nui.OnCallback('buy', function(player, data)
    local price = type(data) == 'table' and prices[data.item]
    local account = player.Account
    if not price or not account or (money[account] or 0) < price then
        return { ok = false }
    end
    money[account] = money[account] - price
    return { ok = true }
end)
```

**Check who calls an export that changes something.** Every resource on the server can call
every export and emit every event name. An export that gives money or rights, or an event that
does, checks [`Resource.GetCaller()`](ref:function/Resource.GetCaller) against the resources
meant to use it:

```lua
local trusted = { jobs = true, shops = true }

Resource.Export('GiveItem', function(player, item)
    if not trusted[Resource.GetCaller()] then
        error('GiveItem is not open to this resource', 2)
    end
    print(player.Name .. ' got ' .. item)
end)
```

A key press is a player's word too: check the server's own facts before you act on it.

```lua
Key.OnPressed('E', function(player)
    local position = player:GetPosition()
    if position and position:Distance(Vector3(-990.0, -2700.0, 20.0)) < 3.0 then
        print(player.Name, 'opened the shop')
    end
end)
```

**Check permissions on the server.** For staff actions use a restricted command
(`{ restricted = true }`) or [`player:IsAllowed`](ref:method/Player:IsAllowed). Never trust a
page's "is admin" flag: ask for the permission in the callback itself. See
[Permissions](permissions.md).

```lua
Nui.OnCallback('openAdminMenu', function(player)
    if not player:IsAllowed('menu.admin') then
        return { ok = false }
    end
    return { ok = true, players = Player.Count() }
end)
```

**Check command arguments.** A command's words are typed by a player. Give each parameter a
`type` and `choices` where it can have them, so wrong input is refused with the usage before the
handler runs, and still check what a value means (a `'player'` argument is a player, not one the
caller may act on). See [Commands](commands.md).

**Limit rates.** A player can press a key or click a button as fast as their game allows (60
page callbacks a second). An in-game function's reports are limited to 30 a second in one game;
the rest is yours. Keep a time per player:

```lua
local lastClick = {}

Nui.OnCallback('click', function(player)
    local now = Timer.Now()
    if lastClick[player] and now - lastClick[player] < 500 then
        return { ok = false }
    end
    lastClick[player] = now
    return { ok = true }
end)

Player.OnLeft(function(player) lastClick[player] = nil end)
```

**Keep money and items on the server, by account.** Save a player's data under
[`player.Account`](ref:property/Player.Account) (`account:3f2a-77`): it is tied to their ROME VI
account, the same on every visit. A player's name can change and is not unique, and their id is
new each time they connect. Keep the values in your server's tables, [`Storage`](storage.md) or
the [`Database`](ref:class/Database), never in a page or a player's game.

**Escape what players write.** Text one player typed and your page shows to others (chat, names,
notes) must be inserted as text (`element.textContent = text`), never as HTML (`innerHTML`).
Otherwise one player can run script in everyone's page.

**Keep SQL parameters positional.** Always `?` with a list of values, never text pasted into
the query:

```lua
Database.Execute('CREATE TABLE IF NOT EXISTS notes (account TEXT, text TEXT)')

Command.Register('note', function(player, args)
    if not player or not player.Account then return end
    local text = table.concat(args, ' ')
    Database.Execute('INSERT INTO notes (account, text) VALUES (?, ?)', { player.Account, text })
end)
```

**Codes nobody may guess come from `Server.RandomToken`.** `math.random` follows a sequence that
can be worked out from a few of its numbers, so a one-time code, an invite or link code, or the
`state` of a sign-in with another site made with it can be guessed.
[`Server.RandomToken(bytes)`](ref:function/Server.RandomToken) asks the operating system's secure
source instead, and gives the bytes (16 by default, up to 64) as lower-case hex text. It is a
server function only: a player's game can't keep a secret.

```lua
local code = Server.RandomToken(4) -- such as '9f03b2c1'
```

**Handles do not cross back.** What a native returns for an entity is that game's own handle: it
means nothing on the server or in another game. A handle in an in-game function's result or
report is an error. Send ids and values, and find the object on the server with
[`Entity.Get`](ref:function/Entity.Get) or [`Player.Get`](ref:function/Player.Get).

**A chat holds its players' rights.** A resource the owner allows
[`console.chat`](ref:ace/console.chat) passes lines on to the server's own commands as the player who wrote
them, an admin among them. In such a resource:

- run only lines that player sent, in the callback that brought them, and never one a page, another resource
  or a script made up;
- escape everything the page shows: script smuggled into an admin's page could write commands as them;
- show replies to the player they are for and nobody else;
- never ask for the RCON password. `/rcon` opens a field of ROME VI's own, and the server refuses a password
  written into the chat.

## Pages and `ui_sites`

A page is a site of its own, drawn over the game. It reaches only its resource's files and the
sites its manifest names in [`ui_sites`](ref:manifest/ui_sites): none by default. List only the
`https://` hosts the page needs. A listed site is reached only at addresses on the internet: a
name that leads to the player's PC, their home network or a reserved address is refused when the
page connects, on Windows and on Linux and the Steam Deck (tried on Windows only), and pages use no proxy. Each player is asked, once for your server, whether your pages
may reach those sites, and only their own click answers: a site they did not allow stays out of
reach. Its only way to the server is `Nui.call`, answered by your `Nui.OnCallback`. See
[Pages](pages.md).

## HTTP from the server only

Server scripts call web services with [`Http`](ref:class/Http). This is your server talking, from
your machine, not a player's game: in-game functions and pages have no other network.

- **Any `http://` or `https://` address**, the server's own network and `localhost` included,
  because the scripts are yours. A resource you did not write can call anything your server can
  reach: read a resource before you run it, as you would any program.
- **Keep secrets out of scripts.** Put webhook addresses and API keys in `secrets.toml`
  (`logs_webhook = "https://example.com/hook"` under `[variables]`) and read them with
  [`Server.GetSetting`](ref:function/Server.GetSetting), not in files you share. The console never
  shows a variable whose name contains `key`, `secret`, `token`, `password` or
  `connection_string`.
- **Answers are input.** A web service's answer can be wrong or hostile: check what you decode
  before you act on it, as for a page callback.
- **Limits** keep a script from tying the server up: 30 seconds a request, 16 MiB a body, 5
  redirects, 32 requests going at once per resource and 256 waiting. See [HTTP](http.md).
- **Logs** name the method and host of a failed request, at debug level, never the path or the
  query, where tokens usually are.

```lua
Command.Register('report', function(player, args)
    if not player then return end
    local hook = Server.GetSetting('logs_webhook')
    if hook then
        Http.Post(hook, { from = player.Name, text = table.concat(args, ' ') })
    end
end)
```
