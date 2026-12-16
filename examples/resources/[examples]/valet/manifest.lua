-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- valet: shared vehicles kept, locked and ghosted by a resource.
--
-- The server decides who sits where and which game simulates each vehicle; this resource only
-- says no when it wants to (a handler that returns false), changes vehicles through the
-- Vehicle class, and keeps parked cars across restarts in its own storage.
description 'Park, lock and ghost shared vehicles; parked cars come back after a restart'

scripts { 'server.lua' }
