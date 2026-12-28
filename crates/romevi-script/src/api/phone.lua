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
-- { id, key, player, spec } where spec is what the server is given ({ label, icon, badge, number,
-- order, rows, gallery, page, list }). What an app holds and shows of its own is
-- `phoneentries.lua`.
local api, P = ...
local type, ipairs, pairs, tostring, mathtype, tointeger = type, ipairs, pairs, tostring, math.type,
    math.tointeger

local Phone = api.Group('Phone')
local PlayerPhone = api.Class('PlayerPhone', { var = 'phone' })
local PhoneApp = api.Class('PhoneApp', { var = 'app' })
local PhoneAppDesign = api.Class('PhoneAppDesign', { var = 'design' })

local STOCK = {
    'messages', 'vehicles', 'taxi', 'contacts', 'camera', 'payments', 'fitness', 'gallery', 'photos',
    'news', 'weather', 'realestate', 'video', 'settings',
}
local IS_STOCK = {}
for _, word in ipairs(STOCK) do IS_STOCK[word] = true end
local MODES = { shown = true, taken = true, hidden = true }
local MAX_LABEL, MAX_TEXT, MIN_ROWS, MAX_ROWS, MAX_LIST = 32, 120, 2, 3, 11
local MAX_ALBUMS, MAX_PHOTOS, MAX_PICTURE_NAME = 3, 19, 64
local MAX_KEY, MAX_NOTE, MAX_TABS, MAX_PATH = 64, 32, 5, 256
local MAX_ORDER, MAX_NUMBER, MAX_OWNER = 1000, 999, 40

local mine = {}                                     -- id -> PhoneApp, this resource's
api.PhoneApps = mine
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

local ICON_HINT = 'a stock app (camera, news...), a picture set with phone:SetPicture or a PNG file of the resource'

-- A picture by its name, or a PNG file of the resource: the file is given to the player's phone
-- under a name made of its path. The name, or nil and why.
local function picture(where, what, value, playerId)
    if type(value) ~= 'string' then api.Fail('%s: %s must be %s', where, what, ICON_HINT) end
    if not value:find('/', 1, true) and not value:lower():find('%.png$') then
        return pictureName(where, what, value)
    end
    text(where, what, value, MAX_PATH, true)
    -- With a page, the pictures `files` lists are the page's: they are looked for there too.
    local png = P.loadFile(value) or phone(where).pagePicture(value)
    if not png then api.Fail("%s: %s: the resource has no file '%s'", where, what, value) end
    local name = ('file.' .. value:gsub('[^%w_%-%.]', '_')):sub(-MAX_PICTURE_NAME)
    local ok, why = phone(where).picture(playerId, name, png)
    if not ok then return nil, why end
    return name
end
api.PhonePicture = picture

local function icon(where, value, playerId)
    if value == nil or IS_STOCK[value] then return value end
    return picture(where, 'icon', value, playerId)
end

-- A badge: true or false for the dot, a whole number for the dot and the number.
local function badge(where, spec, value)
    if mathtype(value) == 'integer' then
        if value < 0 or value > MAX_NUMBER then
            api.Fail('%s: badge must be 0 to %d, not %d', where, MAX_NUMBER, value)
        end
        spec.badge, spec.number = value > 0, value
        return
    end
    if value ~= nil and type(value) ~= 'boolean' then
        api.Fail('%s: badge must be true, false or a whole number, not %s', where, api.ClassOf(value) or type(value))
    end
    spec.badge, spec.number = value == true, 0
end

local function order(where, value)
    if value == nil then return 0 end
    if mathtype(value) ~= 'integer' or value < -MAX_ORDER or value > MAX_ORDER then
        api.Fail('%s: order must be a whole number from %d to %d', where, -MAX_ORDER, MAX_ORDER)
    end
    return value
end

