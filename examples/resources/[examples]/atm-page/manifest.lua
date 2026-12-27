-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- atm-page: a bank of the resource's own at the game's cash machines. With `atms = false`
-- under [places] in server.toml the game's machines are closed; an in-game function finds the nearest one, shows
-- the player's balance on a page above it, and the keys E and R, or a click after H, deposit and withdraw through
-- the server's money.
description 'A page of its own at the cash machines, with the server keeping the money'

scripts { 'server.lua' }

dui_page 'ui/atm.html'
files {
    'ui/atm.html',
    'ui/atm.css',
    'ui/atm.js',
}
