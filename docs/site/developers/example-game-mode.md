---
title: "A worked example: King of the Hill"
description: A complete small game mode, built step by step: spawns, scoring, deaths, a scoreboard page, a staff command, safe spawns and Discord presence.
audience: developers
order: 21
section: Going further
---

# A worked example: King of the Hill

This page builds a complete game mode. Players spawn around a hill. Whoever stands on the hill
**alone** scores a point a second; two or more on it and nobody scores. The first to the goal
wins the round, and everyone respawns for the next.

It uses most of what the other pages explain: events, threads, the server's view of players,
fights, a page, a command, ACEs, variables and Discord presence. It has not been tried in the
game: the coordinates are placeholders you must replace with a hill on GTA VI's map.

## The files

```text
resources/[local]/koth/
  manifest.lua
  server.lua
  ui/
    index.html
    style.css
    app.js
```

## The manifest

```lua
-- koth: King of the Hill. Hold the hill alone to score.
fx_version 'cerulean'
game 'gta6'
description 'King of the Hill'

server_script 'server.lua'

ui_page 'ui/index.html'
files {
    'ui/index.html',
    'ui/style.css',
    'ui/app.js',
}
```

## The server script

Create `server.lua`. It is shown here in parts; put them in the file in this order.

### Settings

```lua
-- Placeholders: put the hill and the spawns on GTA VI's map.
local HILL = vector3(-990.0, -2700.0, 20.0)
local SPAWNS = {
    vector4(-1060.0, -2760.0, 20.0, 0.8),   -- x, y, z, heading in radians
    vector4(-920.0, -2640.0, 20.0, 3.9),
}
local SPAWN_ZONE_RADIUS = 15.0
local RESPAWN_MS = 5000

-- The owner can change these in server.cfg: set koth_radius 12, set koth_goal 120
local HILL_RADIUS = tonumber(GetConvar('koth_radius', '12.0')) or 12.0
local GOAL = GetConvarInt('koth_goal', 120)

local scores = {}   -- player id -> points this round
local round = 1
```

`GetConvar` reads `set` lines of `server.cfg`, with a default when there is none.

### Spawning

```lua
local function spawn(player)
    local at = SPAWNS[math.random(#SPAWNS)]
    SpawnPlayer(player, at.x, at.y, at.z, at.w)
end

AddEventHandler('playerJoining', function()
    local player = source
    scores[player] = scores[player] or 0    -- a reconnect keeps its score
    spawn(player)
end)

AddEventHandler('playerDropped', function(reason)
    if reason ~= 'reconnected' then
        scores[source] = nil
    end
end)
```

A reconnect raises `playerDropped` with `'reconnected'` and then `playerJoining` again, so the
score survives it.

### Deaths

```lua
AddEventHandler('romevi:playerDied', function(death)
    local player = source
    local victim = GetPlayerName(player)
    if death.killer and death.killer ~= player then
        SendNUIMessage(-1, { action = 'feed', text = GetPlayerName(death.killer) .. ' took out ' .. victim })
    end
    SetTimeout(RESPAWN_MS, function()
        if scores[player] then      -- still on the server
            spawn(player)
        end
    end)
end)
```

The server judges every hit and tells you who died and who killed them. A dead player stays
dead until a resource spawns them.

### Safe spawns

```lua
for index, at in ipairs(SPAWNS) do
    local name = 'koth-spawn-' .. index
    AddSafeZone(name, at.x, at.y, at.z, SPAWN_ZONE_RADIUS)
    AddNoBlastZone(name, at.x, at.y, at.z, SPAWN_ZONE_RADIUS)
end

-- Fight rules belong to the server and outlive the resource: take them back on stop.
AddEventHandler('onResourceStop', function(name)
    if name ~= GetCurrentResourceName() then return end
    for index in ipairs(SPAWNS) do
        RemoveSafeZone('koth-spawn-' .. index)
        RemoveNoBlastZone('koth-spawn-' .. index)
    end
end)
```

Nobody in a safe zone is hurt by a player or hurts one, and no explosion, launch or fire is
taken in a no-blast zone.

### The scoreboard

```lua
local function scoreboard()
    local rows = {}
    for player, points in pairs(scores) do
        rows[#rows + 1] = { name = GetPlayerName(player), points = points }
    end
    table.sort(rows, function(a, b) return a.points > b.points end)
    return rows
end

local function sendBoard(target, holder, contested)
    SendNUIMessage(target, {
        action = 'board',
        round = round,
        goal = GOAL,
        holder = holder and GetPlayerName(holder) or nil,
        contested = contested,
        rows = scoreboard(),
    })
end

-- The page calls this once it has loaded; messages sent before that are not heard.
RegisterNUICallback('ready', function(_, cb)
    local player = source
    cb('ok')
    sendBoard(player, nil, false)
end)
```

### Scoring

The server knows where every player is, so the scoring loop needs no native:

