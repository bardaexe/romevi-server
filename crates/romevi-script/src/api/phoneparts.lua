-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The parts of the phone the server fills for one player (3.36): `player.Phone.Contacts`,
-- `.Call`, `.Messages`, `.News`, `.Gallery` and `.Camera`. Each part with content is shown in
-- place of the stock app, on the game's own list screen; what the player picks comes back as the
-- hooks of `Phone` below. The helpers are `phone.lua`'s (api.Phone...).
local api, P = ...
local type, ipairs, tostring, tointeger = type, ipairs, tostring, math.tointeger

local PlayerPhone = api.Extend('PlayerPhone')
local PhoneContacts = api.Class('PhoneContacts', { var = 'contacts' })
local PhoneCalls = api.Class('PhoneCalls', { var = 'calls' })
local PhoneCall = api.Class('PhoneCall', { var = 'call' })
local PhoneMessages = api.Class('PhoneMessages', { var = 'messages' })
local PhoneNews = api.Class('PhoneNews', { var = 'news' })
local PhoneGallery = api.Class('PhoneGallery', { var = 'gallery' })
local PhoneCamera = api.Class('PhoneCamera', { var = 'camera' })

local text, texts, only, playerId = api.PhoneText, api.PhoneTexts, api.PhoneOnly, api.PhonePlayerId
local MAX_ID, MAX_TEXT, MAX_TITLE, MAX_MESSAGE = 64, 120, 32, 200
local MAX_CONTACTS, MAX_ACTIONS, MAX_THREADS, MAX_MESSAGES, MAX_REPLIES = 64, 8, 16, 32, 8
local MAX_ARTICLES, MAX_ALBUMS, MAX_PICTURES = 32, 3, 19
local ACTION_LABELS = { call = 'Call', message = 'Message' }

local calls = {}  -- call id -> PhoneCall, this resource's

local function phone(where) return api.PhoneP(where) end

local function done(ok, why)
    if ok then return true end
    return false, why
end

-- The part object of a player's phone, made once.
local function part(Class, name)
    PlayerPhone:Property(name, function(self)
        local parts = api.Data(self).parts
        local found = parts[name]
        if not found then
            found = Class:New({ phone = self, id = playerId(self) })
            parts[name] = found
        end
        return found
    end)
end
part(PhoneContacts, 'Contacts')
part(PhoneCalls, 'Call')
part(PhoneMessages, 'Messages')
part(PhoneNews, 'News')
part(PhoneGallery, 'Gallery')
part(PhoneCamera, 'Camera')

local function owner(self) return api.Data(self).id end

local function list(where, what, value, most)
    if type(value) ~= 'table' or api.ClassOf(value) then
        api.Fail('%s: %s must be a list of tables', where, what)
    end
    api.WholeList(where, what, value)
    if #value > most then api.Fail('%s: %s holds at most %d, not %d', where, what, most, #value) end
    return value
end

local function title(where, value) return text(where, 'title', value, MAX_TITLE, false) end

-- Contacts ----------------------------------------------------------------------------------

local function contact(where, value, i)
    local what = 'contact ' .. i
    if type(value) ~= 'table' then api.Fail('%s: %s must be a table', where, what) end
    only('A contact', value, { id = true, name = true, actions = true })
    local actions = {}
    for j, action in ipairs(list(where, what .. '.actions', value.actions or {}, MAX_ACTIONS)) do
        if type(action) == 'string' then
            text(where, what .. '.actions ' .. j, action, MAX_ID, true)
            actions[j] = { id = action, label = ACTION_LABELS[action] or action }
        else
            actions[j] = {
                id = text(where, what .. '.actions ' .. j .. '.id', action.id, MAX_ID, true),
                label = text(where, what .. '.actions ' .. j .. '.label', action.label, MAX_TEXT, true),
            }
        end
    end
    return {
        id = text(where, what .. '.id', value.id, MAX_ID, true),
        name = text(where, what .. '.name', value.name, MAX_TEXT, true),
        actions = #actions > 0 and actions or nil,
    }
end

local function setContacts(self, where, value, newTitle)
    local out = {}
    for i, entry in ipairs(list(where, 'contacts', value, MAX_CONTACTS)) do out[i] = contact(where, entry, i) end
    return done(phone(where).contacts(owner(self), newTitle, out))
end

PhoneContacts:Method('Set', function(self, contacts, newTitle)
    return setContacts(self, 'contacts:Set', contacts, title('contacts:Set', newTitle))
end)

