-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Map: placements from the resource's map files (manifest `maps`). A map file returns a list of
-- placements; each becomes an object of this resource, frozen unless it says otherwise, and every
-- game near it shows it. The maps the manifest lists load before the resource's scripts run; the
-- objects go with the resource, or with `Map.Unload`. Each map keeps its checked placements beside
-- its objects, by placement, so `Map.GetObject` and `Map.Restore` find one by its index.
--
-- Map parts and scenery: the game's own world. A resource shows or hides one of the game's map
-- parts (`Map.SetPartShown`) or hides one of its scenery objects (`Map.HideObject`); the server
-- keeps who holds what, every game in the world applies it, and what a resource held is given
-- back when it stops (`P.setMapPart`, `P.hideScenery` and the rest: the server's
-- `player/map_parts.rs` and `player/scenery.rs`). Without the server those calls raise.
--
-- Map bounds: a resource whose map lies outside the game's own world says which box it fills
-- (`Map.SetBounds`); the server keeps one box per resource, tells every game the whole list, and
-- the box goes when the resource stops (`P.setMapBounds` and the rest: the server's
-- `player/map_bounds.rs`).
local api, P = ...
local type, ipairs, pairs, tostring, mathtype, abs = type, ipairs, pairs, tostring, math.type, math.abs

local Map = api.Group('Map')

-- The most placements one map file has.
local MAX_PLACEMENTS = 1024
-- How far from the map's centre a placement may be, in metres (the world's own bound).
local MAP_EXTENT = 30000
-- The keys a placement may have.
local KEYS = { 'model', 'position', 'heading', 'frozen' }
-- The longest map part name, in bytes.
local MAX_PART_NAME = 128
-- How far an object may be from its placement and still be in place, in metres: the server keeps
-- places as 32-bit numbers, a few millimetres apart at the map's edge.
local PLACE_TOLERANCE = 0.01
-- How far an object may be turned from its placement and still be in place, in degrees.
local TURN_TOLERANCE = 0.1
-- Half and whole turns, in degrees: an angle's difference is brought into -180 to 180.
local HALF_TURN, FULL_TURN = 180, 360

-- The loaded maps by path: `{ objects = <Object[]>, placements = <placement[]> }`, both by
-- placement, in the file's order. An object that is gone stays in its place until it is restored.
local loaded = {}

-- The manifest's map file for `name`: its path, or its file name without its extension.
local function pathOf(where, name)
    api.Arg(where, 1, name, 'string', 'name')
    for _, path in ipairs(P.mapFiles or {}) do
        local stem = path:match('([^/]+)%.lua$')
        if path == name or stem == name then return path end
    end
    api.Fail("%s: '%s' is not one of the maps the manifest lists (`maps`)", where, name)
end

-- A placement's position: a Vector3, `{ x = .., y = .., z = .. }` or `{ x, y, z }`.
local function position(where, value)
    if type(value) == 'table' and not api.ClassOf(value) and type(value[1]) == 'number' then
        value = { x = value[1], y = value[2], z = value[3] }
    end
    local v = api.AsVector(3, where, 1, value, 'position')
    for _, n in ipairs({ v.x, v.y, v.z }) do
        if n ~= n or n < -MAP_EXTENT or n > MAP_EXTENT then
            api.Fail('%s: the position must be on the map, within %d m of its centre', where, MAP_EXTENT)
        end
    end
    return v
end

-- One placement checked: `{ model = <key>, at = <Vector3>, heading = <degrees>, frozen = <boolean> }`.
local function placement(where, entry)
    if type(entry) ~= 'table' then
        api.Fail('%s: a placement is a table, not %s', where, type(entry))
    end
    for key in pairs(entry) do
        local known = false
        for _, name in ipairs(KEYS) do known = known or key == name end
        if not known then api.Unknown(where, key, KEYS) end
    end
    local model = api.Model(where, 1, entry.model)
    local at = position(where, entry.position)
    local heading = entry.heading or 0.0
    if type(heading) ~= 'number' or heading ~= heading then
        api.Fail('%s: heading must be a number of degrees, not %s', where, tostring(heading))
    end
    local frozen = entry.frozen
    if frozen == nil then frozen = true end
    if type(frozen) ~= 'boolean' then
        api.Fail('%s: frozen must be true or false, not %s', where, tostring(frozen))
    end
    return { model = model, at = at, heading = heading + 0.0, frozen = frozen }
end

-- The object of one checked placement, made as the map has it; or nil and why not.
local function make(where, spot)
    local at = spot.at
    local ok, made = pcall(api.CreateEntity, where, 'object', spot.model, at.x, at.y, at.z, spot.heading)
    if not ok then return nil, made end
    if spot.frozen then made:SetFrozen(true) end
    return made
end

