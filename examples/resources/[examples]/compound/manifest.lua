-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- compound: a guarded compound every player shares, with a locked gate and pickups.
--
-- The server keeps the guards, the gate and the pickups; a nearby player's game simulates each
-- guard and walks its patrol. Players hurt guards through the server's referee, the gate opens
-- for everyone when the last guard falls, and each pickup goes to the first player who reaches it.
description 'A guarded compound: shared guards on patrol, a gate locked until they fall, pickups'

scripts { 'server.lua' }
