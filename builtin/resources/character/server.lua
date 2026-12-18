-- SPDX-License-Identifier: LGPL-3.0-or-later
-- From XEL's xel_character, server.luau and client.luau (github.com/xel-framework/xel, commit
-- 2d36c50f), by Xeltax; adapted for ROME VI, December 2026: rewritten on ROME VI's classes. The
-- server makes people (Player:SetLook, Player:PreviewLook); the game only shows them.
--
-- A player who joins without a look is held before their spawn (Player:SetSpawnHold) and shown
-- the screen. Each choice shows a person in front of their camera; Done makes them that person,
-- keeps the look for their account, and lets the spawn go. Admins open the screen with
-- /character.

-- The least time between two looks a player sends as done, in milliseconds.
local DONE_EVERY = 1000
-- How far in front of the camera the person shown stands, in metres, for each view, and the
-- nearest and farthest a zoom puts them.
local FAR = { face = 1.6, body = 3.0 }
local NEAREST, FARTHEST = 1.0, 4.5
-- How much one turn of the wheel zooms.
local ZOOM_OUT, ZOOM_IN = 1.12, 0.89
-- How often the stage hides the player's own ped again, in milliseconds.
local HIDE_EVERY = 500
-- The two bodies, in the order the page shows them.
local BODIES = { 'm', 'f' }

local choosing = {}  -- player id -> what they are choosing (see open)
local ready = {}     -- player id -> their page has loaded
local waiting = {}   -- player id -> fresh: the screen opens once their page and the catalogues are
local catalogues = {} -- sex -> the screen's tabs, built once at start (see the end of the file)
local built = false

local function words()
    local out = {}
    for key, text in pairs(Config.Text.en) do
        out[key] = text
    end
    return out
end

-- The screen's stage, in the player's game: their own ped hidden and still; the person shown
-- stands where `spot` says, or in front of the camera; the page's turn, zoom and focus move it
-- there, without the server. Reports {x, y, z, heading} each time the person is to stand
-- elsewhere. Ends on the server's {action = 'end'}, putting the player's ped back when told to.
local Stage = InGameFunction(function(spot, far, nearest, farthest, zoomOut, zoomIn, hideEvery)
    local ped = Native.Player.PLAYER_PED_ID()
    local feet = Native.Entity.GET_ENTITY_COORDS(ped, false)
    local view, distance, heading, ending, restore = 'face', far.face, nil, false, false
    local function clamp(value, low, high)
        return math.max(low, math.min(high, value))
    end
    local function report()
        if spot then
            heading = heading or spot.w
            Server.Report({ x = spot.x, y = spot.y, z = spot.z, heading = heading })
            return
        end
        local camera = Native.Cam.GET_GAMEPLAY_CAM_COORD()
        local turn = Native.Cam.GET_FINAL_RENDERED_CAM_ROT(2)
        local yaw = math.rad(turn.z)
        local x = camera.x - math.sin(yaw) * distance
        local y = camera.y + math.cos(yaw) * distance
        -- Facing the camera.
        heading = heading or ((turn.z + 180) % 360)
        Server.Report({ x = x, y = y, z = feet.z, heading = heading })
    end
    Nui.OnCallback('turn', function(data)
        heading = ((heading or 0) + (tonumber(data and data.by) or 0)) % 360
        report()
        return 'ok'
    end)
    Nui.OnCallback('zoom', function(data)
        local by = tonumber(data and data.by) or 0
        distance = clamp(distance * (by > 0 and zoomOut or zoomIn), nearest, farthest)
        report()
        return 'ok'
    end)
    Nui.OnCallback('focus', function(data)
        view = (data and data.on == 'body') and 'body' or 'face'
        distance = far[view]
        report()
        return 'ok'
    end)
    Server.OnMessage(function(data)
        if type(data) == 'table' and data.action == 'end' then
            ending, restore = true, data.restore == true
        end
    end)
    report()
    while not ending do
        Native.Entity.SET_ENTITY_VISIBLE(ped, false)
        Native.Entity.FREEZE_ENTITY_POSITION(ped, true)
        Thread.Wait(hideEvery)
    end
    if restore then
        Native.Entity.SET_ENTITY_VISIBLE(ped, true)
        Native.Entity.FREEZE_ENTITY_POSITION(ped, false)
    end
end)

-- The colour of each hair colour family of EveryStyle.haircolorFamilies (1 blonde, 2 brown,
-- 3 black, 4 platinum, 5 bleach blonde, 6 red and fantasy, 7 other), for its swatch: a colour of
-- the family, not the style's own.
local FAMILY_COLOURS = { '#b08d57', '#5a3d2b', '#1f1a19', '#d9d4c7', '#e3cf98', '#9a3b2c', '#6e6863' }
-- How the page's short options tell the body a style was made for.
local MADE_CODE = { own = 'o', other = 'x' }
local UNKNOWN_CODE = '-'

