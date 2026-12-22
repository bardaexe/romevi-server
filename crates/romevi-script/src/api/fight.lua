-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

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

-- How far a weapon's shots are heard: the server's own range unless a resource set it.
local SHOT_RANGE = 250
-- The farthest a resource may make a weapon's shots heard.
local MAX_LOUDNESS = 1000

Fight:Function('SetWeaponLoudness', function(weapon, metres)
    weapon = api.WeaponHash('Fight.SetWeaponLoudness', 1, weapon)
    if metres ~= nil then
        api.Arg('Fight.SetWeaponLoudness', 2, metres, 'number', 'metres')
        if metres ~= metres or metres < 0 or metres > MAX_LOUDNESS then
            api.Fail('Fight.SetWeaponLoudness: argument 2 (metres) must be 0 to %d, or nil', MAX_LOUDNESS)
        end
        metres = metres + 0.0
    end
    if not P.setWeaponLoudness then return false end
    return P.setWeaponLoudness(weapon, metres)
end)

Fight:Function('GetWeaponLoudness', function(weapon)
    weapon = api.WeaponHash('Fight.GetWeaponLoudness', 1, weapon)
    if not P.weaponLoudness then return SHOT_RANGE end
    return P.weaponLoudness(weapon)
end)
