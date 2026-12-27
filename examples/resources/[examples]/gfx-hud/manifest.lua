-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- gfx-hud: a speedometer drawn by the game's own UI player, from a game movie of the resource.
--
-- The movie (hud/speed.gfx) has no script: build_movie.py writes it from shapes, text fields and
-- frames. An in-game function (server.lua) shows it and writes the speed into it.
description 'A speedometer drawn as a game movie'

scripts { 'server.lua' }

gfx_movie 'hud/speed.gfx'
