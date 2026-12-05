-- SPDX-License-Identifier: GPL-3.0-or-later
-- Original callback combinators for the Leonida Lua host.
local Async = {}
function Async.parallelLimit(tasks, limit, complete)
    assert(type(tasks) == 'table' and #tasks <= 256, 'expected at most 256 tasks')
    assert(math.type(limit) == 'integer' and limit >= 1 and limit <= 32, 'concurrency must be 1 to 32')
    assert(type(complete) == 'function', 'completion callback required')
    for _, task in ipairs(tasks) do assert(type(task) == 'function', 'task must be callable') end
    local nextTask, active, finished, results = 1, 0, 0, {}
    local pumping, ended, failed = false, false, false
    local pump
    pump = function()
        if pumping or ended or failed then return end
        pumping = true
        while active < limit and nextTask <= #tasks do
            local index = nextTask
            nextTask, active = nextTask + 1, active + 1
            local answered = false
            local ok, err = pcall(tasks[index], function(result)
                if answered or failed then return end
                answered = true
                results[index] = result
                active, finished = active - 1, finished + 1
                pump()
            end)
            if not ok then failed = true; pumping = false; error(err, 0) end
        end
        pumping = false
        if finished == #tasks and not ended then ended = true; complete(results) end
    end
    pump()
end
function Async.parallel(tasks, complete) return Async.parallelLimit(tasks, 32, complete) end
function Async.series(tasks, complete) return Async.parallelLimit(tasks, 1, complete) end
exports('getSharedObject', function() return Async end)
