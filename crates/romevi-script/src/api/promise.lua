-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Promise (3.24): a value that arrives later.
--
-- A promise settles once, with values (Resolve) or a reason (Reject). Resolving with another
-- promise follows it. Then's callbacks run as soon as it settles, in the code that settled it;
-- they should not wait. Await waits in the running thread: it sleeps, and the settling wakes it
-- (it goes on at the next tick, or later in the same tick when that is still to come).
--
-- For the other files: api.NewPromise() makes a pending one; api.Resolve(p, ...) and
-- api.Reject(p, reason) settle it; api.Follow(p, onResolved, onRejected) runs one of the two
-- when it settles; api.AwaitSettled(state, where) waits for a state to settle. Its private state
-- (api.Data) is { state, values, queue, handled }, so a class built on Promise (Task) makes its
-- objects with that state too.
--
-- Making and settling a promise is cheap (a thousand fit in one resume, well inside the
-- instruction budget): the common paths call no helper they can do without.
--
-- A rejection nobody handles (no Then, no Await, no promise built on it) by the end of the tick
-- is the resource's error, with the traceback of where it was rejected: Rust calls
-- P.unhandledRejections after a tick in which P.rejected was set. A state with `handled` set is never reported (a Task's
-- failures are on the console already, or were asked for).
local api, P = ...
local select, error, rawequal, type, tostring, xpcall, setmetatable =
    select, error, rawequal, type, tostring, P.xpcall, P.setmetatable
local running = coroutine.running
local pack, unpack = table.pack, table.unpack
local data, traceback, quiet = api.DataTable, P.traceback, P.quiet

local Promise = api.Class('Promise', { var = 'promise' })

local PENDING, RESOLVED, REJECTED = 'pending', 'resolved', 'rejected'

function api.PromiseState()
    return { state = PENDING }
end

-- Rejected states nobody followed yet; cleared after each tick.
local unhandled, unhandledCount = {}, 0

