-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Thread (3.22): a resource's own threads, and waiting in any of them.
local api, P = ...
local select, unpack = select, table.unpack

local Thread = api.Group('Thread')

-- Milliseconds: a whole number, 0 or more; nothing is 0.
function api.Milliseconds(where, index, value, optional)
    value = api.Arg(where, index, value, optional and 'integer?' or 'integer', 'ms') or 0
    if value < 0 then
        api.Fail('%s: argument %d (ms) must be 0 or more, not %d', where, index, value)
    end
    return value
end

Thread:Function('Wait', function(ms)
    api.Wait(api.Milliseconds('Thread.Wait', 1, ms, true), 'Thread.Wait')
end)

Thread:Function('Create', function(fn, ...)
    api.Arg('Thread.Create', 1, fn, 'function', 'fn')
    local n, args = select('#', ...), { ... }
    if not P.spawn(function() return fn(unpack(args, 1, n)) end) then
        api.Fail('Thread.Create: a resource has at most 128 threads (waiting handlers and timers count)')
    end
end)
