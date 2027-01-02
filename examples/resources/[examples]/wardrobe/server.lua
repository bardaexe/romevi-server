-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- A clothing menu by chat commands that hardcodes nothing: every category, piece and outfit
-- comes from the server's wardrobe lists (Wardrobe). Each player works on a draft, shown as a
-- preview person beside them, until they save it.
--
-- /model <name>             start a draft of a ped model, in its first outfit
-- /outfit <n>               start the draft again from the model's outfit n
-- /categories [page]        the model's categories: number, name (or hash), group, count
-- /next <category>          the next piece of a category, shown on the preview
-- /prev <category>          the piece before
-- /pick <category> <index>  piece number <index> of a category
-- /none <category>          no piece of the category
-- /colour <category> <index> the category's piece in its colour number <index> (0: its normal one)
-- /save                     become the draft (a new person of your own waits 8 seconds)
-- /cancel                   the preview goes; the draft is dropped
-- /plain                    back to the game's own character; the kept skin goes
--
-- A category is its number in /categories, its name (hair, tshirts) or its hash (0x...).

-- Two new persons of a player are at least this far apart in their game.
local BETWEEN_CHANGES_MS = 8000
-- Where the preview person stands: this far to the player's side, facing them.
local PREVIEW_SIDE = 1.5
local FACING_BACK = 180
-- How many categories /categories shows at a time.
local PAGE_ROWS = 8

-- Each player's draft skin, the piece index they are at in each category, and the time of
-- their last change (Timer.Now()).
local drafts, indexes, changed = {}, {}, {}

local function say(player, text, ...) player:Notify(text:format(...)) end

local function hex(hash) return ('0x%08X'):format(hash) end

local function label(category) return category.name or hex(category.category) end

