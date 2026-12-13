-- Where each team comes back, and the safe zone around it (no one in it hurts or is hurt).
local SPAWNS = {
    red = { x = -1020.0, y = -2730.0, z = 20.0, heading = 0.0 },
    blue = { x = -960.0, y = -2650.0, z = 20.0, heading = 3.14 },
}
local SAFE_RADIUS = 15.0
-- How long the dead wait, in milliseconds.
local RESPAWN_AFTER = 5000
-- Where the air strikes fall (the middle of the arena), how widely, and how often.
local STRIKE_AT = { x = -990.0, y = -2690.0, z = 20.0 }
local STRIKE_SPREAD = 30.0
local STRIKE_EVERY = 120000
-- Explosion types (numbered as the script natives' explosionType).
local GRENADE, ROCKET, TEAR_GAS = 0, 4, 21

local teams = {}
local score = { red = 0, blue = 0 }

for team, spawn in pairs(SPAWNS) do
    AddSafeZone('arena:' .. team, spawn.x, spawn.y, spawn.z, SAFE_RADIUS)
    -- Nothing explodes, is launched or burns there either.
    AddNoBlastZone('arena:' .. team, spawn.x, spawn.y, spawn.z, SAFE_RADIUS)
end
-- Grenades hurt less here (80 points at the centre, nothing beyond 6 m), and no tear gas.
SetExplosionDamage(GRENADE, 80, 6.0)
SetExplosionAllowed(TEAR_GAS, false)
-- Teammates do not hurt each other.
SetFriendlyFire(false)
-- One revolver (its weapon key) hits harder here than the server's table says (45 of 100).
SetWeaponDamage(0x63900E61, 60)

local function smaller_team()
    local red, blue = 0, 0
    for _, team in pairs(teams) do
        if team == 'red' then red = red + 1 else blue = blue + 1 end
    end
    return red <= blue and 'red' or 'blue'
end

local function spawn(player)
    local at = SPAWNS[teams[player]]
    SpawnPlayer(player, at.x, at.y, at.z, at.heading)
end

AddEventHandler('playerJoining', function()
    local player = source
    teams[player] = smaller_team()
    SetPlayerTeam(player, teams[player])
    print(('%s joins %s'):format(GetPlayerName(player), teams[player]))
    spawn(player)
end)

AddEventHandler('playerDropped', function()
    teams[source] = nil
end)

AddEventHandler('romevi:playerDamaged', function(hit)
    -- An explosion or fire of nobody's names no attacker.
    local by = hit.attacker and GetPlayerName(hit.attacker) or 'the arena'
    print(('%s hit %s for %.0f (%.0f left)%s'):format(
        by, GetPlayerName(source), hit.damage, hit.health,
        hit.cause and (' by ' .. hit.cause) or ''))
end)

AddEventHandler('romevi:explosion', function(explosion)
    if explosion.owner then
        print(('%s set off a type %d explosion'):format(
            GetPlayerName(explosion.owner), explosion.type))
    end
end)

AddEventHandler('romevi:projectile', function()
    print(('%s launched a projectile'):format(GetPlayerName(source)))
end)

-- Now and then a rocket falls somewhere in the middle, blamed on nobody.
local function strike()
    local x = STRIKE_AT.x + (math.random() * 2 - 1) * STRIKE_SPREAD
    local y = STRIKE_AT.y + (math.random() * 2 - 1) * STRIKE_SPREAD
    AddExplosion(x, y, STRIKE_AT.z, ROCKET)
    print(('air strike at %.0f, %.0f'):format(x, y))
    SetTimeout(STRIKE_EVERY, strike)
end
SetTimeout(STRIKE_EVERY, strike)

AddEventHandler('romevi:playerDied', function(death)
    local player = source
    -- Killing oneself (one's own grenade) scores nothing.
    if death.killer and death.killer ~= player and teams[death.killer] then
        local team = teams[death.killer]
        score[team] = score[team] + 1
        print(('%s killed %s · red %d, blue %d'):format(
            GetPlayerName(death.killer), GetPlayerName(player), score.red, score.blue))
    else
        print(('%s died'):format(GetPlayerName(player)))
    end
    SetTimeout(RESPAWN_AFTER, function()
        if teams[player] then
            spawn(player)
        end
    end)
end)
