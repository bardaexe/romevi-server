-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Permission (3.17): asking the server's ACE lists.
local api, P = ...

local Permission = api.Group('Permission')

-- Whether `principal` is allowed `object`; `where` names the call in errors.
function api.Allowed(where, principal, object)
    local allowed, why = P.allowed(principal, object)
    if allowed == nil then api.Fail('%s: %s', where, why) end
    return allowed
end

Permission:Function('IsAllowed', function(principal, object)
    api.Arg('Permission.IsAllowed', 1, principal, 'string', 'principal')
    api.Arg('Permission.IsAllowed', 2, object, 'string', 'object')
    return api.Allowed('Permission.IsAllowed', principal, object)
end)
