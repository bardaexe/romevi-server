# ROME VI server and framework: notices and credits

Copyright (c) 2026 ROME VI and the ROME VI contributors.

ROME VI (Runtime Online Modding Engine VI) is not affiliated with, approved or endorsed by the
publisher of the game it works with. All game names and marks belong to their owners.

This file is shipped inside every package made from this repository (the server, and the
framework in the game client's package).

## License of this component

The root `LICENSE` file is the map: the main license (the ROME VI Source-Available License
1.0), then the paths under the GNU General Public License, then other licenses. Each source
file names its license in its first lines. The complete source of the GPL paths of every
published build is in this repository at the tag of that build; the ROME VI portal's Licenses
page (https://portal.romevi.net/licenses) says where. The table repeats the map for readers of
a shipped package:

| Path | License |
|---|---|
| Everything not listed below | `LicenseRef-ROMEVI-1.0` (`LICENSES/ROMEVI-1.0.md`) |
| `crates/romevi-prompts/`, `crates/romevi-game/src/callhook.rs`, `crates/romevi-game/src/prompts.rs`, `crates/romevi-client/src/prompts/`, `crates/romevi-game/src/ui/`, `crates/romevi-game/src/phone/`, `crates/romevi-game/src/phone_model.rs`, `crates/romevi-client/src/gameui/mod.rs`, `crates/romevi-game/src/guards/`, `crates/romevi-game/src/clock/`, `crates/romevi-game/src/outfit/`, `crates/romevi-client/src/game/dress.rs`, `crates/romevi-game/src/pose/`, `crates/romevi-game/src/wasted_screen.rs`, `crates/romevi-game/src/wasted_screen/`, `crates/romevi-game/src/vehicle_input/`, `crates/romevi-game/src/camera/`, `crates/romevi-game/src/money/`, `crates/romevi-client/src/voice/speech/`, `crates/romevi-game/src/roll/`, `crates/romevi-client/src/world/roll/`, `crates/romevi-game/src/texture_store/tile/` | `GPL-3.0-or-later` (`LICENSES/GPL-3.0-or-later.txt`, with `ADDITIONAL-TERMS.md`) |
| `examples/`, `templates/`, `tools/vscode/`, `crates/romevi-abi/`, `crates/romevi-guard-api/`, `docs/api/`, the script API definitions (`*.api.toml`, `*.examples.toml`, `crates/romevi-script/src/api/*.lua`), `crates/romevi-natives/data/natives/examples/`, `crates/romevi-pluto/pluto/` (Pluto and Soup, vendored unmodified, with their own license files; ROME VI's patches to them are in `crates/romevi-pluto/patches/` and are applied when building) | `MIT` (`LICENSES/MIT.txt`) |
| `crates/romevi-natives/data/natives.tsv`, `docs/natives/` | `CC-BY-4.0` (`LICENSES/CC-BY-4.0.txt`) |

In the programs built from this repository: `romevi-server` and `romevi-lua.dll` hold no GPL
code; `romevi-client.dll` (the framework) holds the GPL key-prompt code, the game's own UI for server
resources, the game's own phone for server resources, the game's crash guards, the shared
clock's hooks, the dressing of peds, the body pose code, the cars' control component, the
Wasted screen's hook, the title's script camera ready byte, the player's own money in the game, the voice's speech chain, the combat roll and the texture stores' tiling listed above.

## ROME VI contributors

See the commit history.

## Code from other projects

ROME VI is built on the work of these people and projects; thank you all. Each file taken or
ported from another project names its source in its first lines.

| Project and authors | Version or commit | What is used, and where | License |
|---|---|---|---|
| **AutumnSoftwares** | the first 29 commits of this repository, 5 to 7 December 2026, when the crates were named `darner-*` | Wrote the first version of the ROME VI server: the server, the session protocol, the script runtime and the voice crate. ROME VI grew from that start. Replaced in December 2026 by a clean-room rewrite from behaviour specifications (`docs/design/rewrite/`); none of it is in the current files. Builds and source published before the rewrite held it, and stay under its license for those versions | GPL-3.0-or-later (earlier versions only) |
| **VODKA** by skuza and contributors, a fork of larp, https://github.com/skuza-oss/vodka | v0.7.3 | `crates/larp-formats/src/gfx.rs`, `abc.rs`; `crates/larp-game/src/prompts.rs`, `prompts/playstation.rs`, `prompts/font.rs`, `prompts/hook.rs` → the key prompts: reading and writing the icon movie and its ActionScript classes (`crates/romevi-prompts/src/formats/`), reading its icons and drawing them as key caps (`crates/romevi-prompts/src/icons.rs`), the PlayStation symbols (`crates/romevi-prompts/src/playstation.rs`), the way the live icon classes are compiled (`crates/romevi-prompts/src/live.rs`), the glyph outlines from the host's fonts (`crates/romevi-client/src/prompts/font.rs`) and the two title hooks (`crates/romevi-game/src/prompts.rs`). Changed and extended as each file's header says | GPL-3.0-or-later |
| **VODKA** by skuza and contributors, a fork of larp, https://github.com/skuza-oss/vodka, as the ROME VI game runtime carries it, which has it from **Darner** by tyr0nsur (TrustNo1) and contributors, https://git.gtahub.st/TrustNo1/Darner | VODKA 0.5.5 (commit `8c65543`) | `crates/larp-hle/src/mouselook.rs` → which bytes and screens of the game say that a menu, a pause, a shop or the weapon wheel is open (`crates/romevi-game/src/ui/open_screens.rs`). Changed as the file's header says | GPL-3.0-or-later |
| **larp** and its contributors (the CNF build, https://github.com/roystonfernz21/CNF-larp-GTA-6, and upstream https://github.com/larpcity/larp), as VODKA carries it | VODKA v0.7.3 | `crates/larp-loader/src/callhook.rs` → `crates/romevi-game/src/callhook.rs`, the thunks byte for byte | GPL-3.0-or-later |
| **VODKA** by skuza and contributors, a fork of larp, https://github.com/skuza-oss/vodka, as the ROME VI game runtime carries it | VODKA 0.5.5 (commit `8c65543`) | `crates/larp-formats/src/texture.rs` → the console's texture layouts and their tiling for the texture stores: a texture's block size, where each level lies, the mip tail, the micro tile patterns and the copies from linear rows into tiled memory, for the thin 2D layouts of 4 KiB and 64 KiB blocks (`crates/romevi-game/src/texture_store/tile/`). The file follows AMD's address library (addrlib, MIT, Copyright (C) 2007-2026 Advanced Micro Devices, Inc.), whose notice it carries. Changed as the file's header says | GPL-3.0-or-later |
| **Darner** by tyr0nsur (TrustNo1) and contributors, https://git.gtahub.st/TrustNo1/Darner | as VODKA took it | `crates/darner-game/src/prompts/font.rs` and the prompt hooks, by way of VODKA → `crates/romevi-client/src/prompts/font.rs` | GPL-3.0-or-later |
| **SixM** by traidy2222, https://github.com/traidy2222/sixm | commit `ad3eeab` | `mods/sixm/src/game_notice.rs`, `game_prompt.rs`, `game_interaction.rs`, `list_menu.rs` → the game's own UI for server resources: the check of a function's first bytes, the HUD notices, the words of a button prompt and of a world interaction, and the list menu's lent labels (`crates/romevi-game/src/ui/`), and the natives' recipes for prompts, interactions and the list menu (`crates/romevi-client/src/gameui/mod.rs`). Changed and extended as each file's header says | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commit `8bb87d7` | `mods/sixm/src/code_patch.rs` → writing a jump over the game's code while every other thread is stopped and none is inside it, and rechecking the bytes (`crates/romevi-game/src/guards/patch.rs`); commit `f88ea510` (its pull request 1742) `mods/sixm/src/code_patch.rs` → a thread that refuses to be stopped while it is ending given a short wait to end before the patch is given up (`crates/romevi-game/src/guards/patch.rs`); `mods/sixm/src/crashfix.rs` → putting a guard's stub in memory of its own that outlives a reload, the exact-bytes check, and the guards of the list walk, part update, empty getter, part place, vehicle update lookup and missing movement (`crates/romevi-game/src/guards/place.rs`, `title.rs`, `sites.rs`, `code.rs`, `mod.rs`); `mods/sixm/src/native_guards.rs` and its tests → the guards of the update allocation, update record, update array, update array scan, vehicle update boundary, vehicle later consumer, vehicle motion boundary, vehicle motion consumer, vehicle part set, vehicle collision target, vehicle part physics, linked object, ground check, world unload, vehicle contact surface, contacts given back, held object, vehicle piece, missing list, model part, driver's animation, handbrake, vehicle controls, blip lookup and missing model info (`crates/romevi-game/src/guards/vehicle.rs`, `world.rs`, `update.rs`, `stub_tests.rs`); commit `b913366d` `mods/sixm/src/crashfix.rs` (`flip` and its test) → the frame flip's guard, which skips deleting a buffer's object that is already torn down (`crates/romevi-game/src/guards/world.rs`, `sites.rs`); its seat walk guard (vehicle search) is not taken; commit `7e84381` `mods/sixm/src/crashfix.rs` (`component_guard`, its bytes and its layout test) → the full component pool's guard, which gives a task no part instead of stopping the game when the pool is empty (`crates/romevi-game/src/guards/title.rs`, `sites.rs`); commit `e0d4e3d2` `mods/sixm-host/src/runtime/title_fault.rs` and its tests → the target-scan list's guard: the place, bytes and offsets of the title's fault on a list pointer that points at nothing, the exception handler's exact match of it, and the way out it takes (`crates/romevi-game/src/guards/scan_list.rs`); `mods/sixm/src/live_pause.rs` → the pause menu's and the map's pause token refused on a server (`crates/romevi-game/src/clock/pause.rs`); `mods/sixm/src/slow_time.rs` → the quick menu's, the easing's, the scripts', focus's and the camera's slow motion kept off on a server (`crates/romevi-game/src/clock/slow_time.rs`, `mod.rs`, `tests.rs`).; `mods/sixm/src/pose.rs` → other players' bodies as their games drew them: a ped's skeleton through its getter and its layout (its shape, its bones' parents, the rig's print, the pose data's slots), the local body read and its bones chosen by reach and motion, the bones the game drives learned from its own step, a stand-in's pose held over and blended, and the two entries where the pose is built, the driven bones' step and the compose (`crates/romevi-game/src/pose/skeleton.rs`, `sample.rs`, `bones.rs`, `target.rs`, `hooks.rs`, `math.rs`, `mod.rs`); commit `7a200d82` (its pull request 1810) `mods/sixm/src/pose.rs` (`Bones::saw` and its test) → a bone learned as driven given back to the animation once an animation sets it step after step (`crates/romevi-game/src/pose/bones.rs`); `mods/sixm/src/pool.rs` → the skeleton getter's check and its call under the native lock (`crates/romevi-game/src/pose/mod.rs`); `mods/sixm/src/anim.rs` → the clips a body plays read from the game's evaluation of them, and a stand-in's clip held to its player's time (`crates/romevi-game/src/pose/clips.rs`); commit `9044104` `mods/sixm/src/voice.rs` → the voice's speech chain: noise suppression and the high-pass filter before the microphone's volume (`CaptureFilter`, kept at 48 kHz), peaks rolled off instead of clipped (`boosted`), quiet speech levelled up (`VoiceLevel`), the open microphone's gate with its frames held back and its hang (`SpeechGate`), the talk key held over a page having to be pressed again (`still_the_uis`), the order of a captured frame through them, and their tests (`crates/romevi-client/src/voice/speech/filter.rs`, `level.rs`, `gate.rs`, `mod.rs`, `tests.rs`); its devices, wire formats, mixer, radio keys, settings file and sign are not taken; commit `ebc68c72` `mods/sixm/src/wasted_screen.rs` and its tests → the Wasted screen hidden while the player is dead: the render phase function's entry moved to a stub that skips the HUD's phase while a switch is set, its offset and entry bytes, and the stub's tests (`crates/romevi-game/src/wasted_screen.rs`, `wasted_screen/tests.rs`). The wire format, the server's relay and the framework's use of them are written anew in ROME VI's own code. Changed as each file's header says | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors; the traffic lights by RoxiiCz, https://git.gtahub.st/FasterMP/FasterMP | pull request 1, commit `bb9f933` | `mods/sixm/src/traffic_lights.rs` (`SET_CLOCK`, `displacement`, `clock_value`, `cell_near`, `install`, `tick`, `unload` and their tests) → the traffic lights' clock: the title's read of the game timer that sets it, checked by its bytes and pointed at a cell of our own near the game that the framework sets to the server's clock (`crates/romevi-game/src/clock/lights.rs`, `lights_tests.rs`, `lights` and `stop` in `clock/mod.rs`). Changed as each file's header says | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commits `961e3dcc` and `bcd2830b`; commit `b3d64bc3` (its pull request 1125); commit `b9c248fb` (its pull request 1597) | `mods/sixm/src/native_guards.rs` (`part_link`, `part_kind`, `part_near`, `part_body`, `rank`, `car_record`, their places, bytes and ways out, and their tests) → the guards of a vehicle part's entity, its kind, its entity nearby, its physics body, the ranked parts and a vehicle's record (`crates/romevi-game/src/guards/parts.rs`, `sites.rs`, `stub_tests.rs`); `mods/sixm/src/native_guards.rs` (`serial`, `task_link`, `record_owner`, `handle`, the owner map's places and bytes, the title's code and read-only data ranges, and their tests) → the guards of an owner's map of touching entities run one job at a time, a motion task's link to a freed object, a person's record whose owner went and an object's update whose handle went (`crates/romevi-game/src/guards/owners.rs`, `sites.rs`, `mod.rs`, `stub_tests.rs`). Its guard-hit counters are not taken. Changed as each file's header says | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, with TideOPL's guards of its pull request 945, https://github.com/traidy2222/FasterMP | commit `0f6b34fe` (its pull request 1568) | `mods/sixm/src/native_guards.rs` (`body_link`, `target`, `bone_target`, `submit`, their places, bytes and ways out, and their tests) → the guards of the body link, gone target, bone target and scene list processor (`crates/romevi-game/src/guards/reread.rs`, `sites.rs`, `stub_tests.rs`); `mods/sixm/src/crashfix.rs` (`teardown_set`, `teardown_clear`, `owner_match`, their places and bytes, and their tests) → the guards of a person's task teardown: its link set, its link clear and its listeners' owner match (`crates/romevi-game/src/guards/teardown.rs`, `sites.rs`, `stub_tests.rs`). Its guard-hit counters are not taken. Changed as each file's header says | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commit `8bb87d7` | `mods/sixm/src/carinput.rs` → reading and writing a car's control component: the title offsets of its lookup, its steering, throttle, brake and handbrake getters and its store with their entry bytes, the entity and component offsets, the controls' keys, the forced write's flag and value layout, the road and bike classification, and giving a forced write still waiting the newer value (`crates/romevi-game/src/vehicle_input/`). Changed as each file's header says | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors; the drivetrain reading by Mesyme, https://git.gtahub.st/FasterMP/FasterMP | pull request 212, commit `ad5be080` (not merged when it was read) | `mods/sixm/src/car_handling_read.rs` (`GET_C10`, `GET_C10_BYTES`, `C10_RPM`, `C10_CURRENT_GEAR`, `C10_NEXT_GEAR`, `C10_GEAR_COUNT`, `MAX_GEARS`, `Drivetrain`, `parse_drivetrain`, `drivetrain` and their tests) → a car's engine speed and gears read from its gearbox component: the title offset of the gearbox's lookup with its entry bytes, the component's offsets of the engine speed, the gear, the next gear and the gear count, the most gears believed, and the parse with its checks (`crates/romevi-game/src/vehicle_input/drivetrain.rs`, `drivetrain_tests.rs`, `sites.rs`). Its gear ratio, top engine speed and clutch, its build check and its getters for another platform's scripts are not taken; the in-game `Drivetrain.Read` is written anew in ROME VI's own code. Changed as each file's header says | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commit `97ab4c03` | `mods/sixm/src/sky_cam.rs` (`READY`, `READY_TESTS`, `tests_ready`, `ready_known`, `with_ready` and the test of the ready byte's test) → the title's ready byte its script cameras test, where the title tests it and how a test is recognised, and setting it for the length of one camera call (`crates/romevi-game/src/camera/`). Its sky camera, script camera, spectator and free camera are not taken; the spectator's camera and parked body and the server's spectators are written anew in ROME VI's own code. Changed as the file's header says | GPL-3.0-or-later |
| **GotTwoApples** by TideOPL, https://github.com/TideOPL/GotTwoApples, as FasterMP carries it | as FasterMP took it | `crates/gottwoapples-game/src/vehicle/read.rs`, `apply.rs` and `docs/research/carinput/NOTES.md`, by way of FasterMP's `mods/sixm/src/carinput.rs` → the control component's offsets, keys and forced write (`crates/romevi-game/src/vehicle_input/`) | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commit `7e580b64` | `mods/sixm/src/wallet.rs` → the player's own money in the game: the title offsets of the local inventory, the item definition, the item walk and its closure, the quantity sum, the credit, the cash, bank, stash and total getters and the HUD's money notice, with their entry bytes; the money item's and the buckets' hashes, the credit's reason, the inventory's and the cash item's offsets and the game's most per bucket; reading the wallet and the bank, setting the wallet through its first stack (a take whole or not at all, and read back) or the credit, and telling the HUD (`crates/romevi-game/src/money/`). Changed as each file's header says | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commit `439c426f` (the branch of its pull request 1064 before the merge) | `mods/sixm/src/wallet.rs` (`bank_credit`, `add_bank`) → the bank raised through the game's own bank transaction: the title offsets of the inventory's ready check, the transaction's start, the offered slots, a change made, added and given back, the commit and the free, with their entry bytes; the "no item" id, the inventory's id and storage offsets, the transaction's and the slots' layouts; the order of the calls (`crates/romevi-game/src/money/bank.rs`, `sites.rs`). Changed as each file's header says | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commit `48e6c2d6` (its main branch, after its pull request 1318) | `mods/sixm/src/bank.rs` (`remove`) and `mods/sixm/src/wallet.rs` (`each_group`, `stacks`, `bank_stacks`, `split_take`, `take`, `STACKS_PER_TAKE`) → the bank read over every stack and lowered through the game's own remove transaction: the title offset of the remove transaction with its entry bytes, the item's id offset, the item walk's group layout, a closure of ours that walks every stack, the take split over the first stacks, at most a few stacks a take, and the stacks found and taken from in one hold of the native lock (`crates/romevi-game/src/money/stacks.rs`, `take.rs`, `sites.rs`). Changed as each file's header says | GPL-3.0-or-later |
| **VISE** by letilav0, https://github.com/letilav0/VISE, as FasterMP carries it | as FasterMP took it | `core/src/cash.cpp` (`VISE::_ADD_CASH`, `VISE::_BANK_CREDIT`) and VISE's notes on the remove transaction and an item's id: the addresses, layouts and order of calls behind FasterMP's `wallet.rs` and `bank.rs` above → `crates/romevi-game/src/money/` | MIT, Copyright (c) 2026 letilav0 |
| **Kerosene** by ACDevkit and the Kerosene contributors, https://github.com/ACDevkit/Kerosene, as FasterMP carries it | as FasterMP took it | `src/wallet.cpp`: the bank transaction behind FasterMP's `bank_credit` above → `crates/romevi-game/src/money/bank.rs` | MIT, Copyright (c) 2026 ACDevkit and the Kerosene contributors |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commits `dc54648c` and `7f158665` | The combat roll. `mods/sixm/src/tumble.rs` and the parts of `mods/sixm/src/gesture_pose.rs` it uses → the roll's pose: its keys and smooth curve, a body's legs, arms, spine, chin and the bone shared by the torso and the hips found by their lengths, its level directions, and each moment's joints and whole-body turn kept on the floor (`crates/romevi-game/src/roll/keys.rs`, `limbs.rs`, `torso.rs`, `rig.rs`, `vector.rs`, `mod.rs`); `mods/sixm/src/roll.rs` and its tests → the roll's speed, way, lines looked along for walls, ground checks and the Jump given back for a refused roll (`crates/romevi-game/src/roll/glide.rs`), and the roll's frame step: the start, the glide, its stops, the actions kept from the game and the aim held (`crates/romevi-client/src/world/roll/`); `mods/sixm/src/world.rs` (`clear_between`, `first_hit`) and `mods/sixm/src/race.rs` (`ground_under`) → the line test and the ground (`crates/romevi-client/src/world/roll/game.rs`). The roll's own hooks, its skeleton correction after the compose (`mods/sixm/src/pose/whole.rs`), its key binding and console command are not taken: the pose goes to ROME VI's pose hooks as the local player's own target. Changed as each file's header says | GPL-3.0-or-later |
| **VISE** by letilav0, https://github.com/letilav0/VISE, as SixM carries it | as SixM took it | The addresses, record layouts and recipes behind the SixM files above → `crates/romevi-game/src/ui/` | MIT, Copyright (c) 2026 letilav0 |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | pull request 1535, commit `cccd15af` (not merged) | `mods/sixm/src/online/native_settings.rs` → which function of the game makes a Settings row from a setting, and the reference it takes (`crates/romevi-game/src/ui/settings_rows.rs`). No code copied; changed as the file's header says | GPL-3.0-or-later |
| **FasterMP** (SixM's new name) by traidy2222; the phone by RoxiiCz, https://github.com/traidy2222/FasterMP | pull requests 325 and 343, as merged at commit `8bb87d7` | `mods/sixm/src/game_phone.rs`, `game_home.rs`, `game_text.rs`, `game_picture.rs` → the game's own phone for server resources: the checks of the phone's functions, the home screen's tiles of ours and hidden stock tiles, the borrowed Settings and Gallery screens, our own words for the game's labels and our pictures in the game's picture store (`crates/romevi-game/src/phone/`). Changed and extended as each file's header says | GPL-3.0-or-later |
| **FasterMP** (SixM's new name) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commit `00858e16` (pull request 1243) | `mods/sixm/src/phone_model.rs` → the phone model picker behind `_GET_MOBILE_PHONE_MODEL_FOR_PED`: its offset and first bytes, and the pinned model answered for the player's own ped, found by asking the native about it (`crates/romevi-game/src/phone_model.rs`). Its script functions, console command and the copies' models are not taken: the server keeps the phone and tells every game in ROME VI's own code. Changed as the file's header says | GPL-3.0-or-later |
| **FasterMP** (SixM's new name) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commit `b13277b6` | `mods/sixm/src/game_phone.rs` (`NATIVE_APP`, `NATIVE_GO`, `NATIVE_OPEN` and the records they change) → the stock phone under a resource's page on the phone's screen: every record held back but putting the phone away, the home grid's focus naming the one stock app kept there, and its launch let through once (`crates/romevi-game/src/phone/under.rs`, its call in `events.rs`). Changed as the file's header says | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | pull request 1535, commit `cccd15af` (not merged when it was read) | `mods/sixm/src/online/native_settings.rs`, `mods/sixm/src/online/pause_tab.rs` and `mods/sixm/src/map_visibility.rs` → the game's pause menu and its Settings screen: which functions and tables make tabs, sections and rows, with their first bytes and layouts, a button row from the brightness button's constructor and a changed copy of its table, a switch and a gauge from a copy of the game's own reference, the open tab built again, a changed value known by its address, text entries of our own for hashes of our own, the walk of a page's widgets, the focus and accept events, opening a screen by its id, and the state of a page (`crates/romevi-game/src/ui/pause/`). Nothing of its pages was taken. Changed as each file's header says | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors | commit `8e352a9` (its pull request 17) | `mods/sixm/src/map_parts.rs` (`QUERY`, `QUERY_BODY`, `HIDE_CALLBACK`, `QUERY_TABLE`, `MOST`, `MOST_RADIUS`, `Shape`, `seen`, `supported`, `place_of`, `near`) → the map's own parts near a place: the title offsets of the spatial query, its body and the model hide's part callback with their entry bytes, the table and the arguments the hide passes the query, the query's shape, a callback that keeps each part, and a part's model key, transform and places (`crates/romevi-game/src/ui/map_parts.rs`). Its console command, its hides and their upkeep are not taken; the props' order, the rotation read from the transform and the in-game `MapProp` are written anew in ROME VI's own code. Changed as the file's header says | GPL-3.0-or-later |
| **VISE** by letilav0, https://github.com/letilav0/VISE, as FasterMP carries it | as FasterMP took it | The picture store's and the labels' recipes behind the FasterMP phone files above → `crates/romevi-game/src/phone/` | MIT, Copyright (c) 2026 letilav0 |
| **FasterMP** (SixM's new name) by traidy2222; the screen text by RoxiiCz, https://github.com/traidy2222/FasterMP | pull request 132, commit `8b98c837` (not merged when it was read) | Text on the screen in the game's own fonts. `mods/sixm/src/game_font.rs` → the hook on the factory of the game's archive objects with its offset and first bytes, the archive's vtable, its calls and their bytes, the file list's offsets, reading the font library's smallest uncompressed movie by its place in the archive (`crates/romevi-game/src/ui/screen_text/code.rs`, `archive.rs`), reading the movie's tags, its `DefineFont3` fonts and their shapes (`movie.rs`, `font3.rs`, `shape.rs`, `bits.rs`), drawing the glyphs into pages and the faces with the letters the monospaced face borrows (`raster.rs`, `atlas.rs`); `mods/sixm/src/screen_text.rs` → a text's lines, wrapping, alignment, kerning and letters (`layout.rs`), each resource's texts and their limits (`texts.rs`), a frame's sprites with the outline's and the shadow's copies and the budget that leaves a text out whole (`sprites.rs`), the pages in the picture store (`store.rs`), and `mods/sixm/src/game_picture.rs` (`put`) → a picture of the framework's own into the store at once (`crates/romevi-game/src/phone/picture.rs`). Its script functions, option reading, console command and its layer for another platform's text calls are not taken: the in-game `ScreenText`, its options and the drawing with the sprite native are written anew in ROME VI's own code. Changed as each file's header says | GPL-3.0-or-later |
| **VISE** by letilav0, https://github.com/letilav0/VISE, as FasterMP carries it | as FasterMP took it | `docs/ui/pictures.md` and `core/src/game_ui.cpp`: the factory that makes the game's archive objects, the archive table's calls and reading a file by its place, behind FasterMP's `game_font.rs` above → `crates/romevi-game/src/ui/screen_text/`. Ideas only: no code of VISE's | MIT, Copyright (c) 2026 letilav0 |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commit `5d596d1`, with its pull request 61 (commit `227c25f`) | `mods/sixm/src/far_grid.rs` and its test → the far grid's cell kept on the grid: the offset and the stock bytes of the function that splits a grid cell into its column and row, the eight bytes that keep the cell's low bits instead of returning early, the check that leaves another build alone, and the test that runs the function before and after (`crates/romevi-game/src/guards/far_grid.rs`, its line in `mod.rs`). Its tries per tick and its wait for a server's map are not taken. Changed as the file's header says | GPL-3.0-or-later |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commit `5d596d1` | `mods/sixm/src/stock_world.rs` (the reach box and the bounds watcher, and their tests) → the game's own rules at the edge of its world held off for a far map: the title offsets of the box thrown and fired things live in, the bounds watcher's pointer, state and setter, the code they were read from, the game's limits for places and the room around a map; the box widened and put back only while it is still ours, the watcher kept in through a guard on its setter that drops the states out and the game's own way back once; and their tests (`crates/romevi-game/src/guards/far_world.rs`, `far_world_live.rs`, `far_world_tests.rs`). Its map and collision streamers' type words, the sea's height, the world file, its guard's drop counter and its `stock` command are not taken. Changed as each file's header says | GPL-3.0-or-later |
| **VISE** by letilav0, https://github.com/letilav0/VISE (`src/plugins/vise-vfs/src/stream_hook.cpp`) | commit `6f359b376706222300a758f69dd1b8b9cd391483` | The game's raw streamer and streaming functions, their addresses, the vtable slots, the module fields, the lookup key and the archetype request's recipe → `crates/romevi-game/src/stream/`. No code: written anew in Rust; the byte patterns were read from the game's own image | MIT, Copyright (c) 2026 letilav0 |
| **vise-skate** by xdyujx, https://github.com/xdyujx/vise-skate, as SixM carries it | as SixM took it | The list menu's natives' arguments and the labels it lends → `crates/romevi-game/src/ui/list_menu.rs` | MIT, Copyright (c) 2026 xdyujx |
| **FasterMP** (formerly SixM) by traidy2222 and its contributors, https://github.com/traidy2222/FasterMP | commit `d590cac` (its main branch) | `mods/sixm/src/takeoff.rs` (`RVA_GIVE_PED_NM_MESSAGE`, `GIVE_PED_NM_MESSAGE_BYTES`, `HASH_NM_RELAX_TASK`, `NmRagdollParams` and its `relax`) and `mods/sixm/src/world.rs` (`trigger_nm_ragdoll`) → a shared ped made to go limp for a time: the title offset of the game's message to a ped's physics with its entry bytes, the relax task's hash, the message block's size, alignment and fields, and the call after the ped may ragdoll (`crates/romevi-game/src/pose/limp.rs`). Its ragdoll sync of players' bodies is not taken; the fall's steps, the server's rule and the wire are written anew in ROME VI's own code. Changed as the file's header says | GPL-3.0-or-later |
| **GotTwoApples** by TideOPL, https://github.com/TideOPL/GotTwoApples, as FasterMP carries it | as FasterMP took it | `mp/src/sync/players/track.rs` and `crates/gottwoapples-game/src/ped.rs`, by way of FasterMP's `mods/sixm/src/takeoff.rs` and `world.rs` → the ped's limp message and its call (`crates/romevi-game/src/pose/limp.rs`) | GPL-3.0-or-later |
| **Sprint Indoors & Hotel Fast Travel** by Derksniff and contributors, https://gitlab.com/Derksniff/gta6-sprint-indoors-hotel-fast-travel | 1.0.1, commit `1d099796776ebc1cddef37b61b0f158ef2929b5b` | The ids of the two ped config flags for sprinting indoors and running in shops, and checking them four times a second → `crates/romevi-client/src/game/ped_flags.rs` (the ids) and `crates/romevi-client/src/world/indoors.rs` (the check). No code: what is taken is written anew in Rust | MIT, Copyright (c) 2026 Sprint Indoors & Hotel Fast Travel contributors |
| **KeepMyHUD** by neocromicon, https://github.com/neocromicon/KeepMyHUD | v1.0.1 | The layouts of five of the HUD manager's visibility nodes (the cash, the bank, the health bar, the stamina bar and the focus bar: each node's slot and rule count, the rule that shows the element, and how many conditions it has) → `crates/romevi-game/src/hud.rs`. No code: what is taken is written anew in Rust | MIT, Copyright (c) 2026 neocromicon |
| **vicehook** (ViceHook) by Ethan Aldrich, https://github.com/0x000NULL/vicehook | the SDK as published in 2026 | The layouts of the object and weapon requests (`VI_CREATE_OBJECT_ASYNC`, giving a weapon) → `crates/romevi-game/src/entities/spawn/`; the weapon list and its classes → `crates/romevi-server/src/fights/weapons.rs` | MIT, Copyright (c) 2026 Ethan Aldrich |
| **SixM** by traidy2222, https://github.com/traidy2222/sixm (its outfit code) | commit `8bb87d7b4cf63f05b6ec86d750ae46b15d38f507` | `mods/sixm/src/outfit.rs`, `outfit_own.rs`, `outfit_strip.rs`, `outfit_queue.rs`, `outfit_variants.rs` → dressing a ped in a list of wardrobe pieces: the first-bytes checks, reading what a ped wears, putting a piece on, taking clothes off by category, the paced queue and its tests (`crates/romevi-game/src/outfit/`), and the dresser's steps over them (`crates/romevi-client/src/game/dress.rs`). Changed and extended as each file's header says | GPL-3.0-or-later |
| **GotTwoApples** by TideOPL, https://github.com/TideOPL/GotTwoApples, as SixM carries it | as SixM took it | `mp/src/sync/players/looks.rs` and `crates/gottwoapples-game/src/ped/looks.rs`, portions of which SixM's outfit code ported → `crates/romevi-game/src/outfit/` | GPL-3.0-or-later |
| **Kerosene** by ACDevkit and the Kerosene contributors, https://github.com/ACDevkit/Kerosene, as SixM carries it | as SixM took it | Its MetaPed research (`src/metaped.cpp`): the removal routine, its first bytes and flags, where a piece's category is kept, which categories are clothes → `crates/romevi-game/src/outfit/` | MIT, Copyright (c) 2026 ACDevkit and the Kerosene contributors |
| **ExtendedShops** by iMex6K, https://github.com/iMex6K/ExtendedShops | commit `1e21ca9efa3f4d2d4f735d3865d6b13d6c5b1aa4` | Every style on every body. Ported: the request that loads a street person's first outfit without making them, with its addresses and first-bytes checks (`src/styles/npc_outfits.cpp`, `request_outfit`) → `crates/romevi-game/src/every_style/outfits.rs`; the kit store's layout and fitting a kit's parts to the other body, with the hidden head piece and the grill's material sets (`src/fit/body_fit.cpp`, `build_index_into`, `kit_record`, `fit_kit`) → `crates/romevi-game/src/every_style/store.rs`, `fit.rs`; its rules for asking for outfits and keeping them (a few at a time, five tries, 90 seconds idle, 60 at most) → `crates/romevi-client/src/game/every_style/`. Data from two of its tables of the game's styles (`src/generated/npc_kit_models.hpp`, `rig_pairs.hpp`) → `crates/romevi-game/src/every_style/data/`, written by `tools/every-style/generate.py`. Not taken: its converter, installer, menus, shops, fonts, VISE and vise-menu files, and its tables from the Z-ROX/Modmee data (`appearance_items.hpp`, `virtual_hair.hpp`, `virtual_styles.hpp`). Changed and extended as each file's header says | GPL-3.0 |
| **Pluto Syntax Highlighting** by PlutoLang.org, Ryan Starrett and Sainan, https://github.com/PlutoLang/Syntax-Highlighting | commit `fd4436a6cd84ffa77adef1f5ad9241047813f8a6` | The Pluto grammar and the indentation rules, unmodified → `tools/vscode/syntaxes/pluto/`; its grammar check file → `tools/vscode/test/fixtures/pluto/visual-check.lua` | MIT, Copyright (C) 2023-2026 PlutoLang.org, Ryan Starrett, Sainan (`tools/vscode/syntaxes/pluto/LICENSE`) |

The working copy of Sprint Indoors & Hotel Fast Travel that was studied had no `LICENSE`
file; the text below is the one in its commit (`git show 1d09979:LICENSE`), which its README
points to.

## Data from other projects

`crates/romevi-natives/data/natives.tsv` and the pages in `docs/natives/` are generated by
`tools/natives/generate.py`. They describe the script natives of one game build (Xbox
1.0.2.1, PE timestamp 1794606036): each native's 64-bit id, the offset of its handler, its
namespace, its name, its parameters and what it returns. The table holds facts about the game
and names people gave them; no code of the game or of these projects is in it.

| Source | What is used | License and required credit |
|---|---|---|
| **nova-america** (`assets/natives/1794606036.json`, `reviewed-natives.jsonl`), commit `cd054535c08ee2d7b0e4aa23a2e29fe15b15590e`. A reviewed snapshot of the **ScriptHook VI NativeDB** (https://github.com/modpapi/scripthook-vi, `nativedb/db/1794606036`, base revision `57b1946d1a72ef055766ac76f2145151ee53feb6`) by the ScriptHook VI contributors | Every row: id, handler offset, namespace, name and how sure it is, parameter names and types, return type, the two natives that must never be called, earlier spellings | **CC BY 4.0** for the database (`nativedb/db/LICENSE` upstream; the rest of ScriptHook VI is GPL-3.0 and none of it is used). Credit: "NativeDB for Xbox build 1.0.2.1, ScriptHook VI contributors". Changes: reduced to the columns above; names added from the sources below |
| **VISE** (https://github.com/letilav0/VISE, `profiles/natives.1.0.2.1.json`), commit `a716530e7ac37ef10776395b097c81eda71c8b51`. Its names come from ragetools/vi-natives and reditec's SparkIV and OpenRage | A name for natives the primary table leaves unnamed (4,712), other names as aliases (314), a namespace where none was known. Its handler offsets were only compared (all 6,829 agree) | **MIT**, Copyright (c) 2026 letilav0 |
| **gta6-hash-database** (https://github.com/NotHGM/gta6-hash-database, `data/natives/natives.tsv`), commit `66a512b7943ac226c3d1a6764b65f2f2eeac1410` | More aliases (156), only from rows whose name its file attributes to openrage or RAGEngineer/GTAVI-Native-Database | **MIT** (the repository, Copyright (c) 2026 NotHGM; openrage, Copyright (c) 2026 OpenRage contributors; GTAVI-Native-Database, Copyright (c) 2026 RAGEngineer & Contributors) |

Not taken, and why:

- **OnlyMoisties/gta6-native-db**, which gta6-hash-database carries in its `ps5_handler`,
  `params` and `return` columns: published without a license, and for the PS5 build. Those
  columns are never read.
- **ScriptHook VI's code, headers and generated bindings** (GPL-3.0): not needed; only the
  CC BY 4.0 database, through nova-america's snapshot. Its newer revisions of the database
  were not merged: regenerate from a newer snapshot to take them.
- **VISE's deeper research files** (`docs/re-deep/discovered-unnamed-natives*.json`, the open
  pull requests): proposals not yet in its profile.
- A name another native already answers to (48 across the two secondary sources) is left out
  rather than guessed at.

How to make the table again is in `tools/natives/NOTICE.md`.

## Libraries

Built into the programs of this component. The full list with every license text is in the
`THIRD-PARTY-LICENSES` file shipped with each program (generated at build time from
`Cargo.lock` by `cargo about`, `about.toml`).

| Library | License | Note |
|---|---|---|
| **Servo** 0.9.0 and **mozjs** 0.28.0 (SpiderMonkey, `mozjs_sys` 153.8.0) | MPL-2.0 (and the licenses of their own dependencies) | Built into `romevi-nui.exe`, the page host, unchanged. Their source is at https://github.com/servo/servo (tag `v0.9.0`) and https://github.com/servo/mozjs, and in the crates of those versions on crates.io. No Servo or mozjs file is changed; if one ever is, that file is published with the build |
| **GStreamer** 1.x and its plugins, **GLib** and the libraries they build on | LGPL-2.1-or-later (GStreamer, GLib); each other library under its own license | Shipped as separate, unmodified DLLs beside `romevi-nui.exe` that can be replaced. Their license texts are shipped in `licenses/gstreamer/` beside them; their source is at https://gstreamer.freedesktop.org/src/ and https://gitlab.freedesktop.org/gstreamer/cerbero |
| **Pluto** 0.14.0 (built from source in `crates/romevi-pluto`) | MIT, Copyright (C) 2022-2026 PlutoLang.org, Ryan Starrett, Sainan; built on Lua 5.5.1, Copyright (C) 1994-2026 Lua.org, PUC-Rio | In the server and `romevi-lua.dll` |
| **Soup** (inside Pluto) | MIT, Copyright (c) 2021-2026 Calamity, Inc. | In the server and `romevi-lua.dll` |
| quinn, rustls, aws-lc-rs, ring and about 880 other Rust packages | MIT, Apache-2.0, ISC, BSD-2-Clause, BSD-3-Clause, Zlib, Unicode-3.0, CDLA-Permissive-2.0 and others | `THIRD-PARTY-LICENSES` |
| The editor extension (`tools/vscode`): its npm build tools | MIT mostly; `jszip` is taken under MIT (it offers "MIT OR GPL-3.0-or-later") | Not shipped in a program of this repository |

## Fonts and artwork

| Item | Author | License |
|---|---|---|
| ROME VI name, logos and artwork | ROME VI | All rights reserved; not covered by any code license |

## License texts

The texts of the licenses of this repository are in `LICENSES/`. The notices below are the
ones the code and data taken from other projects require to be kept.

### MIT: Sprint Indoors & Hotel Fast Travel

> MIT License
>
> Copyright (c) 2026 Sprint Indoors & Hotel Fast Travel contributors
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

### MIT: vicehook

> MIT License
>
> Copyright (c) 2026 Ethan Aldrich
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

### MIT: VISE, vise-skate, gta6-hash-database, openrage, GTAVI-Native-Database

For VISE (Copyright (c) 2026 letilav0), vise-skate (Copyright (c) 2026 xdyujx), gta6-hash-database (Copyright (c) 2026 NotHGM),
openrage (Copyright (c) 2026 OpenRage contributors) and GTAVI-Native-Database (Copyright (c)
2026 RAGEngineer & Contributors):

> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

### MIT: Kerosene

> MIT License
>
> Copyright (c) 2026 ACDevkit and the Kerosene contributors (https://github.com/ACDevkit/Kerosene, https://kerosene.gg)
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

### MIT: Pluto

> Copyright (C) 2022-2026 PlutoLang.org, Ryan Starrett, Sainan.
> Copyright (C) 1994-2026 Lua.org, PUC-Rio.
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

### MIT: Soup

> Copyright (c) 2021-2026 Calamity, Inc.
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

### MPL-2.0: Servo and mozjs

Servo and mozjs are subject to the terms of the Mozilla Public License, v. 2.0. A copy of that
license is at https://mozilla.org/MPL/2.0/ and in the `THIRD-PARTY-LICENSES` file of
`romevi-nui.exe`. The source code of the versions used is available as stated in the table
above.

### CC BY 4.0: ScriptHook VI NativeDB

"NativeDB for Xbox build 1.0.2.1, ScriptHook VI contributors", licensed under the Creative
Commons Attribution 4.0 International License (`LICENSES/CC-BY-4.0.txt`,
https://creativecommons.org/licenses/by/4.0/). Changed: reduced to the columns listed above,
with names added from VISE and gta6-hash-database.
