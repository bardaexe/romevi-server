-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Map: placements from the resource's map files (manifest `maps`). A map file returns a list of
-- placements; each becomes an object of this resource, frozen unless it says otherwise, and every
-- game near it shows it. The maps the manifest lists load before the resource's scripts run; the
-- objects go with the resource, or with `Map.Unload`.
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
local type, ipairs, pairs, tostring, mathtype = type, ipairs, pairs, tostring, math.type

local Map = api.Group('Map')

-- The most placements one map file has.
local MAX_PLACEMENTS = 1024
-- How far from the map's centre a placement may be, in metres (the world's own bound).
local MAP_EXTENT = 30000
-- The keys a placement may have.
local KEYS = { 'model', 'position', 'heading', 'frozen' }
-- The longest map part name, in bytes.
local MAX_PART_NAME = 128

-- The loaded maps: their path, and the objects made for them.
local loaded = {}

-- The manifest's map file for `name`: its path, or its file name without its extension.
local function pathOf(where, name)
    api.Arg(where, 1, name, 'string', 'name')
    for _, path in ipairs(P.mapFiles or {}) do
        local stem = path:match('([^/]+)%.pluto$') or path:match('([^/]+)%.lua$')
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

-- One placement checked: its model's key, place, heading and whether it is frozen.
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
    return model, at, heading + 0.0, frozen
end

-- Remove the objects of a map that is going.
local function clear(objects)
    for _, object in ipairs(objects) do object:Delete() end
end

local function load(where, path)
    if loaded[path] then return #loaded[path] end
    local list, why = P.mapPlacements(path)
    if not list then api.Fail('%s: %s: %s', where, path, why) end
    api.WholeList(where, path, list)
    if #list > MAX_PLACEMENTS then
        api.Fail('%s: %s has %d placements; a map file has at most %d', where, path, #list, MAX_PLACEMENTS)
    end
    local checked = {}
    for index, entry in ipairs(list) do
        checked[index] = { placement(('%s: %s: placement %d'):format(where, path, index), entry) }
    end
    local objects = {}
    for index, entry in ipairs(checked) do
        local model, at, heading, frozen = entry[1], entry[2], entry[3], entry[4]
        local ok, made = pcall(api.CreateEntity, where, 'object', model, at.x, at.y, at.z, heading)
        if not ok then
            clear(objects)
            api.Fail('%s: %s: placement %d: %s', where, path, index, tostring(made))
        end
        if frozen then made:SetFrozen(true) end
        objects[#objects + 1] = made
    end
    loaded[path] = objects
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
    local objects = loaded[path]
    if not objects then return false end
    loaded[path] = nil
    clear(objects)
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
    local objects = loaded[pathOf('Map.GetObjects', name)]
    if not objects then return {} end
    local list = {}
    for _, object in ipairs(objects) do
        if object:Exists() then list[#list + 1] = object end
    end
    return list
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
