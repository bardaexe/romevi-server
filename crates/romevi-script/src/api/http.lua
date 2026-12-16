-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Http (3.25): requests from the server to the web. Each returns a promise of a response that
-- never rejects: no answer is a response too (status 0, and why in `error`). The body is kept
-- whatever the status. The requests themselves are http.rs's, shared with the old
-- PerformHttpRequest: the same limits, the answer at a later tick.
local api, P = ...
local type, pairs, ipairs, tostring = type, pairs, ipairs, tostring

local Http = api.Group('Http')
local Json = api.Public('Json')

local function kind(value)
    return api.ClassOf(value) or type(value)
end

-- A header table as names and strings.
local function headersOf(where, value)
    if value == nil then return {} end
    if type(value) ~= 'table' or api.ClassOf(value) then
        api.Fail('%s: the headers are a table of names and values, not a %s', where, kind(value))
    end
    local copy = {}
    for name, text in pairs(value) do
        if type(name) ~= 'string' then
            api.Fail("%s: a header's name is a string, not a %s", where, type(name))
        end
        local t = type(text)
        if t == 'number' or t == 'boolean' then
            text = tostring(text)
        elseif t ~= 'string' then
            api.Fail("%s: header '%s' is a string or a number, not a %s", where, name, kind(text))
        end
        copy[name] = text
    end
    return copy
end

-- A string is sent as it is; a table as JSON, with `Content-Type: application/json` unless the
-- headers name one.
local function bodyOf(where, value, headers)
    if value == nil or type(value) == 'string' then return value end
    if type(value) == 'table' and not api.ClassOf(value) then
        local named = false
        for name in pairs(headers) do named = named or name:lower() == 'content-type' end
        if not named then headers['Content-Type'] = 'application/json' end
        return Json.Encode(value)
    end
    api.Fail('%s: the body is a string or a table, not a %s', where, kind(value))
end

local function send(where, url, method, body, headers, follow)
    local promise = api.NewPromise()
    local why = P.httpRequest(url, method, body, headers, follow, function(status, text, names, err)
        api.Resolve(promise, {
            status = status,
            ok = status >= 200 and status <= 299,
            body = text,
            headers = names,
            error = err,
        })
    end)
    if why then api.Fail('%s: %s', where, why) end
    return promise
end

Http:Function('Get', function(url, headers)
    api.Arg('Http.Get', 1, url, 'string', 'url')
    return send('Http.Get', url, 'GET', nil, headersOf('Http.Get', headers), true)
end)

Http:Function('Post', function(url, body, headers)
    api.Arg('Http.Post', 1, url, 'string', 'url')
    headers = headersOf('Http.Post', headers)
    return send('Http.Post', url, 'POST', bodyOf('Http.Post', body, headers), headers, true)
end)

local KEYS = { 'url', 'method', 'body', 'headers', 'followRedirects' }

Http:Function('Request', function(options)
    local where = 'Http.Request'
    api.Arg(where, 1, options, 'table', 'options')
    for key in pairs(options) do
        local known = false
        for _, allowed in ipairs(KEYS) do known = known or key == allowed end
        if not known then api.Unknown('Http.Request options', key, KEYS) end
    end
    if type(options.url) ~= 'string' then
        api.Fail('%s: options.url is a string, not %s', where, options.url == nil and 'nothing' or kind(options.url))
    end
    local method = options.method or 'GET'
    if type(method) ~= 'string' then
        api.Fail("%s: options.method is a string such as 'POST', not a %s", where, kind(method))
    end
    local follow = options.followRedirects
    if follow ~= nil and type(follow) ~= 'boolean' then
        api.Fail('%s: options.followRedirects is a boolean, not a %s', where, kind(follow))
    end
    local headers = headersOf(where, options.headers)
    return send(where, options.url, method, bodyOf(where, options.body, headers), headers, follow ~= false)
end)
