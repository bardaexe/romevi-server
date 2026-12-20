-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- /model <name>     become a ped model, as the game makes it (no pieces of your own)
-- /wear <piece>     put a piece of the model's wardrobe on (its name, or its hash as 0x...)
-- /takeoff <piece>  take it off again
-- /tattoo <piece>   a tattoo is a piece like any other: its category is its body zone
-- /tryon <piece>    see yourself with the piece, beside you, without changing anything
-- /tryon            take the try-on away
-- /plain            back to the game's own character; the kept skin goes
--
-- The guide's two street bodies are the models 0xF696E2E66386F821 and 0xF78BB15D0A04C78B: a
-- whole person of one of them needs a head with its eyes, teeth, eye caps, upper and lower body
-- and skin, then clothes. A piece the model cannot wear comes back in `missing`.

-- Two changes of a player's own person are at least this far apart in their game.
local BETWEEN_CHANGES_MS = 8000
-- Where the try-on person stands: this far to the player's side, facing them.
local TRY_ON_SIDE = 1.5
local FACING_BACK = 180

-- Each player's time of their last change (Timer.Now()).
local changed = {}

-- A piece as the player typed it, as its hash: `0x...` as it is, a name hashed.
local function piece(text)
    if not text then return nil end
    return tonumber(text) or Hash.Of(text)
end

-- A piece of a skin as its hash (a skin may hold names or hashes).
local function hash_of(worn)
    return math.type(worn) == 'integer' and worn or Hash.Of(worn)
end

-- The time left before a new change is made, in milliseconds; 0 when it can be made now.
local function wait_left(player)
    local last = changed[player.Id]
    if not last then return 0 end
    return math.max(0, BETWEEN_CHANGES_MS - (Timer.Now() - last))
end

local function report(player, result)
    if not result.made then
        player:Notify('Your game could not make that person')
        return
    end
    if #result.missing > 0 then
        local refused = {}
        for _, hash in ipairs(result.missing) do refused[#refused + 1] = ('0x%08X'):format(hash) end
        player:Notify('Not for this model: ' .. table.concat(refused, ', '))
    end
end

-- Makes `player` the person `skin`, unless their last change was too recent.
local function change(player, skin)
    local left = wait_left(player)
    if left > 0 then
        player:Notify(('Wait %d more seconds'):format(math.ceil(left / 1000)))
        return
    end
    changed[player.Id] = Timer.Now()
    player:SetSkin(skin):Then(function(result) report(player, result) end, function(why)
        print(('wardrobe: no skin for %s (%s)'):format(player.Name, why))
    end)
end

-- The player's skin with `wanted` added, or nil when they have no skin of their own yet.
local function with_piece(player, wanted)
    local skin = player:GetSkin()
    if not skin then
        player:Notify('Pick a model first: /model <name>')
        return nil
    end
    local pieces = {}
    for _, worn in ipairs(skin.pieces or {}) do
        if hash_of(worn) ~= wanted then pieces[#pieces + 1] = worn end
    end
    pieces[#pieces + 1] = wanted
    return { model = skin.model, pieces = pieces }
end

Command.Register('model', function(player, args)
    if not player or not args[1] then return end
    change(player, { model = args[1] })
end, { help = 'Become a ped model: /model <name>' })

local function wear(player, args)
    local wanted = piece(args[1])
    if not player or not wanted then return end
    local skin = with_piece(player, wanted)
    if skin then change(player, skin) end
end

Command.Register('wear', wear, { help = 'Put a piece on: /wear <piece>' })
Command.Register('tattoo', wear, { help = 'Put a tattoo on: /tattoo <piece>' })

Command.Register('takeoff', function(player, args)
    local unwanted = piece(args[1])
    if not player or not unwanted then return end
    local skin = player:GetSkin()
    if not skin then return end
    local pieces = {}
    for _, worn in ipairs(skin.pieces or {}) do
        if hash_of(worn) ~= unwanted then pieces[#pieces + 1] = worn end
    end
    change(player, { model = skin.model, pieces = pieces })
end, { help = 'Take a piece off: /takeoff <piece>' })

Command.Register('tryon', function(player, args)
    if not player then return end
    local wanted = piece(args[1])
    if not wanted then
        player:PreviewSkin(nil)
        return
    end
    local skin = with_piece(player, wanted)
    local at = player:GetPosition()
    if not skin or not at then return end
    player:PreviewSkin(skin, Vector3(at.x + TRY_ON_SIDE, at.y, at.z), FACING_BACK)
        :Then(function(result) report(player, result) end, function() end)
end, { help = 'Try a piece on beside you: /tryon <piece>; /tryon alone takes it away' })

Command.Register('plain', function(player)
    if not player then return end
    changed[player.Id] = Timer.Now()
    player:ClearSkin()
end, { help = "Back to the game's own character" })

Player.OnLeft(function(player)
    changed[player.Id] = nil
end)
