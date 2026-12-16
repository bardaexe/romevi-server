-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Handler: what registering a hook, an event or a page callback returns (3.31).
local api = ...

local Handler = api.Class('Handler', { var = 'handler' })

Handler:Method('Remove', function(self)
    return api.Unlisten(self)
end)

Handler:ToString(function(self)
    return 'Handler ' .. api.Data(self).id
end)
