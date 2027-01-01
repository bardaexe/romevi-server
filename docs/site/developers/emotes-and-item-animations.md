---
title: Emotes and item animations
description: Ready clips of the game's own for emotes, poses to hold, healing, armour and adrenaline, how to play them with player:PlayAnimation, and the flags and blends that matter.
audience: developers
order: 16
section: The shared world
---

# Emotes and item animations

The game has no list of emotes: every clip is a **clip** in a **dictionary**, both named by the
game. This page lists clips found for the usual emotes and item uses, and shows how to play them
with [`player:PlayAnimation`](ref:method/Player:PlayAnimation) (a ped plays the same with
[`ped:PlayAnimation`](ref:method/Ped:PlayAnimation)). [The catalog's animations](/catalog/animations) list every
dictionary and clip of the game, searchable by name.

Every name below is the game's own, read from its files: each dictionary is in the game's
archives, and each clip is in that dictionary. They are **not tried in the game yet**: a clip may
look different from what its name says.

## Playing a clip

```lua
Command.Register('wave', function(player)
    if not player then return end
    player:PlayAnimation('gameplay@gestures@amb@male@neutral@standing',
        'neut_neutr_greet_fronthigh_r_001', { aiFlags = 1 })
end)
```

The options that matter most:

| Option | What it does |
| --- | --- |
| `loop = true` | Repeats the clip until it is stopped: for poses held for a while. The game's own flag for it is 1. |
| `flags = 2` | Holds the clip's last frame when it ends. |
| `aiFlags = 1` | Plays the clip beside what the player does, so the legs keep walking: for gestures. The game calls it a secondary task. |
| `ikFlags = 0x8000` | The game's upper-body flag. The game's own scripts give it with `aiFlags = 1` to keep a gesture to the upper body. |
| `duration` | How long it plays, in milliseconds; the clip's own length if left out. |
| `blendInDuration`, `blendOutDuration` | How long the clip takes to blend in, and to blend out when it ends, in milliseconds: 125 each if left out, which is what the game's own scripts use most. 0 starts or ends it at once; 250 to 500 is softer. |
| `filter` | A bone filter that keeps the clip to some of the body's bones, such as the upper body while the legs walk: its name or its 32-bit hash. All bones if left out. **Not yet seen in the game:** that the game applies a filter here, and which filter names it has, still need checking, so no name is known to work yet. Without `filter` the clip plays exactly as before. |

The flags are the game's own and passed as they are; nothing translates another game's. Every flag
has a list: [`flags`](/natives/values/anim-flags), [`aiFlags`](/natives/values/anim-ai-flags) and
[`ikFlags`](/natives/values/anim-ik-flags). Join several with `|`.

## Gestures

One-shot clips meant for the upper body: play them with `aiFlags = 1`.

`gameplay@gestures@amb@male@neutral@standing`:

| Emote | Clip |
| --- | --- |
| Wave | `neut_neutr_greet_fronthigh_r_001` |
| Wave, short | `neut_greet_frontmid_r_001` |
| Wave, high | `neut_greet_fronthigh_r_001` |
| Come here | `neut_neutr_wavein_frontmid_r_001` |
| Point | `neut_pos_point_frontmid_r_003` |
| Point behind | `neut_neutr_pointback_sidehigh_r_001` |
| Point down | `mnu_ang_pointdown_frontlow_r_001` |
| Point at self | `mnu_con_pointself_frontmid_r_001` |
| Shrug | `neut_neutr_shrug_frontlow_lr_002` |
| Stop | `neut_firm_stop_frontmid_r_001` |
| Calm down | `neut_neutr_calmdown_frontmid_lr_001` |
| Dismiss | `neut_neg_dismiss_frontmid_r_002` |
| Cheer | `mnu_pos_cheer_fronthigh_lr_001` |
| Sigh | `neut_relieved_sigh_001` |

`gameplay@gestures@amb@female@neutral@standing`:

| Emote | Clip |
| --- | --- |
| Wave | `neut_neu_greet_fronthigh_r_001` |
| Point | `fnu_pos_point_frontmid_r_001` |
| Shrug | `fnu_con_shrug_sidemid_lr_001` |
| Stop | `fnu_firm_stop_frontmid_r_001` |

`gameplay@gestures@common@gender@silent`:

| Emote | Clip |
| --- | --- |
| Thumbs up | `pos_thumbup_frontmid_r_001` |
| Wave from far | `greet_far_fronthigh_r_001` |
| Bow | `polite_bow_sidelow_r_001` |
| Cheer | `m_pos_cheer_frontmid_lr_001` |
| Open arms | `mnu_frustr_openarms_sidemid_lr_002` |
| Shush | `j_neutr_indexshush_frontmid_r_001` |

`gameplay@gestures@common` (head and torso):

| Emote | Clip |
| --- | --- |
| Nod | `neutral_nod_001` |
| Shake head | `negative_headshake_002` |
| Bow | `polite_bow_001` |
| Laugh | `positive_laugh_001` |

Clapping, the two kinds the game has:

| Emote | Dictionary | Clip |
| --- | --- | --- |
| Mocking clap | `gameplay@gestures@amb@male@street@shover@standing` | `shov_neutr_mock_claphands_frontmid_lr_001` |
| Laughing clap | `gameplay@gestures@amb@male@street@standing` | `st_hap_laughclap_frontmid_lr_b_001` |

Most gesture dictionaries have siblings for other poses with the same clip names: `@sitting`,
`@lt` and `@rt` (turned left or right) and `@in_vehicle` in place of `@standing`. Pick the
dictionary by what the player is doing.

## Poses to hold

The game's own poses (standing, leaning, sitting, dancing) share one scheme. For a pose `P` and a
body `male_a` or `female_a`:

| Part | Dictionary | Clips | Play it |
| --- | --- | --- | --- |
| The pose | `ambient@scenarios@P@body@average@base` | `base` | `loop = true` |
| Getting into it | `ambient@scenarios@P@body@average@stand_enter` | `enter_front_lf`, `enter_front_rf`, `enter_back_lf`, `enter_back_rf` | once |
| Leaving it | `ambient@scenarios@P@body@average@stand_exit` | `exit_front` | once |
| Variations to mix in | `ambient@scenarios@P@body@average@idles@idle_lo`, `...@idles@idle_med` | `idle_a` to `idle_c`, `idle_d` to `idle_f` | once |

The poses (`P`), each with a `female_a` set too unless it says otherwise:

| Pose | `P` |
| --- | --- |
| Cross arms | `stand@armscrossed` |
| Idle | `stand@generic` |
| Wait | `stand@wait` |
| Cheer | `stand@cheer` |
| Guard (`male_a` only) | `stand@guard@unarmed` |
| Police guard | `stand@police@guard` |
| Out of breath | `stand@exhausted` |
| Stretch arms (`male_a` only) | `stand@stretch@arms` |
| Smoke | `stand@smoke` |
| Phone | `stand@cellphone` |
| Drink | `stand@drink` |
| Dance: techno, rock, hip hop, latin | `stand@dance@techno@med`, `stand@dance@rock@med`, `stand@dance@hiphop@med`, `stand@dance@latin@med` |
| Lean on a wall | `lean@wall@back` |
| Lean and smoke | `lean@wall@back@smoke` |
| Lean with phone | `lean@wall@back@cellphone` |
| Sit on the ground | `sit@ground` |
| Sit and smoke | `sit@ground@smoke` |
| Sit with phone | `sit@ground@cellphone` |
| Meditate | `sit@ground@meditate` |
| Yoga | `sit@ground@yoga` |
| Squat | `squat@ground` |
| Push-ups (`male_a` only) | `kneel@pushups@ground` |
| Sit-ups | `lying@ground@situps` |

So the arms-crossed pose of a male body is `ambient@scenarios@stand@armscrossed@male_a@average@base`,
clip `base`. The smoking, phone and drinking poses enter and leave with a prop in the hand
(`stand_enter_withprop`, `stand_exit_withprop`): without one, play the pose alone.

Two more poses outside the scheme:

| Pose | Dictionary | Clips |
| --- | --- | --- |
| Hands up | `gameplay@locomotion@male_type@arrest@handsup@unarmed@normal` (and `female_type`) | `intro`, `loop`, `outro` |
| Surrender | `gameplay@interaction_ped@surrender@idle` | `idle` |

A simple emote plays only the pose. A polished one plays the way in, then the pose, then the way
out. The way in and out have no set length here: give each a `duration` that suits it, and start
the next part when it ends.

```lua
local SIT = 'ambient@scenarios@sit@ground@male_a@average@'

Command.Register('sit', function(player)
    if not player then return end
    player:PlayAnimation(SIT .. 'stand_enter', 'enter_back_lf', { duration = 6000, blendOutDuration = 0 })
    Thread.Wait(6000)
    player:PlayAnimation(SIT .. 'base', 'base', { loop = true, blendInDuration = 0 })
end)

Command.Register('getup', function(player)
    if not player or not player:IsPlayingAnimation(SIT .. 'base') then return end
    player:PlayAnimation(SIT .. 'stand_exit', 'exit_front', { duration = 4500 })
end)
```

## Item use

The game plays its item clips itself, so no script of the game's names them; these are found by
their dictionaries' names. Each comes in sets by what the hand holds, with suffixes such as
`_crouch`, `_crouch_knee`, `_swim` and `_rifle`. A clip whose name ends in `_kit` or `_pills`
moves the prop, not the person: do not play it on a player.

| Use | Dictionary | Clip |
| --- | --- | --- |
| Medkit | `ambient@iteminteraction@medkit@male@combat` | `combat_rh` (right hand), `combat_lh`, `combat_2h`, `combat_rifle` |
| Medical bag | `gameplay@interaction_prop@inventory@med_kit@open@rh@pocket` | `action`, `action_firstaid` |
| Pills, quick | `ambient@iteminteraction@take@pills@male@quick@rh` | `take_pills_generic_rh_discard_quick` |
| Pills, slow | `ambient@iteminteraction@take@pills@male@slow@rh` | `take_pills_generic_rh_discard_slow` |
| Smelling salts | `ambient@iteminteraction@take@smellingsalts@male@rh@1h` | `take_smellingsalts_1h` |
| Energy gel | `ambient@iteminteraction@take@energygel@male@rh@1h` | `take_energygel_quick` |
| Eat, one bite | `ambient@iteminteraction@eat@generic@male@rh` | `eat_generic_rh` |
| Drink a can | `ambient@iteminteraction@drink@can@righthand@male` | `intro_1h`, `drink_sip`, `chug_c_toss` |
| Drink water | `ambient@iteminteraction@drink@waterbottle@righthand@male` | `intro_short`, `drink_a` |
| Adrenaline injection | `ambient@iteminteraction@inject@adrenaline@male@quick@rh` | `quick_stimulant_inject`, `quick_stimulant_inject_crouch`, `quick_stimulant_inject_swim` |
| Adrenaline, holding a rifle | `ambient@iteminteraction@inject@adrenaline@male@quick@rifle` | `quick_stimulant_inject_rifle` |
| Take armour off | `gameplay@interaction_prop@inventory@armour@torso` | `torso_off` |
| Pick armour up | `gameplay@interaction_prop@pickup@eqp_body_armor@default@stand@rh@mid` | `lf_enter`, `rf_enter` |

Left-hand twins exist for most (`@lh`, `lefthand`, `_lhand`). The clips play empty-handed: the
item itself is not in the hand.

The pattern: play the clip for a `duration`, wait as long, and then heal or give armour, unless
something cancelled it meanwhile. A player who left answers `false, 'gone'` and nothing happens;
check that the player is not dead, and that no other emote replaced the item's.

```lua
local using = {}

Command.Register('medkit', function(player)
    if not player then return end
    local ok = player:PlayAnimation('ambient@iteminteraction@medkit@male@combat', 'combat_rh',
        { duration = 3000 })
    if not ok then return end
    local use = {}
    using[player] = use
    Thread.Wait(3000)
    if using[player] == use and not player:IsDead() then
        using[player] = nil
        player:SetHealth(player:GetHealth() + 50)
    end
end)

Player.OnDied(function(player) using[player] = nil end)
```

## What the game does not have

- **Putting armour on.** No clip of the game's is named for it. Play the pickup reach
  (`lf_enter` above), or `torso_off` backwards: `{ rate = -1, startPhase = 1 }`.
- **A salute.** No dictionary or clip of the game's has one. A server that wants one streams its
  own clip dictionary (see [Custom assets](custom-assets.md)).

## The example resource

The package's example resources include `emotes`: `/e <name>` plays a gesture or a pose, `/e stop`
ends it, and `/use medkit`, `/use pills`, `/use adrenaline` and `/use armour` play the item's clip
and then heal or give armour.