-- What makes an app a list of its own: true, or { title, tabs, input = { hint, button }, empty }.
local function listOf(where, value)
    if value == nil or value == false then return nil end
    if value == true then value = {} end
    if type(value) ~= 'table' then api.Fail('%s: list must be true or a table', where) end
    only('A list', value, { title = true, tabs = true, input = true, empty = true })
    local input = value.input
    if input ~= nil then
        if type(input) ~= 'table' then api.Fail('%s: list.input must be a table', where) end
        only('A list input', input, { hint = true, button = true })
        input = {
            hint = text(where, 'list.input.hint', input.hint, MAX_NOTE, false) or 'Write here',
            button = text(where, 'list.input.button', input.button, MAX_NOTE, false) or 'Send',
        }
    end
    return {
        title = text(where, 'list.title', value.title, MAX_TEXT, false) or '',
        tabs = value.tabs and texts(where, 'list.tabs', value.tabs, 0, MAX_TABS, MAX_NOTE) or {},
        input = input,
        empty = text(where, 'list.empty', value.empty, MAX_TEXT, false) or '',
    }
end

local function flag(where, options, name)
    return api.Arg(where, 1, options[name], 'boolean?', name) or false
end

-- What makes an app a page of the resource (one of its `dui_pages`).
local function pageOf(where, options)
    if options.page == nil then
        for _, name in ipairs({ 'sideways', 'keyboard', 'cursor' }) do
            if options[name] ~= nil then api.Fail('%s: %s is for an app with a page', where, name) end
        end
        return nil
    end
    return {
        page = text(where, 'page', options.page, MAX_PATH, true),
        sideways = flag(where, options, 'sideways'),
        keyboard = flag(where, options, 'keyboard') or flag(where, options, 'cursor'),
        cursor = flag(where, options, 'cursor'),
    }
end

local function byKey(playerId, key)
    for _, app in pairs(mine) do
        local state = api.Data(app)
        if state.player == playerId and state.key == key then return app end
    end
    return nil
end

local APP_OPTIONS = {
    id = true, label = true, icon = true, badge = true, order = true, page = true, sideways = true,
    keyboard = true, cursor = true, list = true, entries = true,
}

-- What the server is given of the app `options` describe, but its icon, which is sent to a player.
local function specOf(where, options)
    only('An app option', options, APP_OPTIONS)
    local spec = {
        label = text(where, 'label', options.label, MAX_LABEL, true),
        order = order(where, options.order),
        page = pageOf(where, options),
        list = listOf(where, options.list),
    }
    if spec.page and spec.list then api.Fail('%s: an app has a page or a list, not both', where) end
    if options.entries ~= nil then
        if type(options.entries) ~= 'table' or api.ClassOf(options.entries) then
            api.Fail('%s: entries must be a list of tables', where)
        end
        api.WholeList(where, 'entries', options.entries)
        if not spec.list then api.Fail('%s: entries are for an app made with `list`', where) end
    end
    badge(where, spec, options.badge)
    return spec
end

local function keyOf(where, value)
    return text(where, 'id', value, MAX_KEY, value ~= nil)
end

-- An app's design, made once for everybody (`Phone.DefineApp`): { options }, checked.
Phone:Function('DefineApp', function(options)
    local where = 'Phone.DefineApp'
    options = api.Arg(where, 1, options, 'table', 'options')
    if options.id == nil then api.Fail('%s: an app for everybody needs an id', where) end
    keyOf(where, options.id)
    specOf(where, options)
    local copy = {}
    for name, value in pairs(options) do copy[name] = value end
    return PhoneAppDesign:New({ options = copy })
end)

PhoneAppDesign:Property('Key', function(self) return api.Data(self).options.id end)
PhoneAppDesign:ToString(function(self) return 'PhoneAppDesign ' .. api.Data(self).options.id end)

-- The options of an app to add: a table's, or a design's with `changes` for this player.
local function added(where, value, changes)
    if api.ClassOf(value) ~= 'PhoneAppDesign' then
        if changes ~= nil then api.Fail('%s: changes are for an app of Phone.DefineApp', where) end
        return api.Arg(where, 1, value, 'table', 'options')
    end
    local options = {}
    for name, one in pairs(api.Data(value).options) do options[name] = one end
    for name, one in pairs(api.Arg(where, 2, changes, 'table?', 'changes') or {}) do
        if name == 'id' then api.Fail('%s: the id of a design stays', where) end
        options[name] = one
    end
    return options
end

