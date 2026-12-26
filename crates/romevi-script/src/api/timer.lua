-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Timer (3.23): calls after a delay, or every so often. Each call runs as a thread; a call of
-- an Every timer that is still waiting when the next is due is not started again until it ends.
local api, P = ...

local Timer = api.Class('Timer', { var = 'timer' })

local function make(where, ms, fn, every)
    ms = api.Milliseconds(where, 1, ms)
    api.Arg(where, 2, fn, 'function', 'fn')
    local id = P.timer(ms, every, fn)
    if not id then
        api.Fail('%s: a resource has at most 128 threads and timers', where)
    end
    return Timer:New({ id = id, ms = ms, every = every })
end

Timer:Function('After', function(ms, fn) return make('Timer.After', ms, fn, false) end)
Timer:Function('Every', function(ms, fn) return make('Timer.Every', ms, fn, true) end)
Timer:Function('Now', function() return P.now() end)
Timer:Function('ServerNow', function() return P.serverNow() end)

Timer:Method('Cancel', function(self) return P.cancelTimer(api.Data(self).id) end)
Timer:Method('IsActive', function(self) return P.timerActive(api.Data(self).id) end)

Timer:ToString(function(self)
    local state = api.Data(self)
    return ('Timer (%s %d ms)'):format(state.every and 'every' or 'after', state.ms)
end)
