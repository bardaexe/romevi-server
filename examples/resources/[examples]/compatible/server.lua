-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- `class` is a keyword of Pluto; in compatible mode it is a name like any other.
local class = 'compact'

Command.Register('compatible', function()
    return 'This class of car: ' .. class
end)
