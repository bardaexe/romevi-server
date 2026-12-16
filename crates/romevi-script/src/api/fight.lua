-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Fight (3.10): the rules of fights. The server's referee decides what every hit does; a
-- resource's rules go when it stops.
local api, P = ...
local ipairs = ipairs

local Fight = api.Group('Fight')

local MAP = 30000

local function send(where, rule)
    local ok, why = P.fightRule(rule)
    if not ok then api.Fail('%s: %s', where, why) end
    return true
end

-- A zone's name: 1 to 64 bytes.
local function zone(where, name)
    api.Arg(where, 1, name, 'string', 'name')
    if #name < 1 or #name > 64 then
        api.Fail('%s: argument 1 (name) is 1 to 64 bytes, not %d', where, #name)
    end
    return name
end

-- A sphere's centre and radius (radius up to 10000 m).
function api.Sphere(where, position, radius)
    if api.Is(position, 'Vector4') then position = position:ToVector3() end
    position = api.AsVector(3, where, 2, position, 'position')
    for _, n in ipairs({ position.x, position.y, position.z }) do
        if n ~= n or n < -MAP or n > MAP then
            api.Fail('%s: argument 2 (position) must be on the map, within %d m of its centre', where, MAP)
        end
    end
    api.Arg(where, 3, radius, 'number', 'radius')
    if radius ~= radius or radius <= 0 or radius > 10000 then
        api.Fail('%s: argument 3 (radius) must be more than 0 and at most 10000 m', where)
    end
    return { position.x, position.y, position.z }, radius + 0.0
end

Fight:Function('SetWeaponDamage', function(weapon, damage)
    weapon = api.WeaponHash('Fight.SetWeaponDamage', 1, weapon)
    if damage ~= nil then
        api.Arg('Fight.SetWeaponDamage', 2, damage, 'number', 'damage')
        if damage ~= damage or damage < 0 or damage > 1000 then
            api.Fail('Fight.SetWeaponDamage: argument 2 (damage) must be 0 to 1000 points, or nil')
        end
        damage = damage + 0.0
    end
    return send('Fight.SetWeaponDamage', { rule = 'weapon_damage', weapon = weapon, damage = damage })
end)

Fight:Function('SetFriendlyFire', function(enabled)
    api.Arg('Fight.SetFriendlyFire', 1, enabled, 'boolean', 'enabled')
    return send('Fight.SetFriendlyFire', { rule = 'friendly_fire', enabled = enabled })
end)

-- The safe zones this resource added, by name: RemoveSafeZone says whether there was one.
local zones = {}

Fight:Function('AddSafeZone', function(name, position, radius)
    name = zone('Fight.AddSafeZone', name)
    local center, r = api.Sphere('Fight.AddSafeZone', position, radius)
    send('Fight.AddSafeZone', { rule = 'safe_zone', name = name, center = center, radius = r })
    zones[name] = true
    return true
end)

Fight:Function('RemoveSafeZone', function(name)
    name = zone('Fight.RemoveSafeZone', name)
    local had = zones[name] == true
    zones[name] = nil
    send('Fight.RemoveSafeZone', { rule = 'safe_zone', name = name, center = { 0, 0, 0 } })
    return had
end)
