-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Resource (3.14): this resource, and its dealings with the others.
--
-- Exports are called with a dot and run in the caller's thread: an export that waits makes its
-- caller wait with it. Arguments and results cross as values (1.6).
local api, P = ...
local select, rawequal, setmetatable, error, pcall = select, rawequal, setmetatable, error, pcall
local yield = coroutine.yield

local Resource = api.Group('Resource')

Resource:Property('Name', function() return P.name end)

Resource:Function('LoadFile', function(path)
    api.Arg('Resource.LoadFile', 1, path, 'string', 'path')
    return P.loadFile(path)
end)

Resource:Function('Export', function(name, fn)
    api.Arg('Resource.Export', 1, name, 'string', 'name')
    api.Arg('Resource.Export', 2, fn, 'function', 'fn')
    if #name < 1 or #name > 64 then
        api.Fail('Resource.Export: an export name is 1 to 64 characters, not %d', #name)
    end
    local ok, why = P.export(name, fn)
    if not ok then api.Fail('Resource.Export: %s', why) end
end)

local function settle(resource, name, status, ...)
    if status == 'done' then return ... end
    if status == 'error' then error((...), 0) end
    local id, ms = ...
    if not api.CanWait() then
        P.abandonExport(resource, id)
        api.Fail("Resource.Import('%s').%s waited, so call it in a thread: a handler, a command, a timer, Thread.Create or the top level of a script", resource, name)
    end
    yield(ms, P.mark)
    return settle(resource, name, P.resumeExport(resource, id))
end

local imports = {}

-- After the resource's own export ran (through Import): the thread's caller as it was before
-- the call, then its results, or its error raised again as it came.
local function restored(before, ok, ...)
    P.setCaller(before)
    if not ok then error((...), 0) end
    return ...
end

Resource:Function('Import', function(resource)
    api.Arg('Resource.Import', 1, resource, 'string', 'resource')
    if not P.exportNames(resource) then
        api.Fail("Resource.Import: '%s' is not running; name it under dependencies in your manifest so it starts first", resource)
    end
    local found = imports[resource]
    if found then return found end
    local proxy = {}
    setmetatable(proxy, {
        __index = function(_, name)
            local names = P.exportNames(resource)
            if not names then
                api.Fail("Resource.Import('%s').%s: '%s' has stopped", resource, tostring(name), resource)
            end
            local known = false
            for _, exported in ipairs(names) do known = known or exported == name end
            if not known then api.Unknown("Resource.Import('" .. resource .. "')", name, names) end
            return function(...)
                if rawequal((...), proxy) then
                    api.Fail("Resource.Import('%s').%s: exports are called with a dot: Resource.Import('%s').%s(...)",
                        resource, name, resource, name)
                end
                if resource == P.name then
                    -- Its own export runs in this thread: for the call, this resource calls.
                    local before = P.caller()
                    P.setCaller(P.name)
                    return restored(before, pcall(P.ownExport(name), ...))
                end
                return settle(resource, name, P.callExport(resource, name, ...))
            end
        end,
        __newindex = function()
            api.Fail("Resource.Import('%s'): another resource's exports cannot be changed", resource)
        end,
    })
    imports[resource] = proxy
    return proxy
end)

Resource:Function('GetCaller', function()
    return P.caller()
end)

Resource:Function('IsAllowed', function(object)
    api.Arg('Resource.IsAllowed', 1, object, 'string', 'object')
    return api.Allowed('Resource.IsAllowed', 'resource.' .. P.name, object)
end)

Resource:Hook('OnStarted', {})
Resource:Hook('OnStopping', { nowait = true })
