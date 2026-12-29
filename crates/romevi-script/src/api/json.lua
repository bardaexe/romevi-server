-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Json (3.20). A vector becomes an object of its fields; an API object, a function or a table
-- that contains itself raises.
--
-- For the shared data of players and entities (player.lua, entity.lua), whose values cross as
-- JSON, as Storage keeps them: api.DataKey(where, key) the key, checked; api.DataValue(where,
-- value) the value as JSON (nil stays nil); api.DataDecoded(text) the value again (nil for none).
local api, P = ...
local type, next, pcall, tostring = type, next, pcall, tostring

local Json = api.Group('Json')

-- How a value class turns into JSON, by class name (the vectors fill it in).
api.ToJson = api.ToJson or {}

local function plain(value, depth, seen)
    local kind = type(value)
    if kind == 'table' then
        local name = api.ClassOf(value)
        if name then
            local convert = api.ToJson[name]
            if convert then return convert(value) end
            api.Fail('Json.Encode: a %s is not JSON; send what you need of it, such as its id', name)
        end
        if seen[value] then api.Fail('Json.Encode: a table that contains itself is not JSON') end
        if depth > 64 then api.Fail('Json.Encode: tables nest more than 64 deep') end
        seen[value] = true
        local copy = {}
        for k, v in next, value do
            copy[plain(k, depth + 1, seen)] = plain(v, depth + 1, seen)
        end
        seen[value] = nil
        return copy
    elseif kind == 'function' or kind == 'thread' or kind == 'userdata' then
        api.Fail('Json.Encode: a %s is not JSON', kind)
    end
    return value
end

-- `value` as only plain tables and values, for a primitive that takes it as JSON; raises as
-- Json.Encode does.
function api.PlainJson(value) return plain(value, 0, {}) end

Json:Function('Encode', function(value)
    local text, why = P.jsonEncode(plain(value, 0, {}))
    if not text then api.Fail('Json.Encode: %s', why) end
    return text
end)

Json:Function('Decode', function(text)
    api.Arg('Json.Decode', 1, text, 'string', 'text')
    local ok, value = P.jsonDecode(text)
    if not ok then api.Fail('Json.Decode: not JSON: %s', value) end
    return value
end)

-- Shared data ----------------------------------------------------------------------------------

local MAX_DATA_KEY, MAX_DATA_VALUE = 64, 65536
local Public = api.Public('Json')

function api.DataKey(where, value)
    api.Arg(where, 1, value, 'string', 'key')
    if #value < 1 or #value > MAX_DATA_KEY then
        api.Fail('%s: argument 1 (key) must be 1 to %d bytes, not %d', where, MAX_DATA_KEY, #value)
    end
    return value
end

-- `value` as JSON, at most MAX_DATA_VALUE bytes; nil stays nil.
function api.DataValue(where, value)
    if value == nil then return nil end
    local ok, text = pcall(Public.Encode, value)
    if not ok then
        api.Fail('%s: argument 2 (value) %s', where, (tostring(text):gsub('^.-Json%.Encode: ', '')))
    end
    if #text > MAX_DATA_VALUE then
        api.Fail('%s: argument 2 (value) is %d bytes as JSON; at most %d', where, #text, MAX_DATA_VALUE)
    end
    return text
end

function api.DataDecoded(text)
    if text == nil then return nil end
    return Public.Decode(text)
end
