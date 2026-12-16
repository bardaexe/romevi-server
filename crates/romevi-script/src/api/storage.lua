-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Storage (3.18): a resource's own small values, kept across restarts as JSON. The server
-- registers the primitives (crates/romevi-server/src/resources/storage.rs): P.storageGet(key)
-- gives the text kept under a key of this resource, P.storageSet(key, text) keeps it, and nil
-- removes it.
local api, P = ...
local type, pcall, tostring = type, pcall, tostring

local Storage = api.Group('Storage')
local KEY, VALUE = 128, 65536

local function server(where)
    if not P.storageGet then api.Fail('%s: storage needs the server', where) end
end

local function key(where, value)
    api.Arg(where, 1, value, 'string', 'key')
    if #value < 1 or #value > KEY then
        api.Fail('%s: argument 1 (key) is 1 to %d bytes, not %d', where, KEY, #value)
    end
    return value
end

Storage:Function('Set', function(name, value)
    local where = 'Storage.Set'
    key(where, name)
    local kind = type(value)
    if value ~= nil and kind ~= 'string' and kind ~= 'number' and kind ~= 'boolean' and kind ~= 'table' then
        api.Fail('%s: argument 2 (value) must be a string, a number, a boolean, a table or nil, not a %s', where, kind)
    end
    server(where)
    if value == nil then
        P.storageSet(name, nil)
        return
    end
    local ok, text = pcall(api.Public('Json').Encode, value)
    if not ok then
        local why = tostring(text):gsub('^.-Json%.Encode: ', '')
        api.Fail('%s: argument 2 (value) cannot be stored: %s', where, why)
    end
    if #text > VALUE then
        api.Fail('%s: argument 2 (value) is %d bytes as JSON; at most %d', where, #text, VALUE)
    end
    P.storageSet(name, text)
end)

Storage:Function('Get', function(name)
    local where = 'Storage.Get'
    key(where, name)
    server(where)
    local text = P.storageGet(name)
    if text == nil then return nil end
    local ok, value = P.jsonDecode(text)
    -- A value kept as plain text, not JSON, reads as that text.
    if not ok then return text end
    return value
end)
