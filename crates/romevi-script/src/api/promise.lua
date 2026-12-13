-- Promise (3.24): a value that arrives later.
--
-- A promise settles once, with values (Resolve) or a reason (Reject). Resolving with another
-- promise follows it. Then's callbacks run as soon as it settles, in the code that settled it;
-- they should not wait. Await waits in the running thread, a tick at a time.
--
-- For the other files: api.NewPromise() makes a pending one; api.Resolve(p, ...) and
-- api.Reject(p, reason) settle it; api.Follow(p, onResolved, onRejected) runs one of the two
-- when it settles. Its private state (api.Data) is { state, values, queue }, so a class built on
-- Promise (Task) makes its objects with that state too.
local api = ...
local select, pcall, error, rawequal, ipairs, type = select, pcall, error, rawequal, ipairs, type
local pack, unpack, insert = table.pack, table.unpack, table.insert

local Promise = api.Class('Promise', { var = 'promise' })

local PENDING, RESOLVED, REJECTED = 'pending', 'resolved', 'rejected'

function api.PromiseState()
    return { state = PENDING, queue = {} }
end

local function settle(state, how, values)
    if state.state ~= PENDING then return end
    state.state, state.values = how, values
    local queue = state.queue
    state.queue = nil
    for i = 1, #queue do queue[i]() end
end

local function follow(promise, onResolved, onRejected)
    local state = api.Data(promise)
    local function run()
        if state.state == RESOLVED then
            onResolved(unpack(state.values, 1, state.values.n))
        else
            onRejected(state.values[1])
        end
    end
    if state.state == PENDING then insert(state.queue, run) else run() end
end
api.Follow = follow

local function resolve(promise, ...)
    local state = api.Data(promise)
    if state.state ~= PENDING or state.claimed then return end
    state.claimed = true
    local first = ...
    if select('#', ...) == 1 and api.Is(first, 'Promise') then
        if rawequal(first, promise) then
            settle(state, REJECTED, pack('a promise cannot be resolved with itself'))
            return
        end
        follow(first, function(...) settle(state, RESOLVED, pack(...)) end,
            function(reason) settle(state, REJECTED, pack(reason)) end)
        return
    end
    settle(state, RESOLVED, pack(...))
end
api.Resolve = resolve

local function reject(promise, reason)
    local state = api.Data(promise)
    if state.state ~= PENDING or state.claimed then return end
    state.claimed = true
    settle(state, REJECTED, pack(reason))
end
api.Reject = reject

local function new()
    return Promise:New(api.PromiseState())
end
api.NewPromise = new

Promise:Function('New', function(executor)
    api.Arg('Promise.New', 1, executor, 'function?', 'executor')
    local promise = new()
    if executor then
        local ok, why = pcall(executor, function(...) resolve(promise, ...) end,
            function(reason) reject(promise, reason) end)
        if not ok then reject(promise, why) end
    end
    return promise
end)

local function list(where, value)
    api.Arg(where, 1, value, 'table', 'promises')
    if api.ClassOf(value) then
        api.Fail('%s: argument 1 must be a list of promises, not a %s', where, api.ClassOf(value))
    end
    return value
end

local function all(items)
    local promise, results, count, done = new(), {}, #items, 0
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
    local promise = new()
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
    api.Arg('Promise.Map', 2, fn, 'function', 'fn')
    local mapped = {}
    for i = 1, #items do
        local ok, value = pcall(fn, items[i])
        if not ok then
            local failed = new()
            reject(failed, value)
            return failed
        end
        mapped[i] = value
    end
    return all(mapped)
end)

Promise:Method('Resolve', function(self, ...) resolve(self, ...) end)
Promise:Method('Reject', function(self, reason) reject(self, reason) end)

local function call(child, fn, ...)
    local results = pack(pcall(fn, ...))
    if results[1] then
        resolve(child, unpack(results, 2, results.n))
    else
        reject(child, results[2])
    end
end

Promise:Method('Then', function(self, onResolved, onRejected)
    api.Arg('promise:Then', 1, onResolved, 'function?', 'onResolved')
    api.Arg('promise:Then', 2, onRejected, 'function?', 'onRejected')
    local child = new()
    follow(self, function(...)
        if onResolved then call(child, onResolved, ...) else resolve(child, ...) end
    end, function(reason)
        if onRejected then call(child, onRejected, reason) else reject(child, reason) end
    end)
    return child
end)

Promise:Method('Await', function(self)
    local state = api.Data(self)
    while state.state == PENDING do api.Wait(0, 'promise:Await') end
    if state.state == REJECTED then error(state.values[1], 0) end
    return unpack(state.values, 1, state.values.n)
end)

Promise:Method('GetState', function(self) return api.Data(self).state end)

Promise:ToString(function(self) return 'Promise (' .. api.Data(self).state .. ')' end)

-- Crossing to another resource: the other side gets a promise of its own that settles with this
-- one, its values crossing too.
Promise:Transfer(function(promise)
    return function(onResolved, onRejected) follow(promise, onResolved, onRejected) end
end, function(subscribe)
    local promise = new()
    subscribe(function(...) resolve(promise, ...) end, function(reason) reject(promise, reason) end)
    return promise
end)

