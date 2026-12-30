---
title: Blips and markers
description: Marks on the players' map with the Blip class, the player's own GPS waypoint, and markers drawn in the world with the Marker class, with hooks when players come inside them and go out.
audience: developers
order: 25
section: The shared world
---

# Blips and markers

A **blip** is a mark on the players' map and radar: at a place, over an area, or following a
player or an entity. A **marker** is one of the game's own markers drawn in the world, such as a
cylinder on the ground, that can tell when a player comes inside it and goes out. Both are kept by
the server, which gives each game the ones its player should see.

[`Blip`](ref:class/Blip) and [`Marker`](ref:class/Marker) are built on the server and in the game
client, and **not tried in the game yet**.

## Who sees them

A blip or a marker is seen by everyone, unless it is given `visibleTo` (a player or a list of
players) or `bucket` (one [routing bucket](routing-buckets.md)): then only those players, or only
the players in that bucket, see it. Both can be changed later with `SetVisibleTo` and `SetBucket`;
`false` gives it to everyone or every bucket again.

Each belongs to the resource that made it: another resource's are not in `Get` or `All`, and it
goes from every game when its resource stops. A server has at most 1,024 blips and 1,024 markers,
and a resource 256 of each.

## Blips

[`Blip.Create(target, options)`](ref:function/Blip.Create) puts a blip on a place (a `Vector3`)
or on a player, a vehicle, a ped or an object it then follows. A blip that follows something moves
with it in each game, is seen only in its target's bucket, and goes when its target leaves or is
deleted. A game too far away to have the target is told where it is about once a second, or
every five seconds when its player is more than a kilometre from the target, and the blip glides
between the places it is told, one tell behind. A jump of more than 100 metres made faster than
100 metres a second (a teleport) is made at once.

| Option | What it does |
| --- | --- |
| `sprite` | One of the game's blip icons, by its `blip_` name or hash, instead of the plain mark. |
| `scale` | How big it is drawn: 0.1 to 10. |
| `radius` | An area of this many metres around its place. |
| `flashing` | It goes off and on. |
| `everyZoom` | Its icon stays on the big map however far out the player zooms (see below). |
| `label` | Its name on the map, in your own words: 1 to 64 bytes, no control characters. |
| `colour` | `red`, `green`, `blue`, `yellow` or `white`: the game's own colours, as a marker's. |
| `visibleTo`, `bucket` | Who sees it (above). |

