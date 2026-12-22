-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The game's own phone (3.36): `player.Phone` (PlayerPhone), the apps a resource puts on one
-- player's phone (PhoneApp) and the hooks of `Phone`. The server keeps what each resource put
-- there and sends the player's game the whole of it (`P.phone`, the server's `api/phone.rs`); the
-- game reports what the player did, by an app's id and a row, which the server checks first.
-- The parts the server fills (Contacts, calls, Messages, News, the Gallery, the camera) are
-- `phoneparts.lua`.
--
-- An app is its resource's: `mine[id]` the PhoneApp of this resource, its private state
-- { id, player, spec } where spec is what the server is given ({ label, icon, badge, rows,
-- gallery }).
local api, P = ...
local type, ipairs, pairs, tostring, mathtype, tointeger = type, ipairs, pairs, tostring, math.type,
    math.tointeger

local Phone = api.Group('Phone')
local PlayerPhone = api.Class('PlayerPhone', { var = 'phone' })
local PhoneApp = api.Class('PhoneApp', { var = 'app' })

local STOCK = {
    'messages', 'vehicles', 'taxi', 'contacts', 'camera', 'payments', 'fitness', 'gallery', 'photos',
    'news', 'weather', 'realestate', 'video', 'settings',
}
local IS_STOCK = {}
for _, word in ipairs(STOCK) do IS_STOCK[word] = true end
local MODES = { shown = true, taken = true, hidden = true }
local MAX_LABEL, MAX_TEXT, MIN_ROWS, MAX_ROWS, MAX_LIST = 32, 120, 2, 3, 11
local MAX_ALBUMS, MAX_PHOTOS, MAX_PICTURE_NAME = 3, 19, 64

local mine = {}                                     -- id -> PhoneApp, this resource's
local phones = setmetatable({}, { __mode = 'k' })    -- Player -> PlayerPhone

local function phone(where)
    local found = P.phone
    if not found then api.Fail('%s: the phone needs the server', where) end
    return found
end
api.PhoneP = phone

