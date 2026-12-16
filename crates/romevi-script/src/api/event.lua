-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Event (3.15): a resource's own events, between resources on the server. Emitted events are
-- delivered at the next tick, to every resource that hears them, in the order they started.
local api, P = ...
local select = select

local Event = api.Group('Event')

local function name(where, value)
    value = api.Arg(where, 1, value, 'string', 'name')
    if #value < 1 or #value > 64 then
        api.Fail('%s: an event name is 1 to 64 characters, not %d', where, #value)
    end
    return value
end

Event:Function('On', function(event, fn)
    return api.Listen('event ' .. name('Event.On', event), fn, 'Event.On')
end)

Event:Function('Emit', function(event, ...)
    event = name('Event.Emit', event)
    for i = 1, select('#', ...) do
        api.Crossable((select(i, ...)), 'Event.Emit')
    end
    if not P.emit(event, ...) then
        api.Fail('Event.Emit: at most 256 events wait for the next tick; emit fewer at once')
    end
end)
