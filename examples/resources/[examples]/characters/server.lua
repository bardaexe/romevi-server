-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- /characters        show the switcher, as its key does
-- /jail <id>         lock a character, or open it again
-- /names             the name, the line and the count beside the portraits, on or off
-- /slots <number>    how many portraits at once; without a number, as many as there is room for

-- The characters: the skins are the game's own people, in the first outfit it has for each.
local CHARACTERS = {
    { id = 'maya', name = 'Maya', line = 'Waffles, day and night', model = 's_f_x_aa_hankswafflesstaff_00' },
    { id = 'leo', name = 'Leo', line = 'Security', model = 's_m_x_aa_securityguard_00' },
    { id = 'sam', name = 'Sam', line = 'Police dispatch', model = 's_m_x_vc_policedispatch_00' },
}

-- The skin and the name of a character by its id.
local skins, names = {}, {}
for _, character in ipairs(CHARACTERS) do
    names[character.id] = character.name
    local outfit = Wardrobe.GetOutfits(character.model)[1]
    skins[character.id] = {
        model = character.model,
        pieces = outfit and outfit.pieces,
        variants = outfit and outfit.variants,
    }
end

-- A player's characters are kept until they leave: offered once, as they join.
Player.OnJoining(function(player)
    for _, character in ipairs(CHARACTERS) do
        player.CharacterSwitcher:Add({
            id = character.id,
            name = character.name,
            line = character.line,
            skin = skins[character.id],
        })
    end
end)

CharacterSwitcher.OnChosen(function(player, id)
    player:SetSkin(skins[id]):Then(function(result)
        if not result.made then return end
        player.CharacterSwitcher:SetCurrent(id)
        -- The phone shows the character's portrait by itself; the name is ours to say.
        player.Phone:SetOwner({ name = names[id] })
    end, function() end)
end)

Command.Register('characters', function(player)
    local opened, why = player.CharacterSwitcher:Open()
    if not opened then player:Notify('The switcher did not open: ' .. why) end
end, { help = 'Switch to another character' })

Command.Register('names', function(player)
    local on = not player.CharacterSwitcher:GetOptions().name
    player.CharacterSwitcher:SetOptions({ name = on, line = on, counter = on })
end, { help = 'Show who is highlighted, or only the portraits' })

Command.Register('slots', function(player, args)
    local slots = math.tointeger(tonumber(args[1]))
    if slots and slots < 1 then slots = nil end
    player.CharacterSwitcher:SetOptions({ slots = slots or false })
end, { help = 'How many portraits at once: /slots <number>' })

Command.Register('jail', function(player, args)
    local character = player.CharacterSwitcher:Get(args[1] or 'leo')
    if not character then return player:Notify('There is no such character') end
    player.CharacterSwitcher:Change(character.id, { locked = not character.locked and 'In prison' })
end, { help = 'Lock a character, or open it again: /jail <id>' })