PlayerPhone:Method('AddApp', function(self, value, changes)
    local where = 'phone:AddApp'
    local options = added(where, value, changes)
    local spec = specOf(where, options)
    local playerId = id(self)
    local key = keyOf(where, options.id)
    if key and byKey(playerId, key) then return nil, 'exists' end
    if options.icon ~= nil then
        local name, why = icon(where, options.icon, playerId)
        if not name then return nil, why end
        spec.icon = name
    end
    local appId, why = phone(where).addApp(playerId, spec)
    if not appId then return nil, why end
    appId = tointeger(appId)
    local app = PhoneApp:New({ id = appId, key = key, player = playerId, spec = spec, entries = {} })
    mine[appId] = app
    for _, entry in ipairs(options.entries or {}) do app:AddEntry(entry) end
    return app
end)

-- The app with an id, or of a design, that this resource added.
local function found(self, where, value)
    if api.ClassOf(value) == 'PhoneAppDesign' then return byKey(id(self), value.Key) end
    return byKey(id(self), api.Arg(where, 1, value, 'string', 'id'))
end

PlayerPhone:Method('FindApp', function(self, value) return found(self, 'phone:FindApp', value) end)

PlayerPhone:Method('RemoveApp', function(self, value)
    local app = found(self, 'phone:RemoveApp', value)
    return app ~= nil and app:Remove()
end)

PlayerPhone:Method('GetApps', function(self)
    local list = {}
    for _, appId in ipairs(phone('phone:GetApps').apps(id(self))) do
        list[#list + 1] = mine[tointeger(appId)]
    end
    return list
end)

-- Whose phone it is, in the game's own apps: a name, and a picture as an icon's; nil gives back
-- the player's name and the portrait of their look.
PlayerPhone:Method('SetOwner', function(self, owner)
    local where = 'phone:SetOwner'
    if owner == nil then return done(phone(where).owner(id(self), nil)) end
    owner = api.Arg(where, 1, owner, 'table', 'owner')
    only('An owner', owner, { name = true, picture = true })
    local name = text(where, 'name', owner.name, MAX_OWNER, owner.name ~= nil)
    local shown, why
    if owner.picture ~= nil then
        shown, why = picture(where, 'picture', owner.picture, id(self))
        if not shown then return false, why end
    end
    if not name and not shown then api.Fail('%s: an owner has a name, a picture or both', where) end
    return done(phone(where).owner(id(self), { name = name, picture = shown }))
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
PhoneApp:Property('Key', function(self) return api.Data(self).key end)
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
    local state = api.Data(self)
    local name, why
    if value ~= nil then
        name, why = icon(where, value, state.player)
        if not name then return false, why end
    end
    state.spec.icon = name
    return send(self, where)
end)

PhoneApp:Method('SetBadge', function(self, value)
    local where = 'app:SetBadge'
    if value == nil then api.Arg(where, 1, value, 'boolean', 'badge') end
    badge(where, api.Data(self).spec, value)
    return send(self, where)
end)

PhoneApp:Method('SetOrder', function(self, value)
    local where = 'app:SetOrder'
    api.Data(self).spec.order = order(where, api.Arg(where, 1, value, 'integer', 'order'))
    return send(self, where)
end)

-- The list's title, tabs, input and words without an entry, anew.
PhoneApp:Method('SetList', function(self, options)
    local where = 'app:SetList'
    local spec = api.Data(self).spec
    if not spec.list then api.Fail("%s: only an app made with `list` has one", where) end
    spec.list = listOf(where, api.Arg(where, 1, options, 'table', 'options'))
    return send(self, where)
end)

-- A borrowed screen is for an app without a screen of its own.
local function borrows(self, where)
    local spec = api.Data(self).spec
    if spec.page or spec.list then
        api.Fail('%s: this app shows its own %s', where, spec.page and 'page' or 'list')
    end
    return spec
end

PhoneApp:Method('ShowRows', function(self, screen)
    local where = 'app:ShowRows'
    screen = api.Arg(where, 1, screen, 'table', 'screen')
    borrows(self, where)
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
    borrows(self, where)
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
    local spec = borrows(self, 'app:ShowNothing')
    spec.rows, spec.gallery = nil, nil
    return send(self, 'app:ShowNothing')
end)

PhoneApp:Method('Remove', function(self)
    local state = api.Data(self)
    if mine[state.id] ~= self then return false end
    mine[state.id] = nil
    if api.PhoneForget then api.PhoneForget(self) end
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
