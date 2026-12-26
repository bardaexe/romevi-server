-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- World (3.11): explosions, projectiles and fire, and the map's broken and looted objects. The
-- server decides every blast a player's game claims, by the rules resources set here; a
-- resource's rules go when it stops. The map's objects a player broke or looted are the server's
-- to hold, by model and place, per routing bucket; resources read, set and put them back.
local api, P = ...
local type, pairs, ipairs = type, pairs, ipairs

local World = api.Group('World')

local MAP = 30000
local MAX_KIND = 1023

local function send(where, blast)
    local ok, why = P.blastOrder(blast)
    if not ok then api.Fail('%s: %s', where, why) end
    return true
end

local function place(where, index, value)
    if api.Is(value, 'Vector4') then value = value:ToVector3() end
    local position = api.AsVector(3, where, index, value, 'position')
    for _, n in ipairs({ position.x, position.y, position.z }) do
        if n ~= n or n < -MAP or n > MAP then
            api.Fail('%s: argument %d (position) must be on the map, within %d m of its centre', where, index, MAP)
        end
    end
    return { position.x, position.y, position.z }
end

-- An explosion type: 0 to 1023, or 'all' (nil) where `all` is allowed.
local function kind(where, value, all)
    if all and value == 'all' then return nil end
    if type(value) ~= 'number' or value ~= math.floor(value) or value < 0 or value > MAX_KIND then
        api.Fail("%s: argument 1 (type) must be an explosion type from 0 to %d%s", where, MAX_KIND,
            all and ", or 'all'" or '')
    end
    return math.tointeger(value)
end

local function owner(where, index, value)
    if value == nil then return nil end
    local id = api.PlayerId(value)
    if not id or id <= 0 then
        api.Fail('%s: argument %d (owner) must be a Player or a player\'s id, or nil', where, index)
    end
    return id
end

local OPTIONS = { 'scale', 'owner' }

World:Function('CreateExplosion', function(position, explosion, options)
    local where = 'World.CreateExplosion'
    local at = place(where, 1, position)
    if explosion == 'all' then api.Fail("%s: argument 2 (type) must be an explosion type from 0 to %d", where, MAX_KIND) end
    local k = kind(where, explosion, false)
    options = api.Arg(where, 3, options, 'table?', 'options') or {}
    for key in pairs(options) do
        local known = false
        for _, name in ipairs(OPTIONS) do known = known or key == name end
        if not known then api.Unknown(where .. ' options', key, OPTIONS) end
    end
    local scale = 1.0
    if options.scale ~= nil then
        scale = api.Arg(where, 3, options.scale, 'number', 'options.scale')
        if scale ~= scale or scale < 0 or scale > 4 then
            api.Fail('%s: options.scale must be 0 to 4', where)
        end
    end
    return send(where, { blast = 'explode', at = at, kind = k, scale = scale + 0.0,
        owner = owner(where, 3, options.owner) })
end)

