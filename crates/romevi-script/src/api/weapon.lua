-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Weapon: weapons a resource defines as a variant of one of the game's own. Every game holds and
-- fires the base weapon (its model, its slot in the wheel, its animations); the server's referee
-- takes a defined weapon's damage, range and headshot multiplier for the player who holds it.
--
-- For the classes of other files:
--   api.DefinedWeapon(value)       the defined weapon `value` is (a Weapon or its name), or nil
--   api.HoldWeapon(player, weapon) the referee told that `player` (an id) holds `weapon` (a
--                                  defined Weapon) or no defined weapon (nil)
--   api.HeldWeapon(player)         the defined weapon a player holds, or nil
local api, P = ...
local type, pairs, ipairs, tostring = type, pairs, ipairs, tostring

local Weapon = api.Class('Weapon', { var = 'weapon' })

-- The longest name of a defined weapon, and of its label.
local MAX_NAME = 64
local MAX_LABEL = 128
-- The most damage one hit may take, in points of a 100-point bar (Fight.SetWeaponDamage's).
local MAX_DAMAGE = 1000
-- The farthest a defined weapon may reach, in metres (the referee's own range for every shot).
local MAX_RANGE = 1500
-- The largest headshot multiplier.
local MAX_HEADSHOT = 10
-- The keys a definition may have. `clip`, `fireRate` and `recoil` are read and must be nil:
-- this build has no verified way to apply them.
local KEYS = { 'base', 'label', 'damage', 'range', 'headshot', 'clip', 'fireRate', 'recoil' }
local NOT_YET = { 'clip', 'fireRate', 'recoil' }

-- Defined weapons by name, and the defined weapon each player holds (by player id).
local defined = {}
local holders = {}

local function data(self) return api.Data(self) end

-- A number from `low` to `high`, or nil.
local function number(where, key, value, low, high)
    if value == nil then return nil end
    if type(value) ~= 'number' or value ~= value or value < low or value > high then
        api.Fail('%s: %s must be a number from %s to %s, not %s', where, key, low, high, tostring(value))
    end
    return value + 0.0
end

-- The rule the referee gets for a player holding `weapon` (nil: no defined weapon).
local function rule(player, weapon)
    -- Without the server (the runtime's own tests) there is no referee to tell.
    if not P.fightRule then return end
    local variant = nil
    if weapon then
        local values = data(weapon)
        variant = { name = values.name, damage = values.damage, range = values.range,
            headshot = values.headshot }
    end
    local ok, why = P.fightRule({ rule = 'variant', player = player, weapon = weapon and data(weapon).base or 0,
        variant = variant })
    if not ok then api.Fail('Weapon: %s', why) end
end

function api.DefinedWeapon(value)
    if api.Is(value, 'Weapon') then return value end
    if type(value) == 'string' then return defined[value] end
    return nil
end

function api.HoldWeapon(player, weapon)
    if holders[player] == nil and weapon == nil then return end
    holders[player] = weapon and data(weapon).name or nil
    rule(player, weapon)
end

function api.HeldWeapon(player)
    local name = holders[player]
    return name and defined[name] or nil
end

-- Tell the referee again about every player who holds `weapon` (its values changed).
local function retell(weapon)
    local name = data(weapon).name
    for player, held in pairs(holders) do
        if held == name then rule(player, weapon) end
    end
end

Weapon:Function('Define', function(name, definition)
    local where = 'Weapon.Define'
    api.Arg(where, 1, name, 'string', 'name')
    if #name < 1 or #name > MAX_NAME or not name:match('^[%w_%-%.]+$') then
        api.Fail('%s: argument 1 (name) is 1 to %d letters, digits, _, - or ., not %q', where, MAX_NAME, name)
    end
    if defined[name] then api.Fail("%s: '%s' is defined already", where, name) end
    api.Arg(where, 2, definition, 'table', 'definition')
    for key in pairs(definition) do
        local known = false
        for _, k in ipairs(KEYS) do known = known or key == k end
        if not known then api.Unknown(where, key, KEYS) end
    end
    for _, key in ipairs(NOT_YET) do
        if definition[key] ~= nil then
            api.Fail('%s: %s is not applied in this build yet; leave it out', where, key)
        end
    end
    if definition.base == nil then
        api.Fail("%s: base must name one of the game's weapons (its WEAPONSPEC_ name or hash)", where)
    end
    local base = api.WeaponHash(where, 2, definition.base)
    if base == 0 then api.Fail('%s: base must name a weapon, not 0', where) end
    local label = definition.label
    if label ~= nil and (type(label) ~= 'string' or #label > MAX_LABEL) then
        api.Fail('%s: label must be text of at most %d bytes', where, MAX_LABEL)
    end
    local weapon = Weapon:New({
        name = name,
        base = base,
        label = label or name,
        damage = number(where, 'damage', definition.damage, 0, MAX_DAMAGE),
        range = number(where, 'range', definition.range, 1, MAX_RANGE),
        headshot = number(where, 'headshot', definition.headshot, 1, MAX_HEADSHOT) or 1.0,
    })
    defined[name] = weapon
    return weapon
end)

Weapon:Function('Get', function(name)
    api.Arg('Weapon.Get', 1, name, 'string', 'name')
    return defined[name]
end)

Weapon:Function('All', function()
    local list = {}
    for _, weapon in pairs(defined) do list[#list + 1] = weapon end
    table.sort(list, function(a, b) return data(a).name < data(b).name end)
    return list
end)

Weapon:Property('Name', function(self) return data(self).name end)
Weapon:Property('Base', function(self) return data(self).base end)
Weapon:Property('Label', function(self) return data(self).label end)

Weapon:Method('GetDamage', function(self) return data(self).damage end)
Weapon:Method('GetRange', function(self) return data(self).range end)
Weapon:Method('GetHeadshot', function(self) return data(self).headshot end)

Weapon:Method('SetDamage', function(self, damage)
    data(self).damage = number('weapon:SetDamage', 'damage', damage, 0, MAX_DAMAGE)
    retell(self)
    return true
end)

Weapon:Method('SetRange', function(self, range)
    data(self).range = number('weapon:SetRange', 'range', range, 1, MAX_RANGE)
    retell(self)
    return true
end)

Weapon:Method('SetHeadshot', function(self, headshot)
    data(self).headshot = number('weapon:SetHeadshot', 'headshot', headshot, 1, MAX_HEADSHOT) or 1.0
    retell(self)
    return true
end)
