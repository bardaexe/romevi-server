-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- This example also shows Pluto's own syntax: an enum, a class, a switch and text with values in
-- it ($"..."). The other examples are written in what Pluto shares with Lua.

-- Explosion types, by the game's numbers.
enum class Explosion begin
    GRENADE = 0,
    BZ_GAS = 14,
    ROCKET = 38
end

-- The radius around a team's spawn where nothing explodes, is launched or burns.
local SAFE_RADIUS = 15.0
-- How long the dead wait, in milliseconds.
local RESPAWN_AFTER = 5000
-- Where the air strikes fall (the middle of the arena), how widely, and how often.
local STRIKE_AT = Vector3(-990.0, -2690.0, 20.0)
local STRIKE_SPREAD = 30.0
local STRIKE_EVERY = 120000

local teamOf = {}  -- player -> their Team

-- A side of the match: its name, where it comes back (the spawn's fourth number is the heading,
-- in degrees) and its kills.
local class Team
    function __construct(public name, public spawn)
        self.score = 0
        World.AddNoBlastZone($"arena:{name}", spawn:ToVector3(), SAFE_RADIUS)
    end

    function countPlayers()
        local count = 0
        for _, team in pairs(teamOf) do
            if team == self then count += 1 end
        end
        return count
    end
end

local red = new Team('red', Vector4(-1020.0, -2730.0, 20.0, 0.0))
local blue = new Team('blue', Vector4(-960.0, -2650.0, 20.0, 180.0))

-- Grenades hurt less here (80 points at the centre, nothing beyond 6 m), a rocket hurts far, and there is no BZ gas.
World.SetExplosionDamage(Explosion.GRENADE, 80, 6.0)
World.SetExplosionDamage(Explosion.ROCKET, 100, 10.0)
World.SetExplosionAllowed(Explosion.BZ_GAS, false)
-- Teammates do not hurt each other.
Fight.SetFriendlyFire(false)
-- One revolver (by its weapon hash) hits harder here than the server's table says (45 of 100).
Fight.SetWeaponDamage(0x63900E61, 60)

local function scoreLine()
    return $"red {red.score}, blue {blue.score}"
end

Player.OnJoining(function(player)
    local team = red:countPlayers() <= blue:countPlayers() and red or blue
    teamOf[player] = team
    player:SetTeam(team.name)
    print($"{player.Name} joins {team.name}")
    player:Spawn(team.spawn)
end)

Player.OnLeft(function(player)
    teamOf[player] = nil
end)

Command.Register('arena', function(player, args)
    switch args[1] do
        case 'score':
            return scoreLine()
        case 'players':
            return $"red {red:countPlayers()}, blue {blue:countPlayers()}"
        case 'team':
            if not player then return 'Players only' end
            return $"You play for {teamOf[player]?.name ?? 'nobody'}"
        default:
            return 'Usage: arena score, arena players or arena team'
    end
end)

Player.OnDamaged(function(player, hit)
    -- An explosion or a fire nobody started has no attacker.
    local by = hit.attacker and tostring(hit.attacker) or 'the arena'
    print(('%s hit %s for %.0f (%.0f left)%s'):format(
        by, player.Name, hit.damage, hit.health, hit.cause and $" by {hit.cause}" or ''))
end)

World.OnExplosion(function(explosion)
    if explosion.owner then
        print($"{explosion.owner.Name} set off a type {explosion.type} explosion")
    end
end)

World.OnProjectile(function(player)
    print($"{player.Name} launched a projectile")
end)

-- Now and then a rocket falls somewhere in the middle, blamed on nobody.
Timer.Every(STRIKE_EVERY, function()
    local x = STRIKE_AT.x + (math.random() * 2 - 1) * STRIKE_SPREAD
    local y = STRIKE_AT.y + (math.random() * 2 - 1) * STRIKE_SPREAD
    World.CreateExplosion(Vector3(x, y, STRIKE_AT.z), Explosion.ROCKET)
    print(('air strike at %.0f, %.0f'):format(x, y))
end)

Player.OnDied(function(player, death)
    local killer = death.killer
    -- Killing oneself (one's own grenade) scores nothing, and only players are on a team.
    if killer and killer != player and teamOf[killer] then
        teamOf[killer].score += 1
        print($"{killer.Name} killed {player.Name} · {scoreLine()}")
    else
        print($"{player.Name} died")
    end
    Thread.Wait(RESPAWN_AFTER)
    if teamOf[player] then
        player:Spawn(teamOf[player].spawn)
    end
end)
