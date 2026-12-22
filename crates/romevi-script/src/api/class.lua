-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The class helper: every class, group and value type of the API is declared through it, and it
-- records them (docs/design/SCRIPT-API.md, 8.3). Each file of `api/` is a chunk the runtime calls
-- with `(api, P)` when a server resource starts, this one first and the others in name order:
--
--   api  this helper, shared by the files of one resource;
--   P    the primitives Rust registered for the resource (`crates/romevi-script/src/classes/`,
--        and whatever the server's initializer added through `romevi_script::primitives`).
--
-- Neither is reachable from a script: both live only in these files' locals.
--
-- Declaring (at a file's top level; members may come from several files):
--
--   local C = api.Class('Promise', { var = 'promise' })   -- objects: C:New(...)
--   local G = api.Group('Thread')                         -- functions only
--   local V = api.Value('Vector3', { var = 'v' })         -- values: equal when their numbers are
--   local X = api.Extend('Player')                        -- add members to a class declared
--                                                         -- elsewhere (or later)
--   options: extends = 'Entity' (a class of the same kind), var = the word for one in errors
--   ('player' gives "call it on a player, with a colon: player:Spawn(...)"), missing =
--   function(key, object) called for a name the class does not have, on the class (object nil)
--   or on one of its objects, before the error that names the closest one: what it returns
--   (not nil) is the value, and it may raise an error of its own (Native.Ped on the server).
--
--   C:Function('Get', function(id) ... end)        -- Promise.Get(...), called with a dot
--   C:Method('Spawn', function(self, ...) ... end)  -- promise:Spawn(...), called with a colon;
--                                                  -- self is always one of C's (or a subclass's)
--   C:Property('Name', function(self) ... end)     -- obj.Name; on a group, Group.Name (getter
--                                                  -- takes nothing)
--   C:Hook('OnDied', { asks = false })             -- Class.OnDied(fn) returns a Handler
--   C:Call(function(...) ... end)                  -- calling the class itself: Vector3(1, 2, 3)
--   C:ToString(function(self) return '...' end)
--   C:Operator('__add', function(a, b) ... end)    -- any metamethod but __index/__newindex
--   C:Transfer(out, into)                          -- how an object crosses to another resource
--
-- Objects:
--
--   C:New(state)          a new object; `state` is its private table, `api.Data(obj)`
--   C:Cached(key, make)   the one object for `key` (one object per thing, 1.6): made by
--                         `make(key)` the first time, the same object after
--   C:Forget(key)         the thing is gone: the next C:Cached(key) makes a new object; returns
--                         the old one (or nil)
--   api.Is(value, 'Name') whether value is an object of that class or one built on it
--
-- `api.finish` gives every class with a global name and objects the function `Is`
-- (`Player.Is(value)`, the same test as api.Is), so no file declares it; its reference entry is
-- in the class's own `.api.toml`.
--
-- Errors (1.8): `api.Fail(message, ...)` raises `message:format(...)` at the script's line, not
-- at a line of these files. `api.Arg(where, index, value, expected, name)` checks an argument:
-- expected is a Lua type, 'integer', or a class name, with a trailing '?' when nil is allowed;
-- it returns the value ('integer' turns 2.0 into 2).
--
-- Hooks: `C:Hook(name, options)` makes `C.<name>(fn)`. Rust fires it by its id `'<Class>.<name>'`
-- with `Runtime::fire` (JSON arguments) or from inside the runtime. options:
--   asks = true      a handler that returns false refuses (1.7)
--   from = function(...) return ... end
--                    turns what Rust passed into the handlers' arguments, once per resource
--                    (ids into objects); returning nothing skips this resource
--   key = function(...) return string end
--                    the hook takes parameters before the handler (`Nui.OnCallback(name, fn)`):
--                    the handler is kept under id '<Class>.<name> <key>', which Rust fires
--   single = true    a handler still waiting is not started again until it ends (Server.OnTick)
--   nowait = true    its handlers cannot wait (Resource.OnStopping)
-- Every handler runs as a thread: Thread.Wait and promise:Await work in it.
--
-- Waiting: `api.Wait(ms)` pauses the running thread (Thread.Wait); `api.CanWait()` says whether
-- it may. `api.Listen(id, fn)` registers a handler under any id (Event.On uses 'event <name>').
local api, P = ...
local type, select, error, rawget, rawset, rawequal, setmetatable, getmetatable, pairs, ipairs,
    tostring, next = type, select, error, rawget, rawset, rawequal, P.setmetatable, getmetatable,
    pairs, ipairs, tostring, next
local yield, running = coroutine.yield, coroutine.running
local mathtype, floor, huge = math.type, math.floor, math.huge
local insert, sort, concat = table.insert, table.sort, table.concat

local classes = {}                                  -- name -> builder
local metas = setmetatable({}, { __mode = 'k' })     -- an object's metatable -> its builder
local data = setmetatable({}, { __mode = 'k' })      -- object -> its private state
local finished = false

-- Errors ------------------------------------------------------------------------------------

function api.Fail(message, ...)
    if select('#', ...) > 0 then message = message:format(...) end
    error(P.where() .. message, 0)
end
local fail = api.Fail

-- The message of an error that ends the thread that raised it with only a line in the debug log
-- (1.8): the player it waited on left. `error(api.Quiet(why), 0)`.
function api.Quiet(text) return P.quiet .. tostring(text) end

-- Edits from one name to the other: a letter added, removed or changed, or two swapped.
local function distance(a, b)
    local la, lb = #a, #b
    local d = {}
    for i = 0, la do d[i] = { [0] = i } end
    for j = 0, lb do d[0][j] = j end
    for i = 1, la do
        for j = 1, lb do
            local cost = (a:byte(i) == b:byte(j)) and 0 or 1
            local best = d[i - 1][j] + 1
            if d[i][j - 1] + 1 < best then best = d[i][j - 1] + 1 end
            if d[i - 1][j - 1] + cost < best then best = d[i - 1][j - 1] + cost end
            if i > 1 and j > 1 and a:byte(i) == b:byte(j - 1) and a:byte(i - 1) == b:byte(j)
                and d[i - 2][j - 2] + 1 < best then
                best = d[i - 2][j - 2] + 1
            end
            d[i][j] = best
        end
    end
    return d[la][lb]
end

-- The name of `names` closest to `name`: the same but for case, or a close spelling.
function api.Closest(name, names)
    local lower = name:lower()
    for _, candidate in ipairs(names) do
        if candidate:lower() == lower then return candidate end
    end
    local best, score = nil, (#name // 3 > 1 and #name // 3 or 1) + 1
    for _, candidate in ipairs(names) do
        local d = distance(name, candidate)
        if d < score then best, score = candidate, d end
    end
    return best
end

local function shown(key)
    if type(key) == 'string' then return "'" .. key .. "'" end
    return '[' .. tostring(key) .. ']'
end

-- `Player has no 'name'. Did you mean 'Name'?`
function api.Unknown(owner, key, names)
    local hint = type(key) == 'string' and api.Closest(key, names)
    if hint then fail("%s has no %s. Did you mean '%s'?", owner, shown(key), hint) end
    fail('%s has no %s.', owner, shown(key))
end

local function isA(value, C)
    local meta = getmetatable(value)
    local K = meta ~= nil and metas[meta] or nil
    while K do
        if K == C then return true end
        K = K.parent
    end
    return false
end

function api.Is(value, name)
    local C = classes[name]
    return C ~= nil and isA(value, C)
end

-- The class name of an API object or value, or nil.
function api.ClassOf(value)
    local meta = type(value) == 'table' and getmetatable(value)
    local K = meta and metas[meta]
    return K and K.name or nil
end

local WORDS = {
    integer = 'a whole number', number = 'a number', string = 'a string', boolean = 'a boolean',
    ['function'] = 'a function', table = 'a table',
}

local function describe(value)
    local name = api.ClassOf(value)
    if name then return 'a ' .. name end
    if mathtype(value) == 'float' then return 'a number with a fraction' end
    if value == nil then return 'nothing' end
    return WORDS[type(value)] or type(value)
end

-- Refuse a list with a nil inside: its length stops at the first one, so what follows it would be
-- left out without a word. `what` names the list.
function api.WholeList(where, what, list)
    local last = 0
    for key in pairs(list) do
        if mathtype(key) == 'integer' and key > last then last = key end
    end
    for index = 1, last do
        if list[index] == nil then
            fail('%s: %s has no value at %d, but one at %d: a list has no gaps', where, what, index, last)
        end
    end
    return list
end

function api.Arg(where, index, value, expected, name)
    local optional = expected:sub(-1) == '?'
    if optional then
        if value == nil then return nil end
        expected = expected:sub(1, -2)
    end
    local ok = false
    if expected == 'integer' then
        if mathtype(value) == 'integer' then
            ok = true
        elseif mathtype(value) == 'float' and value == floor(value) and value > -huge and value < huge then
            value, ok = floor(value), true
            value = math.tointeger(value) or value
        end
    elseif WORDS[expected] then
        ok = type(value) == expected
    elseif classes[expected] then
        ok = isA(value, classes[expected])
    else
        error('api.Arg: unknown type ' .. expected)
    end
    if not ok then
        local word = WORDS[expected] or ('a ' .. expected)
        fail('%s: argument %d%s must be %s%s, not %s', where, index,
            name and (' (' .. name .. ')') or '', word, optional and ' or nil' or '', describe(value))
    end
    return value
end

function api.Data(object)
    return data[object]
end

-- The table behind api.Data, for a hot path that cannot afford the call (Promise).
api.DataTable = data

-- Waiting -------------------------------------------------------------------------------------

-- Threads the runtime made (handlers, timers, commands, Thread.Create, the top level while
-- loading): the only ones that may wait.
local waiting, MARK = P.waiting, P.mark

function api.CanWait()
    local thread, main = running()
    return not main and waiting[thread] == true
end

local THREADS = 'a handler, a command, a timer, Thread.Create or the top level of a script'

-- Pause the running thread for `ms` milliseconds (0: until the next tick). `where` names the
-- call in the error when it cannot wait.
function api.Wait(ms, where)
    if not api.CanWait() then
        if P.stopping then
            fail('%s: the resource is stopping, so Resource.OnStopping handlers cannot wait', where)
        end
        fail('%s waits, so it runs only in a thread: %s', where, THREADS)
    end
    yield(ms or 0, MARK)
end

-- Builders ------------------------------------------------------------------------------------

local Builder = {}
Builder.__index = Builder

local function builder(name)
    local C = classes[name]
    if C then return C end
    C = setmetatable({
        name = name,
        functions = {}, methods = {}, properties = {}, hooks = {},
        order = { functions = {}, methods = {}, properties = {}, hooks = {} },
        Public = {},
        meta = { __class = name },
    }, Builder)
    metas[C.meta] = C
    classes[name] = C
    return C
end

local function declare(kind, name, options)
    if finished then error('api: ' .. name .. ' is declared after the API was finished') end
    local C = builder(name)
    if C.kind then error('api: ' .. name .. ' is declared twice') end
    options = options or {}
    C.kind, C.extends, C.missing = kind, options.extends, options.missing
    local var = options.var or (name:sub(1, 1):lower() .. name:sub(2))
    C.var = var
    C.noun = options.noun or var
    return C
end

function api.Class(name, options) return declare('class', name, options) end
function api.Group(name, options) return declare('group', name, options) end
function api.Value(name, options) return declare('value', name, options) end
function api.Extend(name) return builder(name) end

-- The public table of a class (what scripts call `Name`), for one file to call another's.
function api.Public(name) return builder(name).Public end

function Builder:add(kind, name)
    for _, list in pairs(self.order) do
        for _, existing in ipairs(list) do
            if existing == name then error('api: ' .. self.name .. '.' .. name .. ' is defined twice') end
        end
    end
    insert(self.order[kind], name)
end

local function article(word)
    return (word:match('^[aeiouAEIOU]') and 'an ' or 'a ') .. word
end

function Builder:Function(name, fn)
    self:add('functions', name)
    local C = self
    local function checked(first, ...)
        if first ~= nil and rawequal(first, C.Public) then
            fail('%s.%s: call it on %s, with a dot: %s.%s(...)', C.name, name, C.name, C.name, name)
        end
        return fn(first, ...)
    end
    self.functions[name] = checked
    rawset(self.Public, name, checked)
end

function Builder:Method(name, fn)
    self:add('methods', name)
    local C, meta = self, self.meta
    self.methods[name] = function(object, ...)
        -- One of C's own first: the common case costs one comparison.
        if getmetatable(object) ~= meta and not isA(object, C) then
            fail('%s.%s: call it on %s, with a colon: %s:%s(...)', C.name, name, article(C.noun), C.var, name)
        end
        return fn(object, ...)
    end
end

function Builder:Property(name, getter)
    self:add('properties', name)
    self.properties[name] = getter
end

function Builder:Call(fn)
    self.call = fn
end

function Builder:ToString(fn)
    self.meta.__tostring = fn
end

function Builder:Operator(event, fn)
    if event == '__index' or event == '__newindex' or event == '__class' then
        error('api: ' .. event .. ' belongs to the helper')
    end
    self.meta[event] = fn
end

-- How an object of this class crosses to another resource: `out(object)` gives plain values
-- (numbers, strings, tables, functions), `into(values)` makes this resource's object of them.
function Builder:Transfer(out, into)
    self.out, self.into = out, into
end

function Builder:New(state)
    local object = setmetatable({}, self.meta)
    data[object] = state or {}
    return object
end

function Builder:Cached(key, make)
    local cache = self.cache
    if not cache then
        cache = setmetatable({}, { __mode = 'v' })
        self.cache = cache
    end
    local object = cache[key]
    if object == nil then
        object = make(key)
        cache[key] = object
    end
    return object
end

function Builder:Forget(key)
    local cache = self.cache
    local object = cache and cache[key]
    if cache then cache[key] = nil end
    return object
end

-- Hooks -----------------------------------------------------------------------------------------

local hooks = P.hooks            -- id -> { asks, from, single, nowait, entries = { entry... } }
local Handler = builder('Handler')
local count = 0                  -- this resource's handlers
local LIMIT = 256

local function spec(id)
    local found = hooks[id]
    if not found then
        found = { entries = {} }
        hooks[id] = found
    end
    return found
end

-- Register `fn` under hook `id`; the Handler that takes it off.
function api.Listen(id, fn, where)
    api.Arg(where or id, 1, fn, 'function', 'handler')
    if count >= LIMIT then
        fail('%s: a resource has at most %d handlers; remove some with handler:Remove()', where or id, LIMIT)
    end
    local entry = { fn = fn }
    insert(spec(id).entries, entry)
    count = count + 1
    P.listen(id, 1)
    return Handler:New({ id = id, entry = entry })
end

-- Take a handler off; false when it already was.
function api.Unlisten(handler)
    local state = data[handler]
    if state.entry.removed then return false end
    state.entry.removed = true
    local entries = hooks[state.id].entries
    for i = #entries, 1, -1 do
        if entries[i] == state.entry then table.remove(entries, i) end
    end
    count = count - 1
    P.listen(state.id, -1)
    return true
end

-- Take every handler of hook `id` off (an in-game run's Server.OnMessage handlers when it ends).
function api.UnlistenAll(id)
    local found = hooks[id]
    if not found then return end
    for _, entry in ipairs(found.entries) do
        if not entry.removed then
            entry.removed = true
            count = count - 1
            P.listen(id, -1)
        end
    end
    hooks[id] = nil
end

function Builder:Hook(name, options)
    self:add('hooks', name)
    options = options or {}
    local C, base = self, self.name .. '.' .. name
    local where = base
    self.hooks[name] = options
    local found = spec(base)
    found.asks, found.from, found.single, found.nowait =
        options.asks == true, options.from, options.single == true, options.nowait == true
    local key = options.key
    local function register(...)
        local n = select('#', ...)
        local first = ...
        if rawequal(first, C.Public) then
            fail('%s: call it with a dot: %s(function(...) end)', where, where)
        end
        local fn = select(n > 0 and n or 1, ...)
        local id = base
        if key then
            id = base .. ' ' .. key(...)
            local copy = spec(id)
            copy.asks, copy.from, copy.single, copy.nowait = found.asks, found.from, found.single, found.nowait
        end
        return api.Listen(id, fn, where)
    end
    rawset(self.Public, name, register)
end

-- Finishing -------------------------------------------------------------------------------------

local function sorted(list)
    local copy = {}
    for i, v in ipairs(list) do copy[i] = v end
    sort(copy)
    return copy
end

local function names(C)
    local list = {}
    local K = C
    while K do
        for _, kind in ipairs({ 'properties', 'methods' }) do
            for _, name in ipairs(K.order[kind]) do insert(list, name) end
        end
        K = K.parent
    end
    return list
end

local function staticNames(C)
    local list = {}
    for _, kind in ipairs({ 'functions', 'hooks', 'properties' }) do
        for _, name in ipairs(C.order[kind]) do insert(list, name) end
    end
    return list
end

local function lookup(C, kind, name)
    local K = C
    while K do
        local found = K[kind][name]
        if found ~= nil then return found end
        K = K.parent
    end
end

-- Every method of C and of the classes it is built on, C's own first.
local function allMethods(C)
    local flat = {}
    local K = C
    while K do
        for name, method in pairs(K.methods) do
            if flat[name] == nil then flat[name] = method end
        end
        K = K.parent
    end
    return flat
end

local function close(C)
    local meta = C.meta
    local group = C.kind == 'group'
    local properties = false
    local K = C
    while K do
        if next(K.properties) ~= nil then properties = true end
        K = K.parent
    end
    if not group and not properties and not C.missing then
        -- Methods only: a table, so finding one runs no Lua at all.
        meta.__index = setmetatable(allMethods(C), {
            __index = function(_, key) api.Unknown(C.name, key, names(C)) end,
        })
    end
    if not group then
        if properties or C.missing then
            local flat = allMethods(C)
            meta.__index = function(object, key)
                local method = flat[key]
                if method ~= nil then return method end
                local getter = lookup(C, 'properties', key)
                if getter then return getter(object) end
                if C.missing then
                    local found = C.missing(key, object)
                    if found ~= nil then return found end
                end
                api.Unknown(C.name, key, names(C))
            end
        end
        meta.__newindex = function(_, key)
            if lookup(C, 'properties', key) then
                if C.kind == 'value' then
                    fail('%s.%s cannot be changed: a %s never changes; make a new one', C.name, key, C.name)
                end
                fail('%s.%s cannot be changed: properties are read-only', C.name, key)
            end
            if lookup(C, 'methods', key) then
                fail('%s:%s cannot be replaced', C.name, key)
            end
            api.Unknown(C.name, key, names(C))
        end
    end
    local publicMeta = { __class = C.name }
    publicMeta.__index = function(_, key)
        if group then
            local getter = C.properties[key]
            if getter then return getter() end
        elseif type(key) == 'string' and lookup(C, 'methods', key) then
            fail('%s.%s: call it on %s, with a colon: %s:%s(...)', C.name, key, article(C.noun), C.var, key)
        end
        if C.missing then
            local found = C.missing(key)
            if found ~= nil then return found end
        end
        api.Unknown(C.name, key, staticNames(C))
    end
    publicMeta.__newindex = function(_, key)
        if C.properties[key] or C.functions[key] or C.hooks[key] then
            fail('%s.%s cannot be changed', C.name, key)
        end
        api.Unknown(C.name, key, staticNames(C))
    end
    if C.call then
        local call = C.call
        publicMeta.__call = function(_, ...) return call(...) end
    end
    setmetatable(C.Public, publicMeta)
end

-- Whether a class has objects on this side: values, classes that can be called to make one,
-- and classes whose objects have a method or a property.
local function hasObjects(C)
    if C.kind == 'value' or C.call ~= nil then return true end
    local K = C
    while K do
        if #K.order.methods > 0 or #K.order.properties > 0 then return true end
        K = K.parent
    end
    return false
end

-- Called by the runtime once every file ran: resolves `extends`, closes every class and sets
-- the globals. Returns the record (8.3).
function api.finish()
    finished = true
    local record = {}
    local list = {}
    for name in pairs(classes) do insert(list, name) end
    sort(list)
    for _, name in ipairs(list) do
        local C = classes[name]
        if not C.kind then
            error('api: ' .. name .. ' has members (api.Extend) but is never declared')
        end
        if C.extends then
            local parent = classes[C.extends]
            if not parent or not parent.kind then
                error('api: ' .. name .. ' extends ' .. tostring(C.extends) .. ', which is not declared')
            end
            C.parent = parent
        end
    end
    for _, name in ipairs(list) do
        local C = classes[name]
        local global = C.call ~= nil or #C.order.functions > 0 or #C.order.hooks > 0
            or (C.kind == 'group' and #C.order.properties > 0)
        -- Every class with a global name and objects tells its own: `Player.Is(value)`, true
        -- for an object of the class or of one built on it (`Entity.Is(vehicle)`).
        if global and C.kind ~= 'group' and hasObjects(C) and not C.functions.Is then
            C:Function('Is', function(value) return isA(value, C) end)
        end
        close(C)
        if global then rawset(_G, name, C.Public) end
        local hookList = {}
        for _, hook in ipairs(sorted(C.order.hooks)) do
            insert(hookList, { hook, C.hooks[hook].asks == true })
        end
        insert(record, {
            name = name,
            kind = C.kind,
            extends = C.extends,
            global = global,
            call = C.call ~= nil,
            functions = sorted(C.order.functions),
            methods = sorted(C.order.methods),
            properties = sorted(C.order.properties),
            hooks = hookList,
        })
    end
    return record
end

-- Crossing to another resource ------------------------------------------------------------------

-- What Rust calls on the sending side for a table with `__class` in its metatable: the class's
-- name and plain values.
local function outward(object)
    local C = metas[getmetatable(object)]
    if not C or not C.out then
        fail('a %s cannot cross to another resource', C and C.name or 'value')
    end
    return C.name, C.out(object)
end

-- And on the receiving side: this resource's object.
local function inward(name, ...)
    local C = classes[name]
    if not C or not C.into then
        fail('a %s cannot cross to this resource', name)
    end
    return C.into(...)
end

P.transfer(outward, inward)

-- Whether `value` can cross (an event, an export): raises naming what cannot.
function api.Crossable(value, where, depth, seen)
    depth = depth or 0
    local kind = type(value)
    if kind == 'table' then
        local name = api.ClassOf(value)
        if name then
            if not classes[name].out then fail('%s: a %s cannot cross to another resource', where, name) end
            return
        end
        if depth > 16 then fail('%s: tables nest more than 16 deep', where) end
        seen = seen or {}
        if seen[value] then fail('%s: a table that contains itself cannot cross', where) end
        seen[value] = true
        for k, v in next, value do
            api.Crossable(k, where, depth + 1, seen)
            api.Crossable(v, where, depth + 1, seen)
        end
        seen[value] = nil
    elseif kind == 'thread' or kind == 'userdata' then
        fail('%s: a %s cannot cross to another resource', where, kind)
    end
end

return api
