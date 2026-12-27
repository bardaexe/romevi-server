-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- atm-screen: the server's own bank on the glass of the game's cash machines. While a player
-- uses a machine (the game walks them up, `set atms on`), the machine's screen shows this
-- resource's page instead of the game's menu; the page's buttons move money with the server's
-- own methods.
description "A bank page on the game's cash machines"

scripts { 'server.lua' }

dui_page 'ui/bank.html'
files {
    'ui/bank.html',
    'ui/bank.js',
}