-- Says what of a result the player should know: a person not made, the pieces not put on.
local function report(player, result)
    if not result.made then
        if not result.replaced then say(player, 'Your game could not make that person') end
        return
    end
    if #result.missing > 0 then
        local refused = {}
        for _, hash in ipairs(result.missing) do refused[#refused + 1] = hex(hash) end
        say(player, 'Not put on: %s', table.concat(refused, ', '))
    end
end

-- Shows `player` their draft beside them.
local function show(player)
    local draft, at = drafts[player.Id], player:GetPosition()
    if not draft or not at then return end
    player:PreviewSkin(draft, Vector3(at.x + PREVIEW_SIDE, at.y, at.z), FACING_BACK)
        :Then(function(result) report(player, result) end, function() end)
end

-- A new draft: `model` in its outfit `number`, or the model alone when it has none.
local function start(player, model, number)
    local outfit = Wardrobe.GetOutfits(model)[number]
    drafts[player.Id] = {
        model = model,
        pieces = outfit and outfit.pieces or {},
        variants = outfit and outfit.variants or {},
    }
    indexes[player.Id] = {}
    show(player)
end

-- The player's draft, or nil (said) when they have none.
local function draft_of(player)
    local draft = drafts[player.Id]
    if not draft then
        local skin = player:GetSkin()
        if not skin then
            say(player, 'Start a draft first: /model <name>')
            return nil
        end
        draft = { model = skin.model, pieces = skin.pieces or {}, variants = skin.variants or {} }
        drafts[player.Id], indexes[player.Id] = draft, {}
    end
    return draft
end

-- The category the player named, of the draft's model, or nil (said).
local function category_of(player, draft, text)
    if not text then return nil end
    local categories = Wardrobe.GetCategories(draft.model)
    local number = tonumber(text)
    local wanted = number or Hash.Of(text)
    for row, category in ipairs(categories) do
        if row == number or category.category == wanted then return category end
    end
    say(player, 'This model has no category %s: /categories', text)
end

-- The draft without its piece of `category` (all of them kept where a person wears several),
-- and with `picked`, when given. The pieces kept keep their colours.
local function with(draft, category, picked)
    local pieces, variants = {}, {}
    for _, piece in ipairs(draft.pieces) do
        if category.several or Wardrobe.GetCategory(piece) ~= category.category then
            pieces[#pieces + 1] = piece
            variants[piece] = draft.variants[piece]
        end
    end
    if picked then pieces[#pieces + 1] = picked end
    return { model = draft.model, pieces = pieces, variants = variants }
end

-- The draft's piece of `category` (its last, where a person wears several), or nil.
local function piece_of(draft, category)
    local found
    for _, piece in ipairs(draft.pieces) do
        if Wardrobe.GetCategory(piece) == category.category then found = piece end
    end
    return found
end

-- Puts piece number `index` of `category` on the draft (0: none), and shows it.
local function choose(player, draft, category, index)
    local pieces = Wardrobe.GetPieces(draft.model, category.category)
    index = index % (#pieces + 1)
    indexes[player.Id][category.category] = index
    drafts[player.Id] = with(draft, category, pieces[index])
    say(player, '%s: %d of %d%s', label(category), index, #pieces, index == 0 and ' (none)' or '')
    show(player)
end

local function step(by)
    return function(player, args)
        local draft = player and draft_of(player)
        local category = draft and category_of(player, draft, args[1])
        if not category then return end
        choose(player, draft, category, (indexes[player.Id][category.category] or 0) + by)
    end
end

Command.Register('model', function(player, args)
    if not player or not args[1] then return end
    start(player, args[1], 1)
end, { help = 'Start a draft of a ped model: /model <name>' })

Command.Register('outfit', function(player, args)
    local draft = player and draft_of(player)
    local number = tonumber(args[1] or '')
    if not draft or not number then return end
    local count = #Wardrobe.GetOutfits(draft.model)
    if number < 1 or number > count then
        say(player, 'This model has %d outfits', count)
        return
    end
    start(player, draft.model, number)
end, { help = "Start again from one of the model's outfits: /outfit <n>" })

Command.Register('categories', function(player, args)
    local draft = player and draft_of(player)
    if not draft then return end
    local categories = Wardrobe.GetCategories(draft.model)
    local page = math.max(1, tonumber(args[1] or '') or 1)
    local first = (page - 1) * PAGE_ROWS + 1
    local rows = {}
    for row = first, math.min(first + PAGE_ROWS - 1, #categories) do
        local category = categories[row]
        rows[#rows + 1] = ('%d %s (%s, %d)'):format(row, label(category), category.group, category.count)
    end
    say(player, 'Page %d of %d: %s', page, math.ceil(#categories / PAGE_ROWS),
        #rows > 0 and table.concat(rows, '; ') or 'nothing')
end, { help = "The model's categories: /categories [page]" })

Command.Register('next', step(1), { help = 'The next piece of a category: /next <category>' })
Command.Register('prev', step(-1), { help = 'The piece before: /prev <category>' })

Command.Register('pick', function(player, args)
    local draft = player and draft_of(player)
    local category = draft and category_of(player, draft, args[1])
    local index = tonumber(args[2] or '')
    if not category or not index then return end
    choose(player, draft, category, index)
end, { help = 'Piece number <index> of a category: /pick <category> <index>' })

Command.Register('none', function(player, args)
    local draft = player and draft_of(player)
    local category = draft and category_of(player, draft, args[1])
    if not category then return end
    choose(player, draft, category, 0)
end, { help = 'No piece of a category: /none <category>' })

Command.Register('colour', function(player, args)
    local draft = player and draft_of(player)
    local category = draft and category_of(player, draft, args[1])
    local index = tonumber(args[2] or '')
    if not category or not index then return end
    local piece = piece_of(draft, category)
    if not piece then
        say(player, 'The draft has no piece of %s', label(category))
        return
    end
    local colours = Wardrobe.GetVariants(draft.model, piece)
    if #colours == 0 then
        say(player, '%s: %s has its normal colour only', label(category), hex(piece))
        return
    end
    index = index % (#colours + 1)
    draft.variants[piece] = colours[index]
    say(player, '%s: colour %d of %d%s', label(category), index, #colours, index == 0 and ' (normal)' or '')
    show(player)
end, { help = "The category's piece in another colour: /colour <category> <index>" })

Command.Register('save', function(player)
    local draft = player and draft_of(player)
    if not draft then return end
    -- Clothes of the same model and height change on the player at once; a new person waits.
    local current = player:GetSkin()
    local new_person = not current or current.model ~= draft.model or current.height ~= draft.height
    local last = changed[player.Id]
    if new_person and last and Timer.Now() - last < BETWEEN_CHANGES_MS then
        say(player, 'Wait %d more seconds', math.ceil((BETWEEN_CHANGES_MS - (Timer.Now() - last)) / 1000))
        return
    end
    if new_person then
        changed[player.Id] = Timer.Now()
    end
    player:SetSkin(draft):Then(function(result) report(player, result) end, function(why)
        print(('wardrobe: no skin for %s (%s)'):format(player.Name, why))
    end)
end, { help = 'Become the draft' })

Command.Register('cancel', function(player)
    if not player then return end
    drafts[player.Id], indexes[player.Id] = nil, nil
    player:PreviewSkin(nil)
end, { help = 'Drop the draft and its preview' })

Command.Register('plain', function(player)
    if not player then return end
    drafts[player.Id], indexes[player.Id] = nil, nil
    changed[player.Id] = Timer.Now()
    player:PreviewSkin(nil)
    player:ClearSkin()
end, { help = "Back to the game's own character" })

Player.OnLeft(function(player)
    drafts[player.Id], indexes[player.Id], changed[player.Id] = nil, nil, nil
end)