-- A text of 1 to `most` bytes (0 allowed when not `required`).
local function text(where, what, value, most, required)
    if value == nil and not required then return nil end
    if type(value) ~= 'string' then
        api.Fail('%s: %s must be a string, not %s', where, what, api.ClassOf(value) or type(value))
    end
    if (required and #value < 1) or #value > most then
        api.Fail('%s: %s must be %d to %d bytes, not %d', where, what, required and 1 or 0, most, #value)
    end
    return value
end
api.PhoneText = text

local function stock(where, word)
    if type(word) ~= 'string' or not IS_STOCK[word] then
        local hint = type(word) == 'string' and api.Closest(word, STOCK)
        api.Fail("%s: '%s' is not a stock app%s", where, tostring(word), hint and ("; did you mean '" .. hint .. "'?") or '')
    end
    return word
end
api.PhoneStock = stock

local function pictureName(where, what, value)
    text(where, what, value, MAX_PICTURE_NAME, true)
    if not value:match('^[%w_%-%.]+$') then
        api.Fail('%s: %s may hold letters, digits, _, - and . only', where, what)
    end
    return value
end
api.PhonePictureName = pictureName

-- A list of texts, each 1 to `most` bytes.
local function texts(where, what, list, low, high, most)
    if type(list) ~= 'table' or api.ClassOf(list) then
        api.Fail('%s: %s must be a list of strings', where, what)
    end
    api.WholeList(where, what, list)
    if #list < low or #list > high then
        api.Fail('%s: %s must hold %d to %d strings, not %d', where, what, low, high, #list)
    end
    local out = {}
    for i, value in ipairs(list) do out[i] = text(where, what .. ' ' .. i, value, most, true) end
    return out
end
api.PhoneTexts = texts

local function done(ok, why)
    if ok then return true end
    return false, why
end

local function only(where, options, keys)
    for key in pairs(options) do
        if not keys[key] then
            local names = {}
            for name in pairs(keys) do names[#names + 1] = name end
            table.sort(names)
            api.Unknown(where, key, names)
        end
    end
end
api.PhoneOnly = only

-- PlayerPhone -------------------------------------------------------------------------------

api.Extend('Player'):Property('Phone', function(player)
    local found = phones[player]
    if not found then
        found = PlayerPhone:New({ id = player.Id, player = player, parts = {} })
        phones[player] = found
    end
    return found
end)

local function id(self) return api.Data(self).id end
api.PhonePlayerId = id

PlayerPhone:Property('Player', function(self) return api.Data(self).player end)

PlayerPhone:Method('CanAddApps', function(self)
    return done(phone('phone:CanAddApps').supported(id(self)))
end)

PlayerPhone:Method('GetState', function(self)
    return phone('phone:GetState').state(id(self))
end)

PlayerPhone:Method('IsOpen', function(self)
    local state = phone('phone:IsOpen').state(id(self))
    return state ~= nil and state ~= 'away'
end)

PlayerPhone:Method('GetOpenApp', function(self)
    local open = phone('phone:GetOpenApp').openApp(id(self))
    if type(open) == 'number' then return mine[tointeger(open)] end
    return open
end)

local ICON_HINT = 'a stock app (camera, news...) or a picture set with phone:SetPicture'

local function icon(where, value)
    if value == nil then return nil end
    if type(value) ~= 'string' then api.Fail('%s: icon must be %s', where, ICON_HINT) end
    if IS_STOCK[value] then return value end
    return pictureName(where, 'icon', value)
end

PlayerPhone:Method('AddApp', function(self, options)
    local where = 'phone:AddApp'
    options = api.Arg(where, 1, options, 'table', 'options')
    only('An app option', options, { label = true, icon = true, badge = true })
    local spec = {
        label = text(where, 'label', options.label, MAX_LABEL, true),
        icon = icon(where, options.icon),
        badge = api.Arg(where, 1, options.badge, 'boolean?', 'badge') or false,
    }
    local appId, why = phone(where).addApp(id(self), spec)
    if not appId then return nil, why end
    appId = tointeger(appId)
    local app = PhoneApp:New({ id = appId, player = id(self), spec = spec })
    mine[appId] = app
    return app
end)

PlayerPhone:Method('GetApps', function(self)
    local list = {}
    for _, appId in ipairs(phone('phone:GetApps').apps(id(self))) do
        list[#list + 1] = mine[tointeger(appId)]
    end
    return list
end)

PlayerPhone:Method('SetPicture', function(self, name, png)
    local where = 'phone:SetPicture'
    pictureName(where, 'argument 1 (name)', name)
    api.Arg(where, 2, png, 'string', 'png')
    return done(phone(where).picture(id(self), name, png))
end)

PlayerPhone:Method('SetApp', function(self, app, mode)
    local where = 'phone:SetApp'
    stock(where, app)
    if mode ~= nil and not MODES[mode] then
        api.Fail("%s: argument 2 (mode) must be 'shown', 'taken', 'hidden' or nil, not %s", where, tostring(mode))
    end
    return done(phone(where).stock(id(self), app, 'mode', mode))
end)

PlayerPhone:Method('GetApp', function(self, app)
    return phone('phone:GetApp').stockMode(id(self), stock('phone:GetApp', app))
end)

PlayerPhone:Method('SetAppBadge', function(self, app, on)
    local where = 'phone:SetAppBadge'
    stock(where, app)
    return done(phone(where).stock(id(self), app, 'badge', api.Arg(where, 2, on, 'boolean', 'on')))
end)

PlayerPhone:Method('SetAppEnabled', function(self, app, on)
    local where = 'phone:SetAppEnabled'
    stock(where, app)
    return done(phone(where).stock(id(self), app, 'enabled', api.Arg(where, 2, on, 'boolean', 'on')))
end)

-- The phone the player takes out: one of the game's (`Phone.GetModels`), kept by the server
-- and shown to everyone; nil lets the game pick again.
PlayerPhone:Method('SetModel', function(self, model)
    local where = 'phone:SetModel'
    if model ~= nil and mathtype(model) ~= 'integer' then
        api.Fail('%s: argument 1 (model) must be a phone model key (Phone.GetModels) or nil, not %s', where,
            api.ClassOf(model) or type(model))
    end
    local ok, why = phone(where).setModel(id(self), model)
    if why == 'invalid' then
        api.Fail("%s: 0x%016x is not one of the game's phones (Phone.GetModels)", where, model)
    end
    return done(ok, why)
end)

PlayerPhone:Method('GetModel', function(self)
    return phone('phone:GetModel').model(id(self))
end)

PlayerPhone:ToString(function(self) return 'PlayerPhone ' .. id(self) end)

-- PhoneApp ----------------------------------------------------------------------------------

PhoneApp:Property('Id', function(self) return api.Data(self).id end)
PhoneApp:Property('Player', function(self) return api.Player(api.Data(self).player) end)

-- Send the app's description again; false and why when the server refuses it.
local function send(app, where)
    local state = api.Data(app)
    if mine[state.id] ~= app then return false, 'gone' end
    return done(phone(where).setApp(state.id, state.spec))
end

PhoneApp:Method('SetLabel', function(self, label)
    local where = 'app:SetLabel'
    api.Data(self).spec.label = text(where, 'argument 1 (label)', label, MAX_LABEL, true)
    return send(self, where)
end)

PhoneApp:Method('SetIcon', function(self, value)
    local where = 'app:SetIcon'
    api.Data(self).spec.icon = icon(where, value)
    return send(self, where)
end)

PhoneApp:Method('SetBadge', function(self, on)
    local where = 'app:SetBadge'
    api.Data(self).spec.badge = api.Arg(where, 1, on, 'boolean', 'on')
    return send(self, where)
end)

PhoneApp:Method('ShowRows', function(self, screen)
    local where = 'app:ShowRows'
    screen = api.Arg(where, 1, screen, 'table', 'screen')
    only('A rows screen', screen, { title = true, subtitle = true, rows = true, section = true, list = true })
    local spec = api.Data(self).spec
    spec.rows = {
        title = text(where, 'title', screen.title, MAX_TEXT, false) or '',
        subtitle = text(where, 'subtitle', screen.subtitle, MAX_TEXT, false) or '',
        rows = texts(where, 'rows', screen.rows, MIN_ROWS, MAX_ROWS, MAX_TEXT),
        section = text(where, 'section', screen.section, MAX_TEXT, false) or '',
        list = screen.list and texts(where, 'list', screen.list, 0, MAX_LIST, MAX_TEXT) or {},
    }
    spec.gallery = nil
    return send(self, where)
end)

PhoneApp:Method('ShowGallery', function(self, albums)
    local where = 'app:ShowGallery'
    albums = api.Arg(where, 1, albums, 'table', 'albums')
    if #albums < 1 or #albums > MAX_ALBUMS then
        api.Fail('%s: a gallery has 1 to %d albums, not %d', where, MAX_ALBUMS, #albums)
    end
    local out = {}
    for i, album in ipairs(albums) do
        local what = 'album ' .. i
        if type(album) ~= 'table' then api.Fail('%s: %s must be a table', where, what) end
        only('An album', album, { title = true, pictures = true })
        local photos = album.pictures or {}
        if type(photos) ~= 'table' or #photos > MAX_PHOTOS then
            api.Fail('%s: %s.pictures must be a list of at most %d picture names', where, what, MAX_PHOTOS)
        end
        for j, name in ipairs(photos) do pictureName(where, what .. '.pictures ' .. j, name) end
        out[i] = { title = text(where, what .. '.title', album.title, MAX_TEXT, true), photos = photos }
    end
    local spec = api.Data(self).spec
    spec.gallery, spec.rows = out, nil
    return send(self, where)
end)

PhoneApp:Method('ShowNothing', function(self)
    local spec = api.Data(self).spec
    spec.rows, spec.gallery = nil, nil
    return send(self, 'app:ShowNothing')
end)

PhoneApp:Method('Remove', function(self)
    local state = api.Data(self)
    if mine[state.id] ~= self then return false end
    mine[state.id] = nil
    return phone('app:Remove').removeApp(state.id)
end)

PhoneApp:ToString(function(self) return 'PhoneApp ' .. api.Data(self).id end)

-- Hooks -------------------------------------------------------------------------------------

-- The player and, for an app of this resource, the app; a stock app by its word.
local function opened(playerId, app)
    local who = api.Player(playerId)
    if who == nil then return end
    if mathtype(app) ~= nil then
        local found = mine[tointeger(app)]
        if found == nil then return end
        return who, found
    end
    return who, app
end

-- The player and this resource's app, then the rest.
local function ours(playerId, app, ...)
    local who, found = api.Player(playerId), mine[tointeger(app) or -1]
    if who == nil or found == nil then return end
    return who, found, ...
end

local function player(playerId, ...)
    local who = api.Player(playerId)
    if who == nil then return end
    return who, ...
end
api.PhoneHookPlayer = player

Phone:Function('GetModels', function()
    return phone('Phone.GetModels').models()
end)

Phone:Hook('OnOpened', { from = player })
Phone:Hook('OnClosed', { from = player })
Phone:Hook('OnStateChanged', { from = player })
Phone:Hook('OnAppOpened', { from = opened })
Phone:Hook('OnAppClosed', { from = opened })
Phone:Hook('OnBack', { from = ours })
Phone:Hook('OnRowSelected', { from = ours })
Phone:Hook('OnRowHighlighted', { from = ours })
Phone:Hook('OnAlbumOpened', { from = ours })
Phone:Hook('OnPhotoSelected', { from = ours })
