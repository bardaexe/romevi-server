-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Assets: what the running resources stream to players' games (texture dictionaries, models,
-- archetypes, clip dictionaries, data files...), and where each player's game is with them. The
-- server knows the files (`P.assetFind`, `P.assetList`); each game reports its state
-- (`P.assetState`), and Rust fires `Assets.OnReady` and `Assets.OnFailed` when it changes.
local api, P = ...
local type = type

local Assets = api.Group('Assets')

-- The server's primitives; a runtime without a server (tests, tools) streams nothing.
local function find(asset) return P.assetFind and P.assetFind(asset) or nil end
local function list(kind) return P.assetList and P.assetList(kind) or {} end
local function state(id)
    if not P.assetState then return 'ready', 0, 0 end
    return P.assetState(id)
end

local KINDS = {
    texture = true, model = true, bounds = true, archetypes = true, map = true,
    animation = true, metadata = true, kit = true, data = true,
}

local function name(where, value)
    api.Arg(where, 1, value, 'string', 'name')
    if #value < 1 or #value > 128 then
        api.Fail('%s: argument 1 (name) must be 1 to 128 bytes, not %d', where, #value)
    end
    return value
end

local function player(where, value)
    local id = api.PlayerId(value)
    if not id or id <= 0 then
        api.Fail("%s: argument 1 (player) must be a Player or a player's id", where)
    end
    return id
end

Assets:Function('Has', function(asset)
    return find(name('Assets.Has', asset)) ~= nil
end)

Assets:Function('Info', function(asset)
    return find(name('Assets.Info', asset))
end)

Assets:Function('List', function(kind)
    if kind ~= nil then
        api.Arg('Assets.List', 1, kind, 'string', 'kind')
        if not KINDS[kind] then
            api.Fail("Assets.List: argument 1 (kind) must be one of texture, model, bounds, "
                .. "archetypes, map, animation, metadata, kit, data; not '%s'", kind)
        end
    end
    return list(kind)
end)

Assets:Function('GetState', function(who)
    local word = state(player('Assets.GetState', who))
    return word
end)

Assets:Function('IsReady', function(who)
    return state(player('Assets.IsReady', who)) == 'ready'
end)

Assets:Function('GetProgress', function(who)
    local _, bytes, total = state(player('Assets.GetProgress', who))
    return { bytes = bytes or 0, total = total or 0 }
end)

-- Rust fires 'Assets.OnReady' with (player id) when a game says every asset it can use is
-- live, and 'Assets.OnFailed' with (player id, reason) when it refused or could not finish.
Assets:Hook('OnReady', {
    from = function(id)
        if type(id) ~= 'number' then return end
        return api.Player(id) or id
    end,
})

Assets:Hook('OnFailed', {
    from = function(id, reason)
        if type(id) ~= 'number' then return end
        return api.Player(id) or id, reason
    end,
})
