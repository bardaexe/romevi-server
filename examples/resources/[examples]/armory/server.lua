-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The base weapon every game holds and fires.
local SERVICE_PISTOL = 'WEAPONSPEC_PISTOL_SERVICE_DEFAULT'

Weapon.Define('heavy_pistol', {
    base = SERVICE_PISTOL,
    label = 'Heavy pistol',
    damage = 40,
})

Weapon.Define('marksman_pistol', {
    base = SERVICE_PISTOL,
    label = 'Marksman pistol',
    range = 40,
    headshot = 4,
})

Command.Register('armory', function(player, args)
    if not player then return 'Players only' end
    local weapon = Weapon.Get(args[1] or '')
    if not weapon then
        local names = {}
        for _, each in ipairs(Weapon.All()) do names[#names + 1] = each.Name end
        return 'Pick one: ' .. table.concat(names, ', ')
    end
    local ok, why = player:GiveWeapon(weapon)
    if not ok then return 'Not now: ' .. why end
    return 'You hold the ' .. weapon.Label
end)
