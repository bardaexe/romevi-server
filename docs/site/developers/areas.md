---
title: Areas
description: Places in the world that tell your resource who comes in and goes out. Spheres, turned boxes and polygons, their hooks, and checking places against them.
audience: developers
order: 31
section: The shared world
---

# Areas

An [`Area`](ref:class/Area) is a place in the world your resource draws: a sphere, a box, or a
polygon on the map between a floor and a ceiling. The server checks it against every player each
time their positions change, and your resource hears
[`Area.OnEntered`](ref:hook/Area.OnEntered) and [`Area.OnLeft`](ref:hook/Area.OnLeft). Areas live
on the server only: the players' games know nothing of them, and the server decides with its own
place for each player, not a game's word.

```lua
local garage = Area.CreateBox(Vector3(-1000.0, -2700.0, 20.0), Vector3(20.0, 30.0, 8.0))

Area.OnEntered(function(area, player)
    if area == garage then
        print(player.Name, 'drove into the garage')
    end
end)

Area.OnLeft(function(area, player)
    if area == garage then
        print(player.Name, 'left the garage')
    end
end)
```

## Shapes

| Function | The area |
| --- | --- |
| [`Area.CreateSphere(center, radius)`](ref:function/Area.CreateSphere) | Everything within `radius` metres of `center`. |
| [`Area.CreateBox(center, size, options?)`](ref:function/Area.CreateBox) | A box: `size.x` across, `size.y` along, `size.z` up, turned by `{ heading = degrees }` as an entity is. |
| [`Area.CreatePolygon(corners, options?)`](ref:function/Area.CreatePolygon) | 3 to 64 corners on the map, in order round the edge, between `{ floor = z, ceiling = z }`. With no floor or ceiling it reaches all the way down or up. |

Sizes and radii are above 0 and at most 10,000 metres. A polygon's edge may turn inwards (an L,
a U), but should not cross itself. The edge of every shape counts as inside.

```lua
local plot = Area.CreatePolygon({
    Vector2(-1000.0, -2700.0),
    Vector2(-960.0, -2700.0),
    Vector2(-960.0, -2660.0),
    Vector2(-1000.0, -2640.0),
}, { floor = 10.0, ceiling = 50.0 })
```

## Who is in it

| Method | Returns |
| --- | --- |
| [`area:GetPlayers()`](ref:method/Area:GetPlayers) | The players in it at the last check. |
| [`area:HasPlayer(player)`](ref:method/Area:HasPlayer) | Whether a player was in it at the last check. |
| [`area:Contains(position)`](ref:method/Area:Contains) | Whether a place is inside it: any place, a vehicle's or a ped's too. |
| [`area:GetShape()`](ref:method/Area:GetShape) | Its shape, as it was made. |
| [`area:Delete()`](ref:method/Area:Delete) | Takes it away. |

- The server checks the areas each time it takes new positions from the players, several times
  a second. A player passing through an area quicker than that may not be heard.
- A player with no place in the world yet (not spawned) is in no area.
- Players already in an area when it is made are heard entering at the next check.
- A player who leaves the server is taken out of every area without `Area.OnLeft`:
  [`Player.OnLeft`](ref:hook/Player.OnLeft) tells you. Deleting an area is not heard either.
- Areas count every [routing bucket](routing-buckets.md) alike: check
  [`player:GetBucket()`](ref:method/Player:GetBucket) in the hook where buckets matter.

An area and its hooks are the start of most zones: a safe zone where players pass through each
other is on [Players](players.md#passing-through-other-players).

## Whose areas

An area belongs to the resource that made it. [`Area.Get(id)`](ref:function/Area.Get) and
[`Area.All()`](ref:function/Area.All) give only the resource's own, and its hooks hear only its
own areas. A resource has at most 1,024 areas; they go when it stops.