-- The longest a fire with a duration lasts, in seconds (the server's MAX_FIRE_SECONDS).
local MAX_FIRE_SECONDS = 600
local FIRE_OPTIONS = { 'duration' }

-- `options.duration` of World.StartFire: 1 to MAX_FIRE_SECONDS seconds, or nil.
local function fireDuration(where, options)
    options = api.Arg(where, 3, options, 'table?', 'options') or {}
    for key in pairs(options) do
        if key ~= 'duration' then api.Unknown(where .. ' options', key, FIRE_OPTIONS) end
    end
    if options.duration == nil then return nil end
    local seconds = api.Arg(where, 3, options.duration, 'number', 'options.duration')
    if seconds ~= seconds or seconds < 1 or seconds > MAX_FIRE_SECONDS then
        api.Fail('%s: options.duration must be 1 to %d seconds', where, MAX_FIRE_SECONDS)
    end
    return seconds + 0.0
end

-- What the server answers when it keeps no more lasting fires.
local FIRE_LIMITS = {
    server = 'the server keeps as many lasting fires as it may (32)',
    resource = 'this resource keeps as many lasting fires as it may (16)',
}

World:Function('StartFire', function(position, blamed, options)
    local where = 'World.StartFire'
    local at = place(where, 1, position)
    local by = owner(where, 2, blamed)
    local seconds = fireDuration(where, options)
    if seconds == nil then
        return send(where, { blast = 'ignite', at = at, owner = by })
    end
    if not P.startFire then api.Fail('%s: a fire with a duration needs the server', where) end
    local id, full = P.startFire(at[1], at[2], at[3], by, seconds)
    if id == nil then api.Fail('%s: %s', where, FIRE_LIMITS[full] or tostring(full)) end
    return true, id
end)

World:Function('SetExplosionAllowed', function(explosion, allowed)
    local where = 'World.SetExplosionAllowed'
    local k = kind(where, explosion, true)
    api.Arg(where, 2, allowed, 'boolean', 'allowed')
    return send(where, { blast = 'explosion_allowed', kind = k, allowed = allowed })
end)

World:Function('SetExplosionDamage', function(explosion, damage, radius)
    local where = 'World.SetExplosionDamage'
    if explosion == 'all' then api.Fail("%s: argument 1 (type) must be an explosion type from 0 to %d", where, MAX_KIND) end
    local k = kind(where, explosion, false)
    if damage ~= nil then
        api.Arg(where, 2, damage, 'number', 'damage')
        if damage ~= damage or damage < 0 or damage > 1000 then
            api.Fail('%s: argument 2 (damage) must be 0 to 1000 points, or nil', where)
        end
        damage = damage + 0.0
    end
    if radius ~= nil then
        api.Arg(where, 3, radius, 'number', 'radius')
        if radius ~= radius or radius < 0.5 or radius > 100 then
            api.Fail('%s: argument 3 (radius) must be 0.5 to 100 m, or nil', where)
        end
        radius = radius + 0.0
    end
    return send(where, { blast = 'explosion_damage', kind = k, damage = damage, radius = radius })
end)

World:Function('SetProjectileAllowed', function(weapon, allowed)
    local where = 'World.SetProjectileAllowed'
    local hash
    if weapon ~= 'all' then hash = api.WeaponHash(where, 1, weapon) end
    api.Arg(where, 2, allowed, 'boolean', 'allowed')
    return send(where, { blast = 'projectile_allowed', weapon = hash, allowed = allowed })
end)

World:Function('SetFireAllowed', function(allowed)
    api.Arg('World.SetFireAllowed', 1, allowed, 'boolean', 'allowed')
    return send('World.SetFireAllowed', { blast = 'fire_allowed', allowed = allowed })
end)

-- The zones this resource added, by name: RemoveNoBlastZone says whether there was one.
local zones = {}

World:Function('AddNoBlastZone', function(name, position, radius)
    local where = 'World.AddNoBlastZone'
    api.Arg(where, 1, name, 'string', 'name')
    if #name < 1 or #name > 64 then api.Fail('%s: argument 1 (name) is 1 to 64 bytes, not %d', where, #name) end
    local center, r = api.Sphere(where, position, radius)
    send(where, { blast = 'zone', name = name, center = center, radius = r })
    zones[name] = true
    return true
end)

World:Function('RemoveNoBlastZone', function(name)
    local where = 'World.RemoveNoBlastZone'
    api.Arg(where, 1, name, 'string', 'name')
    if #name < 1 or #name > 64 then api.Fail('%s: argument 1 (name) is 1 to 64 bytes, not %d', where, #name) end
    local had = zones[name] == true
    zones[name] = nil
    send(where, { blast = 'zone', name = name, center = { 0, 0, 0 } })
    return had
end)

-- The map's objects -------------------------------------------------------------------------------

local MAX_OBJECT_RADIUS = 500

local function mapServer(where)
    if not P.mapObjects then api.Fail('%s: the map objects need the server', where) end
end

-- The options' bucket (0 when left out), as the last argument at `index`.
local function bucketOption(where, index, options)
    options = api.Arg(where, index, options, 'table?', 'options') or {}
    for key in pairs(options) do
        if key ~= 'bucket' then api.Unknown(where .. ' options', key, { 'bucket' }) end
    end
    if options.bucket == nil then return 0 end
    return api.AsBucket(where, index, options.bucket)
end

local function objectRadius(where, index, radius)
    api.Arg(where, index, radius, 'number', 'radius')
    if radius ~= radius or radius <= 0 or radius > MAX_OBJECT_RADIUS then
        api.Fail('%s: argument %d (radius) must be more than 0 and at most %d m', where, index, MAX_OBJECT_RADIUS)
    end
    return radius + 0.0
end

local BROKEN, LOOTED = 1, 2

local function mapObject(model, x, y, z, state)
    return {
        model = model,
        position = api.Vector(3, x, y, z),
        broken = state & BROKEN ~= 0,
        looted = state & LOOTED ~= 0,
    }
end

World:Function('GetMapObjects', function(position, radius, options)
    local where = 'World.GetMapObjects'
    mapServer(where)
    local at = place(where, 1, position)
    local r = objectRadius(where, 2, radius)
    local bucket = bucketOption(where, 3, options)
    local list = {}
    for i, o in ipairs(P.mapObjects(bucket, at[1], at[2], at[3], r)) do
        list[i] = mapObject(o.model, o.x, o.y, o.z, o.state)
    end
    return list
end)

World:Function('SetMapObject', function(model, position, state, options)
    local where = 'World.SetMapObject'
    mapServer(where)
    model = api.Model(where, 1, model)
    local at = place(where, 2, position)
    state = api.Arg(where, 3, state, 'table', 'state')
    for key in pairs(state) do
        if key ~= 'broken' and key ~= 'looted' then api.Unknown(where .. ' state', key, { 'broken', 'looted' }) end
    end
    local broken = api.Arg(where, 3, state.broken, 'boolean?', 'state.broken') == true
    local looted = api.Arg(where, 3, state.looted, 'boolean?', 'state.looted') == true
    local bucket = bucketOption(where, 4, options)
    local bits = (broken and BROKEN or 0) | (looted and LOOTED or 0)
    return P.setMapObject(bucket, model, at[1], at[2], at[3], bits)
end)

World:Function('ResetMapObjects', function(position, radius, options)
    local where = 'World.ResetMapObjects'
    mapServer(where)
    local bucket = bucketOption(where, 3, options)
    if position == nil and radius == nil then return P.resetMapObjects(bucket) end
    if position == nil or radius == nil then
        api.Fail('%s: give both a position and a radius, or neither', where)
    end
    local at = place(where, 1, position)
    local r = objectRadius(where, 2, radius)
    return P.resetMapObjects(bucket, at[1], at[2], at[3], r)
end)

-- Lasting fires ----------------------------------------------------------------------------------

-- The nearest and farthest World.StopFiresNear puts fires out, in metres.
local MIN_FIRE_OUT, MAX_FIRE_OUT = 0.5, 100

local function fireServer(where)
    if not P.stopFire then api.Fail('%s: lasting fires need the server', where) end
end

World:Function('StopFire', function(id)
    local where = 'World.StopFire'
    fireServer(where)
    api.Arg(where, 1, id, 'integer', 'id')
    if id < 1 or id > 0xFFFFFFFF then return false end
    return P.stopFire(id)
end)

World:Function('StopFiresNear', function(position, radius, options)
    local where = 'World.StopFiresNear'
    fireServer(where)
    local at = place(where, 1, position)
    api.Arg(where, 2, radius, 'number', 'radius')
    if radius ~= radius or radius < MIN_FIRE_OUT or radius > MAX_FIRE_OUT then
        api.Fail('%s: argument 2 (radius) must be %s to %d m', where, MIN_FIRE_OUT, MAX_FIRE_OUT)
    end
    local bucket = bucketOption(where, 3, options)
    return P.stopFiresNear(at[1], at[2], at[3], radius + 0.0, bucket)
end)

World:Function('GetFires', function()
    fireServer('World.GetFires')
    local list = {}
    for i, f in ipairs(P.fires()) do
        list[i] = {
            id = f.id,
            position = api.Vector(3, f.x, f.y, f.z),
            owner = api.Player(f.owner),
            secondsLeft = f.secondsLeft,
        }
    end
    return list
end)

-- Hooks ------------------------------------------------------------------------------------------

local function vector(x, y, z)
    if type(x) ~= 'number' or type(y) ~= 'number' or type(z) ~= 'number' then return nil end
    return api.Vector(3, x, y, z)
end

World:Hook('OnExplosion', { from = function(e, reporter)
    if type(e) ~= 'table' then return end
    return {
        type = e.type,
        position = vector(e.x, e.y, e.z),
        scale = e.scale,
        owner = api.Player(e.owner),
        weapon = e.weapon or 0,
        projectile = e.projectile == true,
        vehicle = e.vehicle and api.Entity(e.vehicle) or nil,
        reporter = api.Player(reporter),
    }
end })

World:Hook('OnProjectile', { from = function(id, p)
    local player = api.Player(id)
    if not player or type(p) ~= 'table' then return end
    return player, {
        id = p.id,
        weapon = p.weapon,
        position = vector(p.x, p.y, p.z),
        velocity = vector(p.vx, p.vy, p.vz),
    }
end })

World:Hook('OnFire', { from = function(f, reporter)
    if type(f) ~= 'table' then return end
    return {
        position = vector(f.x, f.y, f.z),
        owner = api.Player(f.owner),
        player = api.Player(f.player),
        vehicle = f.vehicle and api.Entity(f.vehicle) or nil,
        weapon = f.weapon or 0,
        reporter = api.Player(reporter),
    }
end })

World:Hook('OnMapObjectChanged', { from = function(o, reporter)
    if type(o) ~= 'table' or type(o.position) ~= 'table' then return end
    return {
        model = o.model,
        position = vector(o.position[1], o.position[2], o.position[3]),
        broken = o.broken == true,
        looted = o.looted == true,
        bucket = o.bucket or 0,
    }, api.Player(reporter)
end })
