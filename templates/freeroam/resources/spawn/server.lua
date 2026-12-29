-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Where players come into the world, one after the other: x, y, z and the way they face, in
-- degrees. Add your own; the server's death.respawn_points say where they come back.
local SPAWNS = {
    Vector4(-990.0, -2700.0, 20.0, 90.0),
    Vector4(-1020.0, -2730.0, 20.0, 0.0),
    Vector4(-960.0, -2650.0, 20.0, 180.0),
}

local joined = 0

Player.OnJoining(function(player)
    player:Spawn(SPAWNS[joined % #SPAWNS + 1])
    joined = joined + 1
end)
