-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Event (3.15): a resource's own events, between resources on the server. Emitted events are
-- delivered at the next tick, to every resource that hears them, in the order they started.
local api, P = ...
local select = select
local running = coroutine.running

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

-- Cancel the hook or event whose handler is running, before it first waits: a hook that asks
-- is refused (as returning false does), and a resource's own event goes to no handler after
-- this one. `P.handling` names the handler while it runs up to its first wait (classes/event.rs).
Event:Function('Cancel', function()
    local handling = P.handling
    if not handling or handling.thread ~= running() then
        api.Fail('Event.Cancel: call it in a handler of a hook or an event, before it first waits')
    end
    if not handling.cancellable then
        api.Fail('Event.Cancel: this hook cannot be cancelled; only hooks that ask and events can')
    end
    handling.cancelled = true
end)