-- Remove the objects of a map that is going.
local function clear(objects)
    for _, object in ipairs(objects) do object:Delete() end
end

local function load(where, path)
    if loaded[path] then return #loaded[path].objects end
    local list, why = P.mapPlacements(path)
    if not list then api.Fail('%s: %s: %s', where, path, why) end
    api.WholeList(where, path, list)
    if #list > MAX_PLACEMENTS then
        api.Fail('%s: %s has %d placements; a map file has at most %d', where, path, #list, MAX_PLACEMENTS)
    end
    local checked = {}
    for index, entry in ipairs(list) do
        checked[index] = placement(('%s: %s: placement %d'):format(where, path, index), entry)
    end
    local objects = {}
    for index, spot in ipairs(checked) do
        local made, why = make(where, spot)
        if not made then
            clear(objects)
            api.Fail('%s: %s: placement %d: %s', where, path, index, tostring(why))
        end
        objects[#objects + 1] = made
    end
    loaded[path] = { objects = objects, placements = checked }
    return #objects
end

-- Every map the manifest lists, before the resource's scripts (classes/maps.rs).
function P.loadMaps()
    for _, path in ipairs(P.mapFiles or {}) do load('maps', path) end
end

Map:Function('Load', function(name)
    local where = 'Map.Load'
    return load(where, pathOf(where, name))
end)

Map:Function('Unload', function(name)
    local path = pathOf('Map.Unload', name)
    local map = loaded[path]
    if not map then return false end
    loaded[path] = nil
    clear(map.objects)
    return true
end)

Map:Function('IsLoaded', function(name)
    return loaded[pathOf('Map.IsLoaded', name)] ~= nil
end)

Map:Function('List', function()
    local list = {}
    for index, path in ipairs(P.mapFiles or {}) do list[index] = path end
    return list
end)

Map:Function('GetObjects', function(name)
    local map = loaded[pathOf('Map.GetObjects', name)]
    if not map then return {} end
    local list = {}
    for _, object in ipairs(map.objects) do
        if object:Exists() then list[#list + 1] = object end
    end
    return list
end)

-- A loaded map's entry and its path; raises when the map is not loaded.
local function loadedMap(where, name)
    local path = pathOf(where, name)
    local map = loaded[path]
    if not map then api.Fail("%s: '%s' is not loaded (`Map.Load`)", where, name) end
    return map, path
end

-- A placement's index (argument 2), checked against the map's placements.
local function placementIndex(where, map, path, index)
    if index < 1 or index > #map.placements then
        api.Fail('%s: argument 2 (index) must be one of the placements of %s, 1 to %d, not %d', where,
            path, #map.placements, index)
    end
    return index
end

Map:Function('GetObject', function(name, index)
    local where = 'Map.GetObject'
    index = api.Arg(where, 2, index, 'integer', 'index')
    local map, path = loadedMap(where, name)
    local object = map.objects[placementIndex(where, map, path, index)]
    if object:Exists() then return object end
    return nil
end)

-- How far apart two angles are, in degrees (0 to 180).
local function turnedBy(degrees, from)
    return abs((degrees - from + HALF_TURN) % FULL_TURN - HALF_TURN)
end

-- Whether an object stands as its placement put it: place, upright turn, frozen and solid.
local function inPlace(object, spot)
    local at, turn = object:GetPosition(), object:GetRotation()
    for _, axis in ipairs({ 'x', 'y', 'z' }) do
        if abs(at[axis] - spot.at[axis]) > PLACE_TOLERANCE then return false end
    end
    if turnedBy(turn.x, 0) > TURN_TOLERANCE or turnedBy(turn.y, 0) > TURN_TOLERANCE
        or turnedBy(turn.z, spot.heading) > TURN_TOLERANCE then
        return false
    end
    return object:IsFrozen() == spot.frozen and object:HasCollision()
end

-- Bring one placement back as the map has it: made again when gone, else put back. Whether
-- anything changed.
local function restoreOne(where, map, path, index)
    local spot, object = map.placements[index], map.objects[index]
    if not object:Exists() then
        local made, why = make(where, spot)
        if not made then api.Fail('%s: %s: placement %d: %s', where, path, index, tostring(why)) end
        map.objects[index] = made
        return true
    end
    if inPlace(object, spot) then return false end
    object:SetPosition(spot.at)
    object:SetRotation(api.Vector(3, 0.0, 0.0, spot.heading))
    object:SetFrozen(spot.frozen)
    object:SetCollision(true)
    return true
end

Map:Function('Restore', function(name, index)
    local where = 'Map.Restore'
    index = api.Arg(where, 2, index, 'integer?', 'index')
    local map, path = loadedMap(where, name)
    local first, last = 1, #map.placements
    if index then first, last = placementIndex(where, map, path, index), index end
    local changed = 0
    for each = first, last do
        if restoreOne(where, map, path, each) then changed = changed + 1 end
    end
    return changed
end)

-- The game's world needs the server: it keeps what resources hold.
local function server(where)
    if not P.setMapPart then api.Fail('%s: the game\'s map parts and scenery need the server', where) end
end

-- A map part's name or 64-bit key, as the key.
local function partKey(where, value)
    if type(value) == 'string' then
        if #value < 1 or #value > MAX_PART_NAME then
            api.Fail('%s: argument 1 (part) is a name of 1 to %d bytes', where, MAX_PART_NAME)
        end
        return P.modelKey(value)
    end
    if mathtype(value) == 'integer' and value ~= 0 then return value end
    api.Fail("%s: argument 1 (part) must be a map part's name or its 64-bit key, not %s", where,
        tostring(value))
end

Map:Function('SetPartShown', function(part, shown)
    local where = 'Map.SetPartShown'
    local key = partKey(where, part)
    api.Arg(where, 2, shown, 'boolean', 'shown')
    server(where)
    if not P.setMapPart(key, shown) then return false, 'limit' end
    return true
end)

Map:Function('ResetPart', function(part)
    local where = 'Map.ResetPart'
    local key = partKey(where, part)
    server(where)
    return P.resetMapPart(key)
end)

Map:Function('GetPartShown', function(part)
    local where = 'Map.GetPartShown'
    local key = partKey(where, part)
    server(where)
    return P.mapPart(key)
end)

-- A scenery object's model key and place, checked.
local function scenery(where, model, at)
    local key = api.Model(where, 1, model)
    if api.Is(at, 'Vector4') then at = at:ToVector3() end
    local v = api.AsVector(3, where, 2, at, 'position')
    for _, n in ipairs({ v.x, v.y, v.z }) do
        if n ~= n or n < -MAP_EXTENT or n > MAP_EXTENT then
            api.Fail('%s: argument 2 (position) must be on the map, within %d m of its centre', where, MAP_EXTENT)
        end
    end
    server(where)
    return key, v
end

Map:Function('HideObject', function(model, position)
    local key, at = scenery('Map.HideObject', model, position)
    if not P.hideScenery(key, at.x, at.y, at.z) then return false, 'limit' end
    return true
end)

Map:Function('ShowObject', function(model, position)
    local key, at = scenery('Map.ShowObject', model, position)
    return P.showScenery(key, at.x, at.y, at.z)
end)

Map:Function('IsObjectHidden', function(model, position)
    local key, at = scenery('Map.IsObjectHidden', model, position)
    return P.sceneryHidden(key, at.x, at.y, at.z)
end)

-- Map bounds need the server: it keeps them and tells the games.
local function bounds(where)
    if not P.setMapBounds then api.Fail('%s: map bounds need the server', where) end
end

-- A box's corner, checked: on the map on every axis.
local function corner(where, index, value, name)
    if api.Is(value, 'Vector4') then value = value:ToVector3() end
    local v = api.AsVector(3, where, index, value, name)
    for _, n in ipairs({ v.x, v.y, v.z }) do
        if n ~= n or n < -MAP_EXTENT or n > MAP_EXTENT then
            api.Fail('%s: argument %d (%s) must be on the map, within %d m of its centre', where, index,
                name, MAP_EXTENT)
        end
    end
    return v
end

-- A box as the server gives it (six numbers): its low and high corners.
local function corners(list)
    return api.Vector(3, list[1], list[2], list[3]), api.Vector(3, list[4], list[5], list[6])
end

Map:Function('SetBounds', function(low, high)
    local where = 'Map.SetBounds'
    local from = corner(where, 1, low, 'low')
    local to = corner(where, 2, high, 'high')
    for _, axis in ipairs({ 'x', 'y', 'z' }) do
        if from[axis] > to[axis] then
            api.Fail('%s: low must be at or under high on every axis (%s: %s > %s)', where, axis,
                tostring(from[axis]), tostring(to[axis]))
        end
    end
    bounds(where)
    if not P.setMapBounds({ from.x, from.y, from.z }, { to.x, to.y, to.z }) then
        return false, 'limit'
    end
    return true
end)

Map:Function('ClearBounds', function()
    bounds('Map.ClearBounds')
    return P.clearMapBounds()
end)

Map:Function('GetBounds', function()
    bounds('Map.GetBounds')
    local list = P.mapBounds()
    if not list then return nil end
    return corners(list)
end)

Map:Function('GetAllBounds', function()
    bounds('Map.GetAllBounds')
    local all = {}
    for index, entry in ipairs(P.allMapBounds()) do
        local low, high = corners(entry.corners)
        all[index] = { resource = entry.resource, low = low, high = high }
    end
    return all
end)