local function settle(state, how, values, trace)
    if state.state ~= PENDING then return end
    state.state, state.values = how, values
    local queue = state.queue
    if queue then
        state.queue = nil
        for i = 1, #queue do queue[i]() end
    elseif how == REJECTED and not state.handled then
        local reason = values[1]
        if not (type(reason) == 'string' and reason:sub(1, #quiet) == quiet) then
            state.trace = trace or traceback()
            unhandledCount = unhandledCount + 1
            unhandled[unhandledCount] = state
            P.rejected = true
        end
    end
end

local function follow(promise, onResolved, onRejected)
    local state = data[promise]
    state.handled = true
    local function run()
        if state.state == RESOLVED then
            onResolved(unpack(state.values, 1, state.values.n))
        else
            onRejected(state.values[1])
        end
    end
    if state.state == PENDING then
        local queue = state.queue
        if queue then queue[#queue + 1] = run else state.queue = { run } end
    else
        run()
    end
end
api.Follow = follow

local function resolve(promise, ...)
    local state = data[promise]
    if state.state ~= PENDING or state.claimed then return end
    state.claimed = true
    local first = ...
    if type(first) == 'table' and select('#', ...) == 1 and api.Is(first, 'Promise') then
        if rawequal(first, promise) then
            settle(state, REJECTED, pack('a promise cannot be resolved with itself'))
            return
        end
        follow(first, function(...) settle(state, RESOLVED, pack(...)) end,
            function(reason) settle(state, REJECTED, pack(reason)) end)
        return
    end
    if state.queue == nil then
        -- Nobody follows it yet: nothing to run.
        state.state, state.values = RESOLVED, pack(...)
        return
    end
    settle(state, RESOLVED, pack(...))
end
api.Resolve = resolve

local function reject(promise, reason, trace)
    local state = data[promise]
    if state.state ~= PENDING or state.claimed then return end
    state.claimed = true
    settle(state, REJECTED, pack(reason), trace)
end
api.Reject = reject

-- The traceback of the last error `caught` saw: where a function given to a promise failed.
local lastTrace
local function caught(why)
    lastTrace = traceback()
    return why
end

local meta = Promise.meta
local function create()
    local promise = setmetatable({}, meta)
    data[promise] = { state = PENDING }
    return promise
end
api.NewPromise = create

Promise:Function('New', function(executor)
    if executor ~= nil and type(executor) ~= 'function' then
        api.Arg('Promise.New', 1, executor, 'function?', 'executor')
    end
    local promise = create()
    if executor then
        local ok, why = xpcall(executor, caught, function(...) resolve(promise, ...) end,
            function(reason) reject(promise, reason) end)
        if not ok then reject(promise, why, lastTrace) end
    end
    return promise
end)

-- What Rust reports after a tick: the reason and traceback of each rejection still unhandled.
function P.unhandledRejections()
    P.rejected = false
    if unhandledCount == 0 then return nil end
    local list, found = {}, 0
    for i = 1, unhandledCount do
        local state = unhandled[i]
        if not state.handled then
            found = found + 1
            list[found] = { tostring(state.values[1]), state.trace }
        end
        state.trace = nil
    end
    unhandled, unhandledCount = {}, 0
    return list
end

local function list(where, value)
    api.Arg(where, 1, value, 'table', 'promises')
    if api.ClassOf(value) then
        api.Fail('%s: argument 1 must be a list of promises, not a %s', where, api.ClassOf(value))
    end
    return api.WholeList(where, 'promises', value)
end

local function all(items)
    local promise, results, count, done = create(), {}, #items, 0
    for i = 1, count do
        local item = items[i]
        if api.Is(item, 'Promise') then
            follow(item, function(value)
                results[i] = value
                done = done + 1
                if done == count then resolve(promise, results) end
            end, function(reason) reject(promise, reason) end)
        else
            results[i] = item
            done = done + 1
        end
    end
    if done == count then resolve(promise, results) end
    return promise
end

Promise:Function('All', function(items) return all(list('Promise.All', items)) end)

Promise:Function('First', function(items)
    items = list('Promise.First', items)
    local promise = create()
    for i = 1, #items do
        local item = items[i]
        if api.Is(item, 'Promise') then
            follow(item, function(...) resolve(promise, ...) end, function(reason) reject(promise, reason) end)
        else
            resolve(promise, item)
        end
    end
    return promise
end)

Promise:Function('Map', function(items, fn)
    api.Arg('Promise.Map', 1, items, 'table', 'items')
    api.WholeList('Promise.Map', 'items', items)
    api.Arg('Promise.Map', 2, fn, 'function', 'fn')
    local mapped = {}
    for i = 1, #items do
        local ok, value = xpcall(fn, caught, items[i])
        if not ok then
            local failed = create()
            reject(failed, value, lastTrace)
            return failed
        end
        mapped[i] = value
    end
    return all(mapped)
end)

Promise:Method('Resolve', resolve)
Promise:Method('Reject', function(self, reason) reject(self, reason) end)

local function call(child, fn, ...)
    local results = pack(xpcall(fn, caught, ...))
    if results[1] then
        resolve(child, unpack(results, 2, results.n))
    else
        reject(child, results[2], lastTrace)
    end
end

Promise:Method('Then', function(self, onResolved, onRejected)
    api.Arg('promise:Then', 1, onResolved, 'function?', 'onResolved')
    api.Arg('promise:Then', 2, onRejected, 'function?', 'onRejected')
    local child = create()
    follow(self, function(...)
        if onResolved then call(child, onResolved, ...) else resolve(child, ...) end
    end, function(reason)
        if onRejected then call(child, onRejected, reason) else reject(child, reason) end
    end)
    return child
end)

-- Wait in the running thread until `state` settles. The thread is parked, and the settling
-- wakes it (P.wake). Where it cannot wait, api.Wait's error.
local function awaitSettled(state, where)
    if state.state ~= PENDING then return end
    if not api.CanWait() then api.Wait(0, where) end
    local thread, wake = running(), P.wake
    local function waker() wake(thread) end
    local queue = state.queue
    if queue then queue[#queue + 1] = waker else state.queue = { waker } end
    -- A wake for nothing parks it again.
    repeat api.Park(where) until state.state ~= PENDING
end
api.AwaitSettled = awaitSettled

Promise:Method('Await', function(self)
    local state = data[self]
    state.handled = true
    awaitSettled(state, 'promise:Await')
    if state.state == REJECTED then error(state.values[1], 0) end
    return unpack(state.values, 1, state.values.n)
end)

Promise:Method('GetState', function(self) return data[self].state end)

Promise:ToString(function(self) return 'Promise (' .. data[self].state .. ')' end)

-- Crossing to another resource: the other side gets a promise of its own that settles with this
-- one, its values crossing too.
Promise:Transfer(function(promise)
    return function(onResolved, onRejected) follow(promise, onResolved, onRejected) end
end, function(subscribe)
    local promise = create()
    subscribe(function(...) resolve(promise, ...) end, function(reason) reject(promise, reason) end)
    return promise
end)

