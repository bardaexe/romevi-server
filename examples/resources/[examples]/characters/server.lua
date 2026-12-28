-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- /characters        show the switcher, as its key does
-- /jail <id>         lock a character, or open it again

-- The characters: the skins are the game's own people, in the first outfit it has for each.
local CHARACTERS = {
    { id = 'maya', name = 'Maya', line = 'Waffles, day and night', model = 's_f_x_aa_hankswafflesstaff_00' },
    { id = 'leo', name = 'Leo', line = 'Security', model = 's_m_x_aa_securityguard_00' },
    { id = 'sam', name = 'Sam', line = 'Police dispatch', model = 's_m_x_vc_policedispatch_00' },
}

-- The skin of a character by its id.
local skins = {}
for _, character in ipairs(CHARACTERS) do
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
        CharacterSwitcher.Add(player, {
            id = character.id,
            name = character.name,
            line = character.line,
            skin = skins[character.id],
        })
    end
end)

CharacterSwitcher.OnChosen(function(player, id)
    player:SetSkin(skins[id]):Then(function(result)
        if result.made then CharacterSwitcher.SetCurrent(player, id) end
    end, function() end)
end)

Command.Register('characters', function(player)
    local opened, why = CharacterSwitcher.Open(player)
    if not opened then player:Notify('The switcher did not open: ' .. why) end
end, { help = 'Switch to another character' })

Command.Register('jail', function(player, args)
    local character = CharacterSwitcher.Get(player, args[1] or 'leo')
    if not character then return player:Notify('There is no such character') end
    CharacterSwitcher.Change(player, character.id, { locked = not character.locked and 'In prison' })
end, { help = 'Lock a character, or open it again: /jail <id>' })
