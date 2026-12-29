---
title: The loading screen and the sky camera
description: Take over what a player sees while they join, or at any time in play. Keep the loading screen up, end it, set its line, hold the player's camera above the map, move it to another place and bring it down.
audience: developers
order: 16
section: The shared world
---

# The loading screen and the sky camera

A player who joins sees the game's loading screen, and then a camera that comes down from the sky at their
spawn. That goes by itself. When your resource wants to decide when each part begins and ends, it takes them
over, for one player at a time:

- [`player.LoadingScreen`](ref:class/PlayerLoadingScreen): the game's loading screen.
- [`player.SkyCamera`](ref:class/PlayerSkyCamera): a camera above the map.

The two are apart from each other and from the spawn, and both work at any time in play. What
your resource does not take over goes on as always.

## End the loading screen, keep the player above

The camera goes up first, then the loading screen goes. The player looks down on the map, and a page of yours
with the focus ([`Nui.SetFocus`](ref:function/Nui.SetFocus)) shows over it.

```lua
Player.OnJoining(function(player)
    player.SkyCamera:Rise({ position = Vector3(-120, 340, 30), height = 500, limit = 300 })
    player.LoadingScreen:Hide()
end)
```

When you spawn the player with [`player:Spawn`](ref:method/Player:Spawn), the camera moves over that place and
comes down there once the ground is loaded. A resource that only calls `player:Spawn` gets all of this by
itself: the `spawnmanager` of a new server does no more. If another resource of your server spawns players as they join,
hold the spawn with [`player:SetSpawnHold(true)`](ref:method/Player:SetSpawnHold) until you are ready.

## The loading screen

[`player.LoadingScreen:Show`](ref:method/PlayerLoadingScreen:Show) puts it up, or keeps it up during a join.
[`player.LoadingScreen:Hide`](ref:method/PlayerLoadingScreen:Hide) takes it down. Both return a promise that
resolves once the player's game did it. Around a teleport of your own:

```lua
Command.Register('island', function(player)
    if not player then return end
    player.LoadingScreen:Show({ text = 'Sailing to the island' }):Await()
    player:SetPosition(Vector3(2400, -1800, 5))
    Thread.Wait(3000)
    player.LoadingScreen:Hide()
end)
```

[`player.LoadingScreen:SetText`](ref:method/PlayerLoadingScreen:SetText) changes the small line at the bottom (at most 120
bytes; nil gives the framework's own back), and [`player.LoadingScreen:IsShown`](ref:method/PlayerLoadingScreen:IsShown)
tells whether it is up:

```lua
local function loadingHouse(player)
    if player.LoadingScreen:IsShown() then
        player.LoadingScreen:SetText('Loading your house')
    end
end
```

Your pages are hidden while it is up.

## The camera

[`player.SkyCamera:Rise`](ref:method/PlayerSkyCamera:Rise) takes the camera up from what the player sees now.
Without a `position` it stands over the player.

| Option | Default | Values |
| --- | --- | --- |
| `position` | the player | The place it looks at. |
| `height` | 400 | 50 to 1500 metres above that place. |
| `angle` | 90 | 30 to 90 degrees down from level; 90 looks straight down. |
| `heading` | 0 | Degrees: the direction at the top of the picture; 0 is north. |
| `seconds` | 3 | How long the way takes, 0.5 to 30. |
| `limit` | 120 | How long your resource may hold it, 1 to 900 seconds. |

[`player.SkyCamera:MoveTo`](ref:method/PlayerSkyCamera:MoveTo) moves it above another place while it is up. What you leave
out stays as it was:

```lua
local function lookAtHarbour(player)
    player.SkyCamera:MoveTo(Vector3(900, -650, 20), { seconds = 5, angle = 60 }):Await()
end
```

[`player.SkyCamera:Land`](ref:method/PlayerSkyCamera:Land) brings it down onto a player who is spawned. With a place, the
player is moved there first:

```lua
local function landAtHarbour(player)
    player.SkyCamera:Land(Vector3(900, -650, 20)):Then(function()
        player:Notify('Welcome back')
    end)
end
```

[`player.SkyCamera:GetState`](ref:method/PlayerSkyCamera:GetState) is `'down'`, `'rising'`, `'up'`, `'moving'` or
`'landing'`. From `Rise` until the way down the player is out of the world: nobody sees them, they
cannot move or be hurt, and their position is not sent: [`player:GetPosition`](ref:method/Player:GetPosition) is nil
meanwhile, so keep a place you need before you call `Rise`. A player in a vehicle is taken out of it. The minimap
is hidden until they land.

## Hear what happens

Besides the promises there are hooks on [`LoadingScreen`](ref:class/LoadingScreen) and
[`SkyCamera`](ref:class/SkyCamera), for every player and whoever asked:

```lua
SkyCamera.OnUp(function(player) print(player.Name .. ' is above the map') end)
SkyCamera.OnLanded(function(player) print(player.Name .. ' is down') end)
LoadingScreen.OnHidden(function(player) print(player.Name .. ' sees the world') end)
```

When the player leaves meanwhile, the promises reject with [`'gone'`](ref:reason/gone).

## One resource at a time

The loading screen and the camera are each held by the resource that took them. Another resource's call is
refused with [`'not-yours'`](ref:reason/not-yours). To let go, call
[`player.LoadingScreen:Release`](ref:method/PlayerLoadingScreen:Release) or
[`player.SkyCamera:Release`](ref:method/PlayerSkyCamera:Release): the join goes on by itself, and the camera comes
down onto a player in the world.

The same happens when your resource stops, and when your `limit` runs out: the player is
never left above, and the server's console says why. A player who was not spawned yet waits above for their
spawn, so your server still has to spawn them.

## Older games

A player whose ROME VI is older than this joins as before. The calls reject with
[`'unsupported'`](ref:reason/unsupported), so go on without the camera:

```lua
Player.OnJoining(function(player)
    player.SkyCamera:Rise():Then(nil, function(reason)
        if reason == 'unsupported' then player:Spawn(Vector3(-120, 340, 30)) end
    end)
end)
```

Early in a join the server may not know yet; the promise then waits, 15 seconds at most.
[`player.SkyCamera:IsSupported`](ref:method/PlayerSkyCamera:IsSupported) answers at once, and is
false too while it is not known.

## Good to know

- The camera and [`player:Spectate`](ref:method/Player:Spectate) exclude each other.
- A camera your resource shows with natives takes the picture, and the sky camera ends.
- When the ground is not loaded after 30 seconds, the camera comes down all the same.
- A newer call of the same part replaces the older one, whose promise rejects with
  [`'replaced'`](ref:reason/replaced).
