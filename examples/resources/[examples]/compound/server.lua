-- The compound: where it is, its door and what lies inside. The coordinates are placeholders
-- for a spot of the owner's choosing, and so are the models: the names in capitals below are
-- not real models. Set each to a GTA VI model name (models are the game's own; ROME VI
-- translates none, and GTA V's names are not this game's). A model is its name or its 64-bit
-- key (GetModelKey(name)); GetHashKey gives a 32-bit name hash, which is no model key.
local CENTRE = vector3(-980.0, -2700.0, 20.0)
local GUARD_MODEL = 'SET_A_GTA_VI_GUARD_PED_MODEL'
local GUARD_WEAPON = GetHashKey('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')
-- The compound's door in the door system: a hash of the resource's choosing, and the map's door
-- it names (its model, near where it is).
local DOOR = {
    hash = GetHashKey('compound_gate'),
    model = 'SET_A_GTA_VI_GATE_MODEL',
    at = vector3(-975.0, -2700.0, 20.0),
}
local PICKUPS = {
    { model = 'SET_A_GTA_VI_HEALTH_PICKUP_MODEL', at = vector3(-985.0, -2702.0, 20.0), respawn = 60 },
    { model = 'SET_A_GTA_VI_AMMO_PICKUP_MODEL', at = vector3(-985.0, -2698.0, 20.0), respawn = 120 },
}
-- Each guard walks between two points.
local PATROLS = {
    { vector3(-990.0, -2690.0, 20.0), vector3(-970.0, -2690.0, 20.0) },
    { vector3(-990.0, -2710.0, 20.0), vector3(-970.0, -2710.0, 20.0) },
    { vector3(-990.0, -2695.0, 20.0), vector3(-990.0, -2705.0, 20.0) },
}

local guards = {}   -- ped -> { patrol, leg }
local alive = 0
local pickups = {}  -- object -> its kind

local group = select(2, AddRelationshipGroup('COMPOUND_GUARDS'))
-- Guards hate players and like each other.
SetRelationshipBetweenGroups(5, group, GetHashKey('PLAYER'))
SetRelationshipBetweenGroups(0, group, group)

local function patrol(ped)
    local guard = guards[ped]
    local to = guard.patrol[guard.leg]
    TaskGoToCoordAnyMeans(ped, to.x, to.y, to.z, 1.0)
end

local function setUp()
    for ped in pairs(guards) do DeleteEntity(ped) end
    guards, alive = {}, 0
    for _, points in ipairs(PATROLS) do
        local ped = CreatePed(4, GUARD_MODEL, points[1].x, points[1].y, points[1].z, 0.0)
        SetPedRelationshipGroupHash(ped, group)
        GiveWeaponToPed(ped, GUARD_WEAPON, 120, false, true)
        SetPedArmour(ped, 50)
        guards[ped] = { patrol = points, leg = 2 }
        alive = alive + 1
        patrol(ped)
    end
    if not IsDoorRegisteredWithSystem(DOOR.hash) then
        AddDoorToSystem(DOOR.hash, DOOR.model, DOOR.at.x, DOOR.at.y, DOOR.at.z, false, false, false)
    end
    DoorSystemSetDoorState(DOOR.hash, 1)
    if next(pickups) == nil then
        for _, pickup in ipairs(PICKUPS) do
            local object = CreatePickup(pickup.model, pickup.at.x, pickup.at.y, pickup.at.z, pickup.respawn)
            pickups[object] = pickup
        end
    end
end

-- A guard reached its point: on to the other one.
AddEventHandler('romevi:pedTaskEnded', function(ended)
    local guard = guards[ended.ped]
    if guard and ended.task == 'goTo' then
        guard.leg = guard.leg % 2 + 1
        patrol(ended.ped)
    end
end)

-- A player who hurts a guard is fought by every guard still standing.
AddEventHandler('romevi:pedDamaged', function(damaged)
    if not guards[damaged.ped] or source == 0 then return end
    for ped in pairs(guards) do
        if not IsPedDeadOrDying(ped) then TaskCombatPed(ped, source) end
    end
end)

-- The last guard down opens the door for everyone.
AddEventHandler('romevi:pedDied', function(died)
    if not guards[died.ped] then return end
    alive = alive - 1
    local killer = source ~= 0 and GetPlayerName(source) or 'nobody'
    print(('compound: a guard fell (%s); %d left'):format(killer, alive))
    if alive == 0 then
        DoorSystemSetDoorState(DOOR.hash, 0)
        print('compound: the door is open')
    end
end)

-- Nothing inside is taken while a guard stands.
AddEventHandler('romevi:pickingUp', function(picking)
    if pickups[picking.pickup] and alive > 0 then CancelEvent() end
end)

AddEventHandler('romevi:pickupCollected', function(collected)
    local pickup = pickups[collected.pickup]
    if pickup then
        print(('compound: %s took a pickup; it comes back in %d s'):format(GetPlayerName(source), pickup.respawn))
    end
end)

-- /compound: guards back on patrol and the door locked again.
RegisterCommand('compound', function()
    setUp()
    print('compound: guards on patrol, door locked')
end, true)

setUp()
