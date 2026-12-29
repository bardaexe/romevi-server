-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Puts every player who joins into the world, unless another resource does.
-- After a death the server brings them back by itself: [death] in server.toml.

-- Where they stand, one after the other: x, y, z and the way they face, in degrees.
local SPAWN_POINTS = {
    Vector4(-1020.0, -2730.0, 3.0, 0.0),
    Vector4(-1016.0, -2730.0, 3.0, 0.0),
    Vector4(-1020.0, -2726.0, 3.0, 0.0),
    Vector4(-1016.0, -2726.0, 3.0, 0.0),
}

-- Who they are while they have no skin of their own: ped models, each in its first outfit.
-- With an empty list they are the game's own character.
local LOOKS = {
    'a_f_x_aa_daywear_casual_mixed_mid_00',
    'a_m_x_aa_localdaywear_casual_mixed_mid_00',
}

-- How long other resources have to spawn a new player before this one does.
local OTHERS_FIRST_MS = 1000
-- How often a player whose spawn another resource holds is looked at again.
local HELD_CHECK_MS = 250

-- The skins of the looks, in the same order.
local skins = {}
for number, model in ipairs(LOOKS) do
    local outfit = Wardrobe.GetOutfits(model)[1]
    skins[number] = {
        model = model,
        pieces = outfit and outfit.pieces,
        variants = outfit and outfit.variants,
    }
end

local joined = 0

-- The entry of the list whose turn it is; nil from an empty one.
local function nextOf(list) return list[joined % math.max(#list, 1) + 1] end

-- Whether no other resource spawns the player. While one holds their spawn, this waits.
local function isLeftToUs(player)
    while player:GetSpawnState() == 'held' do Thread.Wait(HELD_CHECK_MS) end
    return player:GetSpawnState() == 'none'
end

-- Gives the player the skin and waits until their game has made it. When it could not, the
-- server's log says so and they are the game's own character.
local function dress(player, skin)
    player:SetSkin(skin):Then(nil, function() end):Await()
end

local function spawn(player)
    local point, skin = nextOf(SPAWN_POINTS), nextOf(skins)
    joined = joined + 1

    Thread.Wait(OTHERS_FIRST_MS)
    if isLeftToUs(player) and skin and not player:GetSkin() then dress(player, skin) end
    -- The camera comes down from the sky onto the player by itself.
    if isLeftToUs(player) then player:Spawn(point) end
end

Player.OnJoining(spawn)

-- Players who were here before this resource started.
for _, player in ipairs(Player.All()) do
    Thread.Create(function() spawn(player) end)
end