-- The tabs of the screen for body `sex`, in the page's words, without what Config.Drop drops.
-- The body's own options come as {id, at, tag, color}; the rest of a part (the other body's and
-- the game's other styles) as short options: `ids`, eight hex digits each, `made`, one letter
-- each (o made for this body, x for the other, - not known), and for colours `colors`, one digit
-- each into `palette` (' ' none). The page makes them options again. Too long for one go of a
-- script: it waits a tick after each part and every Pieces.PAUSE_EVERY options.
local function pause()
    Thread.Wait(0)
end

local function catalogue(sex, said)
    local tabs, sheets = {}, Sheets[sex] or {}
    local every = Pieces.everyStyle()
    for _, tab in ipairs(Pieces.tabs) do
        local parts = {}
        for _, part in ipairs(tab.parts) do
            local options, ids, codes, colours = {}, {}, {}, {}
            if part == 'face' then
                for i, face in ipairs(Looks[sex].faces) do
                    if not Config.Drop[face.head] then
                        table.insert(options, { id = Pieces.text(face.head), at = sheets.face and i - 1 or nil, tag = face.age })
                    end
                end
            else
                Pieces.learn(sex, part, pause)
                for i, option in ipairs(Pieces.options(sex, part, every, pause)) do
                    if i % Pieces.PAUSE_EVERY == 0 then
                        pause()
                    end
                    if Config.Drop[option.hash] then
                        -- dropped by the server's owner
                    elseif option.own then
                        table.insert(options, {
                            id = Pieces.text(option.hash),
                            at = sheets[part] and option.own - 1 or nil,
                            tag = every and Pieces.styled(part) and 'own' or nil,
                            color = option.colour,
                        })
                    else
                        table.insert(ids, Pieces.text(option.hash))
                        table.insert(codes, MADE_CODE[option.made] or UNKNOWN_CODE)
                        table.insert(colours, option.family or ' ')
                    end
                end
            end
            if #options + #ids > 0 then
                local kind = Pieces.kind[part] or 'tiles'
                local random = nil
                if Pieces.chosenOnly[part] then
                    random = false
                end
                table.insert(parts, {
                    id = part, label = said[part], kind = kind,
                    none = Pieces.optional(part), options = options, sheet = sheets[part],
                    ids = #ids > 0 and table.concat(ids) or nil,
                    made = #ids > 0 and table.concat(codes) or nil,
                    colors = kind == 'tones' and #ids > 0 and table.concat(colours) or nil,
                    palette = kind == 'tones' and #ids > 0 and FAMILY_COLOURS or nil,
                    random = random,
                })
            end
            Thread.Wait(0)
        end
        if #parts > 0 then
            table.insert(tabs, {
                id = tab.id, label = said[tab.id], icon = tab.icon, focus = tab.focus,
                short = tab.short, random = tab.random, parts = parts,
            })
        end
    end
    return tabs
end

-- What the page shows for `state`: the look chosen, or the first one while Before is held.
local function standing(state)
    if state.before then
        return state.first
    end
    return state.look
end

-- Show the person of the look chosen, once the stage said where. One order at a time: a choice
-- made meanwhile is shown when it settles, the newest one.
local function show(player, state)
    if not state.at or choosing[player.Id] ~= state then
        return
    end
    if state.showing then
        state.again = true
        return
    end
    state.showing, state.again = true, false
    local look = standing(state)
    Nui.Send(player, { action = 'look', waiting = 'face' })
    local look_of = { model = Pieces.model(state.sex), pieces = Pieces.list(state.sex, look) }
    player:PreviewLook(look_of, state.at, state.heading):Then(function()
        state.showing = false
        if state.again and choosing[player.Id] == state then
            show(player, state)
        else
            Nui.Send(player, { action = 'look' })
        end
    end, function()
        state.showing = false
    end)
end

-- The body's look a player already has, as parts, or nil.
local function partsOf(look)
    if not look then
        return nil, nil
    end
    local sex = Pieces.bodyOf(look.model)
    if not sex then
        return nil, nil
    end
    local has = {}
    for _, hash in ipairs(look.pieces) do
        has[hash] = true
    end
    local parts = {}
    for _, face in ipairs(Looks[sex].faces) do
        if has[face.head] then
            parts.face = face.head
            break
        end
    end
    -- Each piece into its part; of two pieces of one part, the later one (as the game puts
    -- them on).
    for _, hash in ipairs(look.pieces) do
        local part = Pieces.partOf(sex, hash)
        if part then
            parts[part] = hash
        end
    end
    return sex, Pieces.checked(sex, parts, Config.Drop)
end

-- The page's open message for `state`.
local function opening(player, state)
    local said = words()
    local bodies = {}
    for _, sex in ipairs(BODIES) do
        table.insert(bodies, { id = sex, label = said[sex == 'm' and 'male' or 'female'] })
    end
    return {
        action = 'open',
        catalogue = catalogues[state.sex],
        look = Pieces.forPage(state.look),
        name = player.Name,
        ready = said[state.fresh and 'ready' or 'keep'],
        strings = said.page,
        bodies = bodies,
        body = state.sex,
    }
