-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Where each team comes back (the fourth number is the heading, in degrees), and the safe zone
-- around it: no one in it hurts or is hurt, and nothing explodes, is launched or burns there.
local SPAWNS = {
    red = Vector4(-1020.0, -2730.0, 20.0, 0.0),
    blue = Vector4(-960.0, -2650.0, 20.0, 180.0),
}
local SAFE_RADIUS = 15.0
-- How long the dead wait, in milliseconds.
local RESPAWN_AFTER = 5000
-- Where the air strikes fall (the middle of the arena), how widely, and how often.
local STRIKE_AT = Vector3(-990.0, -2690.0, 20.0)
local STRIKE_SPREAD = 30.0
local STRIKE_EVERY = 120000
-- Explosion types, by the game's numbers.
local GRENADE, ROCKET, TEAR_GAS = 0, 4, 21

local teams = {}  -- player -> 'red' or 'blue'
local score = { red = 0, blue = 0 }

for team, spawn in pairs(SPAWNS) do
    Fight.AddSafeZone('arena:' .. team, spawn:ToVector3(), SAFE_RADIUS)
    World.AddNoBlastZone('arena:' .. team, spawn:ToVector3(), SAFE_RADIUS)
end
-- Grenades hurt less here (80 points at the centre, nothing beyond 6 m), and no tear gas.
World.SetExplosionDamage(GRENADE, 80, 6.0)
World.SetExplosionAllowed(TEAR_GAS, false)
-- Teammates do not hurt each other.
Fight.SetFriendlyFire(false)
-- One revolver (by its weapon hash) hits harder here than the server's table says (45 of 100).
Fight.SetWeaponDamage(0x63900E61, 60)

local function smallerTeam()
    local red, blue = 0, 0
    for _, team in pairs(teams) do
        if team == 'red' then red = red + 1 else blue = blue + 1 end
    end
    return red <= blue and 'red' or 'blue'
end

Player.OnJoining(function(player)
    teams[player] = smallerTeam()
    player:SetTeam(teams[player])
    print(('%s joins %s'):format(player.Name, teams[player]))
    player:Spawn(SPAWNS[teams[player]])
end)

Player.OnLeft(function(player)
    teams[player] = nil
end)

Player.OnDamaged(function(player, hit)
    -- An explosion or a fire nobody started has no attacker.
    local by = hit.attacker and tostring(hit.attacker) or 'the arena'
    print(('%s hit %s for %.0f (%.0f left)%s'):format(
        by, player.Name, hit.damage, hit.health, hit.cause and (' by ' .. hit.cause) or ''))
end)

World.OnExplosion(function(explosion)
    if explosion.owner then
        print(('%s set off a type %d explosion'):format(explosion.owner.Name, explosion.type))
    end
end)

World.OnProjectile(function(player)
    print(('%s launched a projectile'):format(player.Name))
end)

-- Now and then a rocket falls somewhere in the middle, blamed on nobody.
Timer.Every(STRIKE_EVERY, function()
    local x = STRIKE_AT.x + (math.random() * 2 - 1) * STRIKE_SPREAD
    local y = STRIKE_AT.y + (math.random() * 2 - 1) * STRIKE_SPREAD
    World.CreateExplosion(Vector3(x, y, STRIKE_AT.z), ROCKET)
    print(('air strike at %.0f, %.0f'):format(x, y))
end)

Player.OnDied(function(player, death)
    local killer = death.killer
    -- Killing oneself (one's own grenade) scores nothing, and only players are on a team.
    if killer and killer ~= player and teams[killer] then
        score[teams[killer]] = score[teams[killer]] + 1
        print(('%s killed %s · red %d, blue %d'):format(killer.Name, player.Name, score.red, score.blue))
    else
        print(('%s died'):format(player.Name))
    end
    Thread.Wait(RESPAWN_AFTER)
    if teams[player] then
        player:Spawn(SPAWNS[teams[player]])
    end
end)
