-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- nui-demo: a page the server drives.
--
-- The page below is sent to every player and drawn over their game; server.lua talks to it.
description 'A page over the game, driven from the server'

scripts { 'server.lua' }

ui_page 'ui/index.html'
files {
    'ui/index.html',
    'ui/style.css',
    'ui/app.js',
}
