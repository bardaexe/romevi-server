-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Where a player who is new here comes into the world: x, y, z and the way they face, in degrees.
local FIRST_SPAWN = Vector4(-990.0, -2700.0, 20.0, 90.0)

Player.OnJoining(function(player)
    player:Spawn(FIRST_SPAWN)
end)
