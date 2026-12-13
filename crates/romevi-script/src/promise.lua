-- Promises as FiveM's Lua runtime has them: `promise.new`, `p:resolve`, `p:reject`, `p:next`,
-- `promise.all`, `promise.first`, `promise.map`, and `Citizen.Await`. Written for ROME VI after
-- FiveM's documented behaviour:
--
-- - A promise settles once; a second `resolve` or `reject` does nothing.
-- - Resolving with another promise (anything with a `next` method) takes on its outcome.
-- - `next` callbacks run at once when the promise settles, or at once if it already has. What a
--   callback returns resolves the promise `next` gave back; an error in it rejects that one.
-- - `p.state` is 0 while pending, 3 resolved, 4 rejected; `p.value` the value or the error.
-- - `Citizen.Await(p)` waits inside a thread (CreateThread, SetTimeout) for the promise, by
--   yielding to the scheduler a tick at a time, as `Wait(0)` does; then returns its value, or
--   raises its error.
local threads = ...
local type, pcall, error, setmetatable, getmetatable = type, pcall, error, setmetatable, getmetatable
local yield, running = coroutine.yield, coroutine.running

local PENDING, RESOLVED, REJECTED = 0, 3, 4

local Promise = {}
Promise.__index = Promise

local function thenable(value)
    return type(value) == 'table' and type(value.next) == 'function'
end

local function finish(p, state, value)
    if p.state ~= PENDING then return end
    p.state, p.value = state, value
    local queue = p.queue
    p.queue = nil
    for i = 1, #queue do queue[i]() end
end

-- Settle `p` with `value`, following it when it is a promise itself.
local function adopt(p, value)
    if value == p then
        finish(p, REJECTED, 'a promise cannot be resolved with itself')
    elseif thenable(value) then
        local done = false
        local ok, why = pcall(value.next, value, function(result)
            if not done then done = true adopt(p, result) end
        end, function(reason)
            if not done then done = true finish(p, REJECTED, reason) end
        end)
        if not ok and not done then
            done = true
            finish(p, REJECTED, why)
        end
    else
        finish(p, RESOLVED, value)
    end
end

local function new(executor)
    local p = setmetatable({ state = PENDING, queue = {} }, Promise)
    if type(executor) == 'function' then
        local ok, why = pcall(executor, p)
        if not ok then p:reject(why) end
    end
    return p
end

-- A promise of ours for `value`: itself when it is one, else one that follows it.
local function cast(value)
    if getmetatable(value) == Promise then return value end
    return new():resolve(value)
end

function Promise:resolve(value)
    if self.state == PENDING and not self.claimed then
        self.claimed = true
        adopt(self, value)
    end
    return self
end

function Promise:reject(reason)
    if self.state == PENDING and not self.claimed then
        self.claimed = true
        finish(self, REJECTED, reason)
    end
    return self
end

function Promise:next(onResolved, onRejected)
    local child = new()
    local function run()
        local resolved = self.state == RESOLVED
        local handler = resolved and onResolved or (not resolved and onRejected) or nil
        if type(handler) ~= 'function' then
            if resolved then child:resolve(self.value) else child:reject(self.value) end
            return
        end
        local ok, result = pcall(handler, self.value)
        if ok then child:resolve(result) else child:reject(result) end
    end
    if self.state == PENDING then
        self.queue[#self.queue + 1] = run
    else
        run()
    end
    return child
end

-- Resolves with the values in order once every promise has resolved. When any rejects, it
-- rejects once all have settled, with the same list holding the reasons where they failed.
local function all(list)
    local p, results = new(), {}
    local count, settled, failed = #list, 0, false
    if count == 0 then return p:resolve(results) end
    for i = 1, count do
        cast(list[i]):next(function(value)
            results[i] = value
            settled = settled + 1
            if settled == count then
                if failed then p:reject(results) else p:resolve(results) end
            end
        end, function(reason)
            results[i], failed = reason, true
            settled = settled + 1
            if settled == count then p:reject(results) end
        end)
    end
    return p
end

-- Settles as the first of the promises to settle. An empty list never settles.
local function first(list)
    local p = new()
    for i = 1, #list do
        cast(list[i]):next(function(value) p:resolve(value) end, function(reason) p:reject(reason) end)
    end
    return p
end

-- Calls `fn` on each item in turn, waiting for the promise it returns before the next; resolves
-- with the values in order, or rejects with the first failure.
local function map(list, fn)
    local p, results, count = new(), {}, #list
    local step
    step = function(i)
        while i <= count do
            local ok, item = pcall(fn, list[i])
            if not ok then p:reject(item) return end
            item = cast(item)
            if item.state == PENDING then
                item:next(function(value)
                    results[i] = value
                    step(i + 1)
                end, function(reason) p:reject(reason) end)
                return
            elseif item.state == REJECTED then
                p:reject(item.value)
                return
            end
            results[i] = item.value
            i = i + 1
        end
        p:resolve(results)
    end
    step(1)
    return p
end

promise = { new = new, all = all, first = first, map = map }

-- Whether the running code is a thread of the scheduler's, which may wait.
local function waitable()
    local thread, main = running()
    return not main and threads[thread] == true
end

Citizen.Await = function(p)
    -- An in-game function's task (`InGameFunction`, `Preload`) waits its own way.
    if type(p) == 'table' and type(p.await) == 'function' and not thenable(p) then
        return p:await()
    end
    if not thenable(p) then
        error('Citizen.Await(promise): a promise is required (promise.new())', 2)
    end
    if not waitable() then
        error('Citizen.Await waits for the promise, so it runs only in a thread: '
            .. 'CreateThread(function() local value = Citizen.Await(p) end)', 2)
    end
    p = cast(p)
    while p.state == PENDING do yield(0) end
    if p.state == REJECTED then error(p.value, 2) end
    return p.value
end

return waitable
