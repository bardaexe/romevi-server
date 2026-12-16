-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Json (3.20). A vector becomes an object of its fields; an API object, a function or a table
-- that contains itself raises.
local api, P = ...
local type, next = type, next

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
