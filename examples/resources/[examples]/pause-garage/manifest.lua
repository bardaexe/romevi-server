-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- pause-garage: an entry with two pages in the game's own pause menu.
--
-- The server keeps the pages and what each player set in them; a player's game only reports which
-- row was pressed or changed, and the server checks it before these hooks run.
description 'A garage in the pause menu: a button, a switch, a gauge, a choice and a second page'

scripts { 'server.lua' }