end

-- The screen, for `player`. `fresh`: a new player, held before their spawn, with no way out but
-- Done.
local function open(player, fresh)
    if choosing[player.Id] then
        return
    end
    if not ready[player.Id] or not built then
        waiting[player.Id] = fresh
        return
    end
    local sex, look = partsOf(player:GetLook())
    sex = sex or 'm'
    look = look or Pieces.first(sex)
    local state = { sex = sex, look = look, first = look, fresh = fresh, lastDone = nil }
    choosing[player.Id] = state
    Nui.Send(player, opening(player, state))
    Nui.SetFocus(player, true, true)
    state.stage = Stage:Run(player, Config.Spot, FAR, NEAREST, FARTHEST, ZOOM_OUT, ZOOM_IN, HIDE_EVERY)
    state.stage:OnReport(function(where)
        if choosing[player.Id] ~= state or type(where) ~= 'table' then
            return
        end
        state.at = Vector3(where.x, where.y, where.z)
        state.heading = where.heading
        show(player, state)
    end)
end

-- Out of the screen. `made`: the player is their new look now.
local function close(player, made)
    local state = choosing[player.Id]
    if not state then
        return
    end
    choosing[player.Id] = nil
    if state.stage then
        state.stage:Send({ action = 'end', restore = not made })
    end
    player:PreviewLook(nil)
    Nui.Send(player, { action = 'close' })
    Nui.SetFocus(player, false)
    player:SetSpawnHold(false)
end

-- A player without a look who is still joining: held, and shown the screen.
local function begin(player)
    if not Config.OnJoin or player:GetLook() then
        return
    end
    player:SetSpawnHold(true)
    open(player, true)
end

Player.OnJoining(begin)

-- Players already here when the resource starts: those not spawned yet, without a look.
for _, player in ipairs(Player.All()) do
    if not player:IsSpawned() then
        begin(player)
    end
end

Player.OnLeft(function(player)
    choosing[player.Id], ready[player.Id], waiting[player.Id] = nil, nil, nil
end)

-- The screens that waited for their page or for the catalogues, now both are there.
local function openWaiting(player)
    local fresh = waiting[player.Id]
    if fresh ~= nil and ready[player.Id] and built then
        waiting[player.Id] = nil
        open(player, fresh)
    end
end

-- The page loaded: a screen that waited for it opens.
Nui.OnCallback('ready', function(player)
    ready[player.Id] = true
    openWaiting(player)
    return 'ok'
end)

-- Both bodies' catalogues, once, then the screens that waited for them.
Thread.Create(function()
    local said = words()
    for _, sex in ipairs(BODIES) do
        catalogues[sex] = catalogue(sex, said)
    end
    built = true
    for _, player in ipairs(Player.All()) do
        openWaiting(player)
    end
end)

-- What the page sends is read through Pieces.checked: never shown or worn as it came.
local function hear(name, work)
    Nui.OnCallback(name, function(player, data)
        local state = choosing[player.Id]
        if state and type(data) == 'table' then
            work(player, state, data)
        end
        return 'ok'
    end)
end

hear('change', function(player, state, data)
    state.look = Pieces.checked(state.sex, data.look, Config.Drop)
    show(player, state)
end)

hear('before', function(player, state, data)
    state.before = data.on == true
    show(player, state)
end)

hear('body', function(player, state, data)
    if not Looks[data.id] or data.id == state.sex then
        return
    end
    state.sex = data.id
    state.look = Pieces.first(state.sex)
    state.first = state.look
    Nui.Send(player, opening(player, state))
    show(player, state)
end)

hear('done', function(player, state, data)
    local now = Timer.Now()
    if state.lastDone and now - state.lastDone < DONE_EVERY then
        return
    end
    state.lastDone = now
    local kept = Pieces.checked(state.sex, data.look, Config.Drop)
    local look = { model = Pieces.model(state.sex), pieces = Pieces.list(state.sex, kept) }
    player:SetLook(look):Then(function(result)
        if choosing[player.Id] ~= state then
            return
        end
        if result.made then
            close(player, true)
        else
            Nui.Send(player, { action = 'said', text = Config.Text.en.failed })
        end
    end, function()
        if choosing[player.Id] == state then
            Nui.Send(player, { action = 'said', text = Config.Text.en.failed })
        end
    end)
end)

-- The player took the focus back (Escape held): a new player has no way out but Done, so the page
-- takes it again; a screen an admin opened closes.
Nui.OnFocusLost(function(player)
    local state = choosing[player.Id]
    if not state then
        return
    end
    if state.fresh then
        Nui.SetFocus(player, true, true)
    else
        close(player, false)
    end
end)

Command.Register('character', function(player, args)
    local target = args[1] or player
    if not target then
        print('usage: character <player id>')
        return
    end
    open(target, false)
end, {
    help = Config.Text.en.command,
    params = { { name = 'player', type = 'player', optional = true } },
    restricted = true,
})
