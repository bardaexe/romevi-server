-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The emotes this resource offers: the game's own dictionary and clip names. A gesture plays
-- beside what the player does (`aiFlags = 1`: the legs keep moving); a pose loops until
-- `/e stop` or another emote.
local SECONDARY = 1
local GESTURES = 'gameplay@gestures@amb@male@neutral@standing'
local COMMON = 'gameplay@gestures@common@gender@silent'
local EMOTES = {
    wave = { GESTURES, 'neut_neutr_greet_fronthigh_r_001', { aiFlags = SECONDARY } },
    point = { GESTURES, 'neut_pos_point_frontmid_r_003', { aiFlags = SECONDARY } },
    shrug = { GESTURES, 'neut_neutr_shrug_frontlow_lr_002', { aiFlags = SECONDARY } },
    cheer = { GESTURES, 'mnu_pos_cheer_fronthigh_lr_001', { aiFlags = SECONDARY } },
    thumbsup = { COMMON, 'pos_thumbup_frontmid_r_001', { aiFlags = SECONDARY } },
    bow = { COMMON, 'polite_bow_sidelow_r_001', { aiFlags = SECONDARY } },
    crossarms = { 'ambient@scenarios@stand@armscrossed@male_a@average@base', 'base', { loop = true } },
    lean = { 'ambient@scenarios@lean@wall@back@male_a@average@base', 'base', { loop = true } },
    sit = { 'ambient@scenarios@sit@ground@male_a@average@base', 'base', { loop = true } },
    dance = { 'ambient@scenarios@stand@dance@techno@med@male_a@average@base', 'base', { loop = true } },
    handsup = { 'gameplay@locomotion@male_type@arrest@handsup@unarmed@normal', 'loop', { loop = true } },
}

-- The items: a clip played for `duration` milliseconds (the time this resource gives it), then
-- what the item does. The game has no clip for putting armour on: picking it up stands in.
local HEAL = 50
local ITEMS = {
    medkit = {
        clip = { 'ambient@iteminteraction@medkit@male@combat', 'combat_rh' },
        duration = 3000,
        use = function(player) player:SetHealth(player:GetHealth() + HEAL) end,
    },
    pills = {
        clip = { 'ambient@iteminteraction@take@pills@male@quick@rh', 'take_pills_generic_rh_discard_quick' },
        duration = 3000,
        use = function(player) player:SetHealth(player:GetHealth() + HEAL / 2) end,
    },
    adrenaline = {
        clip = { 'ambient@iteminteraction@inject@adrenaline@male@quick@rh', 'quick_stimulant_inject' },
        duration = 5000,
        use = function(player) player:SetHealth(player:GetHealth() + HEAL * 2) end,
    },
    armour = {
        clip = { 'gameplay@interaction_prop@pickup@eqp_body_armor@default@stand@rh@mid', 'lf_enter' },
        duration = 1000,
        use = function(player) player:SetArmour(100) end,
    },
}

-- Each player's item in use: a new emote, a death or leaving cancels it.
local using = {}

local function names(list)
    local found = {}
    for name in pairs(list) do found[#found + 1] = name end
    table.sort(found)
    return table.concat(found, ', ')
end

Command.Register('e', function(player, args)
    if not player then return 'Players only' end
    using[player] = nil
    if args[1] == 'stop' then
        player:StopAnimation()
        return nil
    end
    local emote = EMOTES[args[1] or '']
    if not emote then return 'Emotes: ' .. names(EMOTES) .. ', stop' end
    local ok, why = player:PlayAnimation(emote[1], emote[2], emote[3])
    if not ok then return 'Not now: ' .. why end
end)

Command.Register('use', function(player, args)
    if not player then return 'Players only' end
    local item = ITEMS[args[1] or '']
    if not item then return 'Items: ' .. names(ITEMS) end
    local ok, why = player:PlayAnimation(item.clip[1], item.clip[2], { duration = item.duration })
    if not ok then return 'Not now: ' .. why end
    local use = {}
    using[player] = use
    Thread.Wait(item.duration)
    -- Only if it was not cancelled meanwhile; a player who left answers 'gone' and nothing happens.
    if using[player] == use and not player:IsDead() then
        using[player] = nil
        item.use(player)
    end
end)

Player.OnDied(function(player) using[player] = nil end)
Player.OnLeft(function(player) using[player] = nil end)