```lua
local function playersOnHill()
    local on = {}
    for _, player in ipairs(GetPlayers()) do
        local at = GetEntityCoords(player)
        -- .xy: measured on the ground, so the hill's height does not matter.
        if at and not IsPlayerDead(player) and #(at.xy - HILL.xy) <= HILL_RADIUS then
            on[#on + 1] = player
        end
    end
    return on
end

local function newRound(winner)
    SendNUIMessage(-1, { action = 'winner', name = GetPlayerName(winner), round = round })
    print(('round %d won by %s'):format(round, GetPlayerName(winner)))
    round = round + 1
    for player in pairs(scores) do
        scores[player] = 0
    end
    for _, player in ipairs(GetPlayers()) do
        spawn(player)
    end
end

CreateThread(function()
    while true do
        Wait(1000)
        local on = playersOnHill()
        local holder = #on == 1 and on[1] or nil
        if holder and scores[holder] then
            scores[holder] = scores[holder] + 1
            if scores[holder] >= GOAL then
                newRound(holder)
                holder = nil
            end
        end
        sendBoard(-1, holder, #on > 1)
    end
end)
```

`Wait(1000)` keeps the loop well inside the instruction limit, and one message a second is
cheap.

### A staff command

```lua
RegisterCommand('koth-reset', function(player)
    for id in pairs(scores) do
        scores[id] = 0
    end
    round = 1
    for _, id in ipairs(GetPlayers()) do
        spawn(id)
    end
    print(('scores reset by %s'):format(player == 0 and 'the console' or GetPlayerName(player)))
end, true, {
    help = 'Reset every score and respawn everyone',
})
```

`true` makes it restricted: admins may run it, and the owner can hand it to others with
`add_ace group.mod command.koth-reset allow`.

### Discord

```lua
SetRichPresence(-1, 'King of the Hill')
```

Every player's Discord profile shows the mode while they play.

## The page

`ui/index.html`:

```html
<!DOCTYPE html>
<html>
<head>
  <meta charset="utf-8">
  <link rel="stylesheet" href="style.css">
</head>
<body>
  <div id="board">
    <div id="title">King of the Hill</div>
    <div id="status"></div>
    <ol id="rows"></ol>
  </div>
  <div id="feed"></div>
  <div id="banner" hidden></div>
  <script src="app.js"></script>
</body>
</html>
```

`ui/style.css` (no background on `html` or `body`, so the game shows through):

```css
body { margin: 0; font: 14px/1.4 sans-serif; color: #fff; }
#board {
  position: fixed; top: 16px; right: 16px; width: 220px; padding: 10px 12px;
  background: rgba(0, 0, 0, 0.55); border-radius: 6px;
}
#title { font-weight: bold; margin-bottom: 4px; }
#status { opacity: 0.8; margin-bottom: 6px; }
#rows { margin: 0; padding-left: 20px; }
#feed { position: fixed; top: 16px; left: 16px; }
#feed div { background: rgba(0, 0, 0, 0.5); padding: 2px 8px; margin-bottom: 4px; border-radius: 4px; }
#banner {
  position: fixed; top: 30%; left: 0; right: 0; text-align: center;
  font-size: 32px; font-weight: bold; text-shadow: 0 2px 6px #000;
}
```

`ui/app.js`:

```js
const rows = document.getElementById('rows');
const statusLine = document.getElementById('status');
const feed = document.getElementById('feed');
const banner = document.getElementById('banner');

function showBoard(data) {
  if (data.contested) statusLine.textContent = `Round ${data.round} · contested!`;
  else if (data.holder) statusLine.textContent = `Round ${data.round} · ${data.holder} holds the hill`;
  else statusLine.textContent = `Round ${data.round} · the hill is free · first to ${data.goal}`;

  rows.replaceChildren(...data.rows.map((row) => {
    const item = document.createElement('li');
    item.textContent = `${row.name}: ${row.points}`;   // text, never HTML: names come from players
    return item;
  }));
}

function addFeed(text) {
  const line = document.createElement('div');
  line.textContent = text;
  feed.prepend(line);
  setTimeout(() => line.remove(), 6000);
}

function showWinner(name) {
  banner.textContent = `${name} wins the round!`;
  banner.hidden = false;
  setTimeout(() => { banner.hidden = true; }, 4000);
}

window.addEventListener('message', (event) => {
  const data = event.data;
  if (data.action === 'board') showBoard(data);
  else if (data.action === 'feed') addFeed(data.text);
  else if (data.action === 'winner') showWinner(data.name);
});

// Tell the server the page is ready to hear messages.
fetch(`https://${GetParentResourceName()}/ready`, { method: 'POST', body: '{}' });
```

The page never takes the focus, so the player keeps the keyboard and mouse for the game.

## Run it

Add to `server.cfg`:

```cfg
set koth_radius 12
set koth_goal 120
ensure koth
```

Start the server, or type `ensure koth` on its console, and join. The scoreboard shows in the
top right. Stand on the hill alone and watch your points climb.

## Ideas to take it further

- **Teams:** `SetPlayerTeam` on join and `SetFriendlyFire(false)`; score per team.
- **Weapons:** give each player a loadout after `romevi:playerSpawned`, with a native in their
  game.
- **Saving:** keep each account's wins with `MySQL` and show a top ten (see
  [Server scripts](server-scripts.md#saving-data)).
- **A moving hill:** pick a new `HILL` from a list each round and send it to the page.