PhoneContacts:Method('Get', function(self)
    return phone('contacts:Get').contactList(owner(self))
end)

PhoneContacts:Method('Add', function(self, entry)
    local where = 'contacts:Add'
    local all = phone(where).contactList(owner(self))
    local added = contact(where, entry, #all + 1)
    local kept = {}
    for _, known in ipairs(all) do
        if known.id ~= added.id then kept[#kept + 1] = known end
    end
    kept[#kept + 1] = added
    return setContacts(self, where, kept)
end)

PhoneContacts:Method('Remove', function(self, contactId)
    local where = 'contacts:Remove'
    text(where, 'argument 1 (id)', contactId, MAX_ID, true)
    local kept, found = {}, false
    for _, known in ipairs(phone(where).contactList(owner(self))) do
        if known.id == contactId then found = true else kept[#kept + 1] = known end
    end
    if not found then return false end
    return setContacts(self, where, kept)
end)

PhoneContacts:Method('Clear', function(self)
    return done(phone('contacts:Clear').clearPart(owner(self), 'contacts'))
end)

PhoneContacts:Method('SetTitle', function(self, newTitle)
    local where = 'contacts:SetTitle'
    text(where, 'argument 1 (title)', newTitle, MAX_TITLE, true)
    return done(phone(where).contacts(owner(self), newTitle, phone(where).contactList(owner(self))))
end)

-- Calls -------------------------------------------------------------------------------------

local function call(self, where, options, ringing)
    options = api.Arg(where, 1, options, 'table', 'options')
    only('A call option', options, { name = true, status = true })
    local name = text(where, 'name', options.name, MAX_TEXT, true)
    local status = text(where, 'status', options.status, MAX_TEXT, false) or (ringing and 'Incoming call' or 'Calling')
    local callId, why = phone(where).startCall(owner(self), name, status, ringing)
    if not callId then return nil, why end
    callId = tointeger(callId)
    local made = PhoneCall:New({ id = callId, player = owner(self) })
    calls[callId] = made
    return made
end

PhoneCalls:Method('Start', function(self, options) return call(self, 'calls:Start', options, false) end)
PhoneCalls:Method('Ring', function(self, options) return call(self, 'calls:Ring', options, true) end)

PhoneCalls:Method('Get', function(self)
    local callId = phone('calls:Get').call(owner(self))
    return callId and calls[tointeger(callId)] or nil
end)

PhoneCall:Property('Id', function(self) return api.Data(self).id end)
PhoneCall:Property('Player', function(self) return api.Player(api.Data(self).player) end)

PhoneCall:Method('SetStatus', function(self, status)
    local where = 'call:SetStatus'
    text(where, 'argument 1 (status)', status, MAX_TEXT, true)
    local state = api.Data(self)
    return phone(where).callStatus(state.player, state.id, status)
end)

PhoneCall:Method('End', function(self)
    local state = api.Data(self)
    return phone('call:End').endCall(state.player, state.id)
end)

PhoneCall:ToString(function(self) return 'PhoneCall ' .. api.Data(self).id end)

-- Messages ----------------------------------------------------------------------------------

local function message(where, what, value)
    if type(value) ~= 'table' then api.Fail('%s: %s must be a table', where, what) end
    only('A message', value, { from = true, text = true })
    if value.from ~= 'me' and value.from ~= 'them' then
        api.Fail("%s: %s.from must be 'me' or 'them', not %s", where, what, tostring(value.from))
    end
    return { me = value.from == 'me', text = text(where, what .. '.text', value.text, MAX_MESSAGE, true) }
end

PhoneMessages:Method('SetThreads', function(self, threads, newTitle)
    local where = 'messages:SetThreads'
    local out = {}
    for i, thread in ipairs(list(where, 'threads', threads, MAX_THREADS)) do
        local what = 'thread ' .. i
        only('A thread', thread, { id = true, title = true, unread = true })
        out[i] = {
            id = text(where, what .. '.id', thread.id, MAX_ID, true),
            title = text(where, what .. '.title', thread.title, MAX_TEXT, true),
            unread = api.Arg(where, 1, thread.unread, 'integer?', 'unread') or 0,
        }
    end
    return done(phone(where).threads(owner(self), title(where, newTitle), out))
end)

PhoneMessages:Method('SetThread', function(self, threadId, messages, replies)
    local where = 'messages:SetThread'
    text(where, 'argument 1 (id)', threadId, MAX_ID, true)
    local out = {}
    for i, value in ipairs(list(where, 'messages', messages, MAX_MESSAGES)) do
        out[i] = message(where, 'message ' .. i, value)
    end
    local choices = replies and texts(where, 'replies', replies, 0, MAX_REPLIES, MAX_TEXT) or nil
    return done(phone(where).thread(owner(self), threadId, out, choices))
end)

PhoneMessages:Method('Push', function(self, threadId, value)
    local where = 'messages:Push'
    text(where, 'argument 1 (id)', threadId, MAX_ID, true)
    return done(phone(where).push(owner(self), threadId, message(where, 'argument 2 (message)', value)))
end)

PhoneMessages:Method('SetReplies', function(self, threadId, replies)
    local where = 'messages:SetReplies'
    text(where, 'argument 1 (id)', threadId, MAX_ID, true)
    local choices = texts(where, 'replies', replies, 0, MAX_REPLIES, MAX_TEXT)
    return done(phone(where).thread(owner(self), threadId, nil, choices))
end)

PhoneMessages:Method('Clear', function(self)
    return done(phone('messages:Clear').clearPart(owner(self), 'messages'))
end)

-- News, Gallery, Camera ---------------------------------------------------------------------

PhoneNews:Method('Set', function(self, articles, newTitle)
    local where = 'news:Set'
    local out = {}
    for i, article in ipairs(list(where, 'articles', articles, MAX_ARTICLES)) do
        local what = 'article ' .. i
        only('An article', article, { id = true, headline = true, byline = true, text = true })
        out[i] = {
            id = text(where, what .. '.id', article.id, MAX_ID, true),
            headline = text(where, what .. '.headline', article.headline, MAX_TEXT, true),
            byline = text(where, what .. '.byline', article.byline, MAX_TEXT, false) or '',
            text = text(where, what .. '.text', article.text, MAX_MESSAGE, false) or '',
        }
    end
    return done(phone(where).news(owner(self), title(where, newTitle), out))
end)

PhoneNews:Method('Clear', function(self)
    return done(phone('news:Clear').clearPart(owner(self), 'news'))
end)

PhoneGallery:Method('SetAlbums', function(self, albums, newTitle)
    local where = 'gallery:SetAlbums'
    local out = {}
    for i, album in ipairs(list(where, 'albums', albums, MAX_ALBUMS)) do
        local what = 'album ' .. i
        only('An album', album, { id = true, title = true, pictures = true })
        local pictures = list(where, what .. '.pictures', album.pictures or {}, MAX_PICTURES)
        for j, name in ipairs(pictures) do api.PhonePictureName(where, what .. '.pictures ' .. j, name) end
        out[i] = {
            id = text(where, what .. '.id', album.id, MAX_ID, true),
            title = text(where, what .. '.title', album.title, MAX_TEXT, true),
            pictures = pictures,
        }
    end
    return done(phone(where).gallery(owner(self), title(where, newTitle), out))
end)

PhoneGallery:Method('Clear', function(self)
    return done(phone('gallery:Clear').clearPart(owner(self), 'gallery'))
end)

PhoneCamera:Method('SetAllowed', function(self, on)
    local where = 'camera:SetAllowed'
    return done(phone(where).stock(owner(self), 'camera', 'enabled', api.Arg(where, 1, on, 'boolean', 'on')))
end)

PhoneCamera:Method('IsAllowed', function(self)
    return phone('camera:IsAllowed').stockEnabled(owner(self), 'camera')
end)

-- Hooks -------------------------------------------------------------------------------------

local player = api.PhoneHookPlayer

-- The player and this resource's call, then the rest.
local function ourCall(playerId, callId, ...)
    local who, found = api.Player(playerId), calls[tointeger(callId) or -1]
    if who == nil or found == nil then return end
    return who, found, ...
end

local PhoneGroup = api.Extend('Phone')
PhoneGroup:Hook('OnContactSelected', { from = player })
PhoneGroup:Hook('OnContactAction', { from = player })
PhoneGroup:Hook('OnCallAnswered', { from = ourCall })
PhoneGroup:Hook('OnCallEnded', { from = function(playerId, callId, by)
    local who, found = ourCall(playerId, callId)
    if who == nil then return end
    calls[found.Id] = nil
    return who, found, by
end })
PhoneGroup:Hook('OnThreadOpened', { from = player })
PhoneGroup:Hook('OnMessageReply', { from = player })
PhoneGroup:Hook('OnNewsOpened', { from = player })
PhoneGroup:Hook('OnGalleryPictureSelected', { from = player })
