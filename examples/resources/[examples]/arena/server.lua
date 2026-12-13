-- Where each team comes back, and the safe zone around it (no one in it hurts or is hurt).
local SPAWNS = {
    red = { x = -1020.0, y = -2730.0, z = 20.0, heading = 0.0 },
    blue = { x = -960.0, y = -2650.0, z = 20.0, heading = 3.14 },
}
local SAFE_RADIUS = 15.0
-- How long the dead wait, in milliseconds.
local RESPAWN_AFTER = 5000

local teams = {}
local score = { red = 0, blue = 0 }

for team, spawn in pairs(SPAWNS) do
    AddSafeZone('arena:' .. team, spawn.x, spawn.y, spawn.z, SAFE_RADIUS)
end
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
    print(('%s hit %s for %.0f (%.0f left)'):format(
        GetPlayerName(hit.attacker), GetPlayerName(source), hit.damage, hit.health))
end)

AddEventHandler('romevi:playerDied', function(death)
    local player = source
    if death.killer and teams[death.killer] then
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
