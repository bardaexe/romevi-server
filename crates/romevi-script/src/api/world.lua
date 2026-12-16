-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- World (3.11): explosions, projectiles and fire. The server decides every one a player's game
-- claims, by the rules resources set here; a resource's rules go when it stops.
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

World:Function('StartFire', function(position, blamed)
    local where = 'World.StartFire'
    local at = place(where, 1, position)
    return send(where, { blast = 'ignite', at = at, owner = owner(where, 2, blamed) })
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
