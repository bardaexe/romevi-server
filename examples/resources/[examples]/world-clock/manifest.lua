-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- world-clock: a page drawn into the world. An in-game function puts the resource's clock page
-- on a sign near the spawn, in every player's game, and sends it the game's time every second.
description 'A clock on a sign near the spawn, drawn by a page'

scripts { 'server.lua' }

-- The pages an in-game function may draw into the world. Their files go in `files`.
dui_page 'ui/clock.html'
files {
    'ui/clock.html',
    'ui/clock.css',
    'ui/clock.js',
}
