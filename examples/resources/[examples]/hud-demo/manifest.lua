-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- hud-demo: a HUD drawn by the resource's page, fed by an in-game function.
--
-- The server writes the function that runs in each player's game (server.lua); the game runs
-- it every frame and talks to the page directly. The server only starts it and hears reports.
description 'A HUD fed by an in-game function'

scripts { 'server.lua' }

ui_page 'ui/index.html'
files {
    'ui/index.html',
    'ui/style.css',
    'ui/app.js',
}
