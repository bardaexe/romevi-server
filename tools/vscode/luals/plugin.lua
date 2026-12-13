-- ROME VI: which globals each Lua file of a resource finds, for LuaLS (Lua.runtime.plugin).
--
-- LuaLS gives every file of a workspace the same globals; ROME VI does not. Server scripts
-- (and shared scripts) have the server's globals, which the library gives as globals. The
-- body of an in-game function, `InGameFunction(function(...) <body> end)`, runs in a player's
-- game: this plugin starts it with `local _ENV = _INGAME;`, so its names are the in-game
-- globals and the natives. A legacy client script (a manifest's `client_scripts`, with
-- `legacy_client_scripts 'yes'`) starts with `local _ENV = _LEGACY;`. manifest.lua has its
-- own words, which the ROME VI extension checks: LuaLS does not report them as undefined.
--
-- The text is only changed for LuaLS's analysis; the file on disk is never touched.
-- Installed by the ROME VI extension; it is rewritten when the extension updates.

local furi = require 'file-uri'

local INGAME = ' local _ENV = _INGAME;'
local LEGACY = 'local _ENV = _LEGACY; '
local MANIFEST = '---@diagnostic disable: undefined-global, lowercase-global\n'

--- The manifests read so far, by path: their text's length and modification marker, and the
--- client scripts they list.
local manifests = {}

local function readFile(path)
    local file = io.open(path, 'rb')
    if not file then return nil end
    local text = file:read('a')
    file:close()
    return text
end

--- A Lua text without its comments, strings kept (positions are not needed here).
local function stripComments(text)
    local out = {}
    local i, n = 1, #text
    while i <= n do
        local c = text:sub(i, i)
        if c == '-' and text:sub(i, i + 1) == '--' then
            local level = text:match('^%[(=*)%[', i + 2)
            if level then
                local close = text:find(']' .. level .. ']', i + 2, true)
                i = close and close + #level + 2 or n + 1
            else
                local eol = text:find('\n', i, true)
                i = eol or n + 1
            end
        elseif c == '"' or c == "'" then
            local j = i + 1
            while j <= n do
                local d = text:sub(j, j)
                if d == '\\' then
                    j = j + 2
                elseif d == c or d == '\n' then
                    break
                else
                    j = j + 1
                end
            end
            out[#out + 1] = text:sub(i, j)
            i = j + 1
        elseif c == '[' and text:match('^%[=*%[', i) then
            local level = text:match('^%[(=*)%[', i)
            local close = text:find(']' .. level .. ']', i, true)
            local j = close and close + #level + 1 or n
            out[#out + 1] = text:sub(i, j)
            i = j + 1
        else
            out[#out + 1] = c
            i = i + 1
        end
    end
    return table.concat(out)
end

local function normalize(path)
    path = path:gsub('\\', '/')
    if package.config:sub(1, 1) == '\\' then
        path = path:lower()
    end
    return path
end

--- The quoted names a manifest gives a key and its singular (`client_scripts { 'a', 'b' }`,
--- `client_script 'a'`, `client_script('a')`).
local function entries(code, keys, into)
    for _, key in ipairs(keys) do
        for args in code:gmatch('%f[%w_]' .. key .. '%f[^%w_]%s*(%b{})') do
            for _, name in args:gmatch('([\'"])(.-)%1') do
                into[normalize(name)] = true
            end
        end
        for _, name in code:gmatch('%f[%w_]' .. key .. '%f[^%w_]%s*%(?%s*([\'"])(.-)%1') do
            into[normalize(name)] = true
        end
    end
end

--- What a manifest lists: its client scripts and its server and shared scripts.
local function readManifest(path)
    local text = readFile(path)
    if not text then return nil end
    local cached = manifests[path]
    if cached and cached.text == text then
        return cached
    end
    local code = stripComments(text)
    local manifest = { text = text, client = {}, server = {} }
    entries(code, { 'client_scripts', 'client_script' }, manifest.client)
    entries(code, { 'server_scripts', 'server_script', 'shared_scripts', 'shared_script' }, manifest.server)
    manifests[path] = manifest
    return manifest
end

--- Whether the file at `path` is a legacy client script: a client script of the nearest
--- folder above it with a manifest.lua, and not also one of its server or shared scripts.
local function isLegacy(path)
    path = path:gsub('\\', '/')
    local dir = path:match('^(.*)/[^/]*$')
    while dir and dir ~= '' do
        local manifest = readManifest(dir .. '/manifest.lua')
        if manifest then
            local relative = normalize(path:sub(#dir + 2))
            return manifest.client[relative] == true and manifest.server[relative] ~= true
        end
        local parent = dir:match('^(.*)/[^/]*$')
        if parent == dir then break end
        dir = parent
    end
    return false
end

--- Where each in-game function body starts: just after `InGameFunction(function(...)`.
local function inGameBodies(text)
    local positions = {}
    local i, n = 1, #text
    while i <= n do
        local c = text:sub(i, i)
        if c == '-' and text:sub(i, i + 1) == '--' then
            local level = text:match('^%[(=*)%[', i + 2)
            if level then
                local close = text:find(']' .. level .. ']', i + 2, true)
                i = close and close + #level + 2 or n + 1
            else
                local eol = text:find('\n', i, true)
                i = eol or n + 1
            end
        elseif c == '"' or c == "'" then
            local j = i + 1
            while j <= n do
                local d = text:sub(j, j)
                if d == '\\' then
                    j = j + 2
                elseif d == c or d == '\n' then
                    break
                else
                    j = j + 1
                end
            end
            i = j + 1
        elseif c == '[' and text:match('^%[=*%[', i) then
            local level = text:match('^%[(=*)%[', i)
            local close = text:find(']' .. level .. ']', i, true)
            i = close and close + #level + 2 or n + 1
        elseif c:match('[%a_]') then
            local word = text:match('^[%w_]+', i)
            local before = i > 1 and text:sub(i - 1, i - 1) or ''
            if word == 'InGameFunction' and not before:match('[%w_%.:]') then
                local params = text:match('^InGameFunction%s*%(%s*function%s*()%b()', i)
                if params then
                    local close = text:match('^%b()()', params)
                    if close then
                        positions[#positions + 1] = close
                    end
                end
            end
            i = i + #word
        else
            i = i + 1
        end
    end
    return positions
end

---@param uri string
---@param text string
function OnSetText(uri, text)
    local ok, path = pcall(furi.decode, uri)
    if not ok or not path then return nil end
    local name = path:gsub('\\', '/'):match('[^/]*$')
    if name == 'manifest.lua' then
        return { { start = 1, finish = 0, text = MANIFEST } }
    end
    if isLegacy(path) then
        return { { start = 1, finish = 0, text = LEGACY } }
    end
    local diffs = {}
    for _, at in ipairs(inGameBodies(text)) do
        diffs[#diffs + 1] = { start = at, finish = at - 1, text = INGAME }
    end
    if #diffs == 0 then return nil end
    return diffs
end
