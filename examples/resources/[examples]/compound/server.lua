-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- The compound: its guards, its gate and what lies inside. Move the positions to a spot of your
-- choosing; the models are the game's own names.
local GUARD_MODEL = 's_m_x_aa_securityguard_00'
local GUARD_WEAPON = 'WEAPONSPEC_PISTOL_SERVICE_DEFAULT'
local GATE = { model = 'prop_am_gate_compound_02b_l', at = Vector3(-975.0, -2700.0, 20.0) }
local PICKUPS = {
    { model = 'prop_am_com_bag_firstaid_01a', at = Vector3(-985.0, -2702.0, 20.0), respawnMs = 60000 },
    { model = 'prop_am_com_bag_firstaid_01a', at = Vector3(-985.0, -2698.0, 20.0), respawnMs = 120000 },
}
-- Each guard walks between two points.
local PATROLS = {
    { Vector3(-990.0, -2690.0, 20.0), Vector3(-970.0, -2690.0, 20.0) },
    { Vector3(-990.0, -2710.0, 20.0), Vector3(-970.0, -2710.0, 20.0) },
    { Vector3(-990.0, -2695.0, 20.0), Vector3(-990.0, -2705.0, 20.0) },
}

local guards = {}   -- ped -> { patrol, leg }
local alive = 0
local pickups = {}  -- pickup -> its line of PICKUPS

-- Guards hate players and stick together.
local group = RelationshipGroup.Create('COMPOUND_GUARDS')
group:SetFeeling(RelationshipGroup.Get('PLAYER'), 'hate')
group:SetFeeling(group, 'companion')

-- The gate is the map's own: the server locks and unlocks it for everyone.
local gate = Door.Add('gate', GATE.model, GATE.at)

-- Send a guard to the point it is walking to.
local function patrol(ped)
    local guard = guards[ped]
    ped:GoTo(guard.patrol[guard.leg])
end

local function setUp()
    for ped in pairs(guards) do ped:Delete() end
    guards, alive = {}, 0
    for _, points in ipairs(PATROLS) do
        local ped = Ped.Create(GUARD_MODEL, points[1])
        ped:SetGroup(group)
        ped:GiveWeapon(GUARD_WEAPON)
        ped:SetArmour(50)
        guards[ped] = { patrol = points, leg = 2 }
        alive = alive + 1
        patrol(ped)
    end
    gate:SetLocked(true)
    if next(pickups) == nil then
        for _, line in ipairs(PICKUPS) do
            pickups[Pickup.Create(line.model, line.at, line.respawnMs)] = line
        end
    end
end

-- A guard reached its point: on to the other one.
Ped.OnTaskEnded(function(ped, task)
    local guard = guards[ped]
    if guard and task == 'goTo' then
        guard.leg = guard.leg % 2 + 1
        patrol(ped)
    end
end)

-- A player who hurts a guard is fought by every guard still standing.
Ped.OnDamaged(function(ped, hit)
    local attacker = hit.attacker
    -- Only a player's hit counts: a ped's id finds no player.
    if not guards[ped] or not attacker or Player.Get(attacker.Id) ~= attacker then return end
    for guard in pairs(guards) do
        if not guard:IsDead() then guard:Attack(attacker) end
    end
end)

-- The last guard down opens the gate for everyone.
Ped.OnDied(function(ped, death)
    if not guards[ped] then return end
    alive = alive - 1
    local killer = death.killer and tostring(death.killer) or 'nobody'
    print(('compound: a guard fell (%s); %d left'):format(killer, alive))
    if alive == 0 then
        gate:SetLocked(false)
        print('compound: the gate is open')
    end
end)

-- Nothing inside is taken while a guard stands.
Pickup.OnPickingUp(function(pickup)
    if pickups[pickup] and alive > 0 then return false end
end)

Pickup.OnCollected(function(pickup, player)
    local line = pickups[pickup]
    if line then
        print(('compound: %s took a pickup; it comes back in %d s'):format(player.Name, line.respawnMs // 1000))
    end
end)

-- /compound: guards back on patrol and the gate locked again.
Command.Register('compound', function()
    setUp()
    print('compound: guards on patrol, gate locked')
end, { restricted = true, help = 'Put the guards back on patrol and lock the gate' })

setUp()
