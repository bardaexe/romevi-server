---
title: "A worked example: deathmatch"
description: One small complete game mode, read top to bottom - spawn points, a pistol and armour on every spawn, kills counted by account, respawns, a score command and best scores kept with Storage.
audience: developers
order: 26
section: Going further
---

# A worked example: deathmatch

This page is one whole resource: a small deathmatch. Players spawn at one of four points, get a
pistol and full armour every time they spawn, and score a kill for every player they kill. Five
seconds after a death they spawn again. A `score` command prints the board, and each player's
best is kept across restarts.

It uses what the other pages explain: hooks ([Hooks and events](events.md)), the
[`Player`](ref:class/Player) class ([Players](players.md)), waiting in a handler ([Threads and
timers](threads-and-timers.md)), a command ([Commands](commands.md)) and
[`Storage`](ref:class/Storage) ([Storage](storage.md)). It has not been tried in the game: the
points are placeholders near one place of the map.

## The files

```text
deathmatch/
  manifest.lua
  server.lua
```

## The manifest

```lua
description 'A small deathmatch'
version '1.0.0'

scripts { 'server.lua' }
```

## The server script

```lua
local spawnPoints = {
    Vector4(-990.0, -2700.0, 20.0, 0.0),
    Vector4(-975.0, -2690.0, 20.0, 90.0),
    Vector4(-1005.0, -2710.0, 20.0, 180.0),
    Vector4(-985.0, -2720.0, 20.0, 270.0),
}
local respawnMs = 5000

local kills = {}
local best = Storage.Get('best') or {}

local function spawn(player)
    local point = spawnPoints[math.random(#spawnPoints)]
    player:Spawn(point)
end

local function isPlayer(value)
    return value ~= nil and Player.Get(value.Id) == value
end

local function addKill(killer)
    local account = killer.Account
    if not account then return end
    kills[account] = (kills[account] or 0) + 1
    if kills[account] > (best[account] or 0) then
        best[account] = kills[account]
        Storage.Set('best', best)
    end
end

Player.OnJoining(function(player)
    spawn(player)
end)

for _, player in ipairs(Player.All()) do
    spawn(player)
end

Player.OnSpawned(function(player)
    player:GiveWeapon('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')
    player:SetArmour(100)
end)

Player.OnDied(function(player, death)
    local killer = death.killer
    if isPlayer(killer) and killer ~= player then
        addKill(killer)
        print(killer.Name, 'killed', player.Name)
    end
    Thread.Wait(respawnMs)
    if player:IsConnected() then
        spawn(player)
    end
end)

Command.Register('score', function()
    for _, player in ipairs(Player.All()) do
        local account = player.Account
        if account then
            print(player.Name, kills[account] or 0, 'kills, best', best[account] or 0)
        end
    end
end, { help = 'Print the kills and the best of every player here' })
```

## Section by section

### The points and the tables

`spawnPoints` holds four `Vector4`s: a position and, in `w`, a heading in degrees.
[`player:Spawn`](ref:method/Player:Spawn) takes a `Vector4` as the place and the heading at once.

`kills` counts each player's kills while the resource runs. `best` is each player's highest
count, read back from [`Storage.Get`](ref:function/Storage.Get) when the resource starts: a value
saved with `Storage.Set` is kept in the server's database, across restarts of the resource and of
the server. Before anything was saved it is nil, so `or {}` starts an empty table.

Both are keyed by [`player.Account`](ref:property/Player.Account), the player's portal account
(`account:3f2a-77`): the same on every visit and across name changes, where a player's id is new
each time they connect. It is nil only on a server that lets players in without the portal, so
`addKill` counts nothing then.

### `spawn` and `isPlayer`

`spawn` picks one of the points at random. `player:Spawn` only orders the player's game to put
them there; [`Player.OnSpawned`](ref:hook/Player.OnSpawned) follows when it has.

[`Player.OnDied`](ref:hook/Player.OnDied)'s `killer` is a `Player`, a `Ped`, or nil (a fall, a
resource's `player:SetHealth(0)`). `isPlayer` tells a player from a ped: there is one object per
player, so the player with the killer's id is the killer itself only when it is a player.

### `addKill`

One more kill for the killer's account. When it passes their best, the whole `best` table is
saved with [`Storage.Set`](ref:function/Storage.Set): a table of names is saved as JSON and read
back as the same table.

### Joining

[`Player.OnJoining`](ref:hook/Player.OnJoining) runs when a player's game reaches the server's
world. Nobody is visible until a resource spawns them, so this resource spawns each one at once.

The hook is for players who arrive. Players already on the server when the resource starts (it
was started from the console, or restarted) do not join again, so the loop over
[`Player.All()`](ref:function/Player.All) at the top level spawns them too.

### The kit

[`Player.OnSpawned`](ref:hook/Player.OnSpawned) runs when the game confirms the spawn. The kit is
the server's: [`player:GiveWeapon`](ref:method/Player:GiveWeapon) puts the one weapon in their
hands, and [`player:SetArmour`](ref:method/Player:SetArmour) sets their armour, 0 to 100. A death
takes the armour and the weapon stays, so giving both at every spawn puts the player back to the
same kit.

### Deaths and respawns

The server judges every hit and tells the resource who died and who killed them. The handler
counts the kill (not a player's own death), prints a line on the console, then waits five seconds
with [`Thread.Wait`](ref:function/Thread.Wait). Every handler runs as its own thread, so waiting
here holds up nothing else. A dead player stays dead until a resource spawns them;
[`player:IsConnected()`](ref:method/Player:IsConnected) makes sure they did not leave during the
wait.

### The `score` command

[`Command.Register`](ref:function/Command.Register) adds `score` for the console and for players.
It prints one line per player on the server's console: the name, the kills of this run, and the
best. It uses nothing of the player who ran it, so it needs no `if not player then return end`.
The `help` text shows in the console's `help`.

## Run it

Put the folder in the server's resources folder, and add to `server.cfg`:

```cfg
ensure deathmatch
```

Start the server, or type `ensure deathmatch` on its console, and join. After a change to
`server.lua`, [`ensure`](ref:command/ensure) the resource again: it restarts, and the players
already on are spawned again by the loop at the top level.

## Ideas to take it further

- **Safe spawns:** a [`Fight.AddSafeZone`](ref:function/Fight.AddSafeZone) of a few metres around
  each point, so nobody is hurt as they arrive (see [Fights and damage](fights.md)).
- **Teams:** [`player:SetTeam`](ref:method/Player:SetTeam) on joining and
  `Fight.SetFriendlyFire(false)`; count kills per team.
- **A board on screen:** a page that shows the scores, sent with `Nui.Send` (see
  [Pages](pages.md)).
- **A real leaderboard:** every kill as a row with [`Database`](ref:class/Database), and the top
  ten by account.
- **A loadout menu:** an [`Interaction`](ref:class/Interaction) at each spawn point that opens a
  [`Menu`](ref:class/Menu) of weapons, and a `player:Notify` for each kill (see
  [Interactions, menus and notices](interactions-and-menus.md)).