Without a `label` the game names the blip itself; without a `colour` it has the colour of its
icon. Both can be changed later with `SetLabel` and `SetColour`, and `nil` takes them away (a
blip whose label is taken away is made again in each game, under the game's own name).

```lua
local bank = Blip.Create(Vector3(150.0, -1040.0, 29.0), { sprite = 'blip_ambient_atm' })

Command.Register('meet', function(player)
    -- A flashing mark on the caller, seen by everyone for a minute.
    local mark = Blip.Create(player, { flashing = true })
    Timer.After(60000, function() mark:Delete() end)
end)
```

The game's big map may draw a blip as a small square, or hide it, as the player zooms out. A blip made with `everyZoom = true` is drawn in the game's mission
style instead, whose icon stays at every zoom, all the way out; the radar then shows it only while
it is inside, rather than holding it at its edge. Give such a blip a `sprite`: without one it
shows the mission style's own mark. Use it for what players must find from anywhere, such as a
job's destination. [`blip:SetSeenAtEveryZoom`](ref:method/Blip:SetSeenAtEveryZoom) turns it on
or off later (the blip is made again in each game).

```lua
local dropOff = Blip.Create(Vector3(-990.0, -2700.0, 20.0), {
    sprite = 'blip_ambient_atm', label = 'Drop-off', everyZoom = true,
})
```

A named area that changes colour while something happens in it:

```lua
local zone = Blip.Create(Vector3(120.0, -1300.0, 29.0), {
    radius = 80, label = 'Safe zone: South side', colour = 'green',
})

local function robbed(underway)
    zone:SetColour(underway and 'red' or 'green')
    zone:SetFlashing(underway)
end
```

## The player's waypoint

A player's **waypoint** is the one mark on the map that their game draws its GPS route to, the
one a click on the pause map sets. It is the player's own, not the server's: the server keeps
nothing of it, the player can move or clear it themselves, and another resource setting it moves
it too. So there is no method for it: a resource sets it with the game's own natives, run in
that player's game through [`player.Native`](natives.md).

- [`_SET_NEW_WAYPOINT_AT_COORD(x, y, z, flags)`](ref:native/_SET_NEW_WAYPOINT_AT_COORD) (domain
  `Task`) puts it at a place, in place of the one they had. Pass `0` as `flags`, the value the
  game's own scripts pass. The game puts it at the height you give, as it is: a waypoint at `z`
  0 stands at sea level, under the ground of most of the map. Give the place's real height.
- [`SET_WAYPOINT_OFF()`](ref:native/SET_WAYPOINT_OFF) (domain `Hud`) takes it away with its
  route.

```lua
local GARAGE = Vector3(-1000.0, -2710.0, 20.0)
local ARRIVED_METRES = 10.0
-- The last argument of _SET_NEW_WAYPOINT_AT_COORD: 0, as the game's own scripts pass it.
local WAYPOINT_FLAGS = 0

Command.Register('garage', function(player)
    if not player then return end
    player.Native.Task._SET_NEW_WAYPOINT_AT_COORD(GARAGE.x, GARAGE.y, GARAGE.z, WAYPOINT_FLAGS)
end)

Command.Register('arrived', function(player)
    if not player then return end
    if player:GetPosition():Distance(GARAGE) <= ARRIVED_METRES then
        player.Native.Hud.SET_WAYPOINT_OFF()
    end
end)
```

The first native's name is one ROME VI proposes (it starts with `_`), and neither is **tried in
the game yet**.

**A route to a blip** is a waypoint where the blip is
([`blip:GetPosition()`](ref:method/Blip:GetPosition)). For a blip that follows something, set the
waypoint again as its target moves:

```lua
-- The native's last argument, as in the example above.
local WAYPOINT_FLAGS = 0

local function routeTo(player, blip)
    local at = blip:GetPosition()
    if at then player.Native.Task._SET_NEW_WAYPOINT_AT_COORD(at.x, at.y, at.z, WAYPOINT_FLAGS) end
end
```

**The route's points.** The game keeps the waypoint's route in GPS slot 0, as a list of points
along the roads. Two natives of the domain `Path` read it in the player's game:
[`_GET_POINTS_COUNT_OF_ROUTE_IN_GPS_SLOT(slot)`](ref:native/_GET_POINTS_COUNT_OF_ROUTE_IN_GPS_SLOT)
says how many there are, and
[`_GET_POINT_OF_ROUTE_IN_GPS_SLOT(slot, index, position)`](ref:native/_GET_POINT_OF_ROUTE_IN_GPS_SLOT)
gives one, counted from 0. The index goes in a 4-byte [`Native.Struct`](natives.md#structs), and
the point comes back after the native's own result. The game drops the points the player has
passed and can make a new route between two calls, so an in-game function reads them all in one
frame and reads the count again at the end: when it changed, the points are of two routes.

```lua
-- GPS slot 0 holds the route to the player's waypoint.
local WAYPOINT_SLOT = 0

local readRoute = InGameFunction(function(slot)
    local count = Native.Path._GET_POINTS_COUNT_OF_ROUTE_IN_GPS_SLOT(slot)
    local points = {}
    for index = 0, count - 1 do
        local found, _, at = Native.Path._GET_POINT_OF_ROUTE_IN_GPS_SLOT(slot,
            Native.Struct(4):Set(0, 'int', index), Native.Out('vector3'))
        if found then points[#points + 1] = { x = at.x, y = at.y, z = at.z } end
    end
    if Native.Path._GET_POINTS_COUNT_OF_ROUTE_IN_GPS_SLOT(slot) ~= count then return nil end
    return points
end)

Command.Register('route', function(player)
    if not player then return end
    local points = readRoute:Run(player, WAYPOINT_SLOT):Await()
    if not points then
        print('the route changed while it was read: ask again')
        return
    end
    print(player.Name .. "'s route has " .. #points .. ' points')
end)
```

What the function returns goes to the server as JSON, up to 16 KiB, so a very long route is
better sent in parts with `Server.Report`. Both natives' names are ones ROME VI proposes, and
this is **not tried in the game yet**.

A route tied to one blip and drawn in its own colour, and a route through several points, are not
known yet: the game's natives for them take structs whose fields nobody has found.

## Markers

[`Marker.Create(position, options)`](ref:function/Marker.Create) draws a marker with its base at
`position`. A game draws the 16 nearest within 75 m of its player.

| Option | What it does |
| --- | --- |
| `shape` | `cylinder`, `chevron` (an arrow) or `pink_cylinder`. |
| `radius`, `height` | Its size in metres: 0.25 to 100 each. |
| `rotation` | Degrees about x, y and z. |
| `colour` | `red`, `green`, `blue`, `yellow` or `white`: the game's own colours. |
| `alpha` | How opaque: 0 to 1. |
| `trigger` | `false`: only drawn, nobody is ever inside. |
| `visibleTo`, `bucket` | Who sees it (above). |

### Coming inside and going out

The server judges who is inside, from each player's position as it has it, about ten times a
second: within `radius` of its middle, and from half a metre under its base to its `height`. A
player stays inside until 0.3 m past its edge, so standing on the edge does not flicker. Only a
player who sees it, spawned and alive, can be inside.

[`Marker.OnEntered`](ref:hook/Marker.OnEntered) runs when a player comes inside one of the
resource's markers, and [`Marker.OnLeft`](ref:hook/Marker.OnLeft) when they go out: they walked
out, died, left the server, or the marker was moved, hidden from them or deleted.
[`marker:GetPlayers()`](ref:method/Marker:GetPlayers) gives who is inside now.

```lua
local shop = Marker.Create(Vector3(25.0, -1347.0, 28.5), { colour = 'green', radius = 1.5 })

Marker.OnEntered(function(marker, player)
    if marker == shop then
        player:Notify('Press E to buy')
    end
end)

Marker.OnLeft(function(marker, player)
    if marker == shop then
        player:Notify('Come back soon')
    end
end)
```

When a resource stops, its markers go and nobody hears they left them.
