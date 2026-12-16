-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- coffee-shop: a counter with the game's own prompt that opens a menu of the game's own.
--
-- The server decides everything: the game only reports that a player used the counter or chose a
-- row, and the server checks it before these hooks run. Buying takes the player's cash, as the
-- server keeps it.
description 'A coffee counter: the game prompt opens a menu; buying takes cash'

scripts { 'server.lua' }
