# Natives traced: players, scripts and the interface

The evidence for the rows of `tools/natives/traced/players-scripts-ui.tsv`: PLAYER, SCRIPT, AUDIO, STATS, INVENTORY, HUD, ITEMDATABASE, LAW, NETWORK and every namespace the two other pages do not name.
How a handler reads its cells, what the confidences mean and everything read before is in
[NATIVES-TRACED.md](../NATIVES-TRACED.md). Offsets are from the image base of build 1.0.2.1.
Everything here was read in the executable; nothing was run.

How a cell was followed: from the handler's load through every callee it reaches, with its copies in
registers, on the stack and behind addresses passed on, and joined where branches meet. "The scripts"
are the game's own programs: what they give a parameter, and where that value comes from. Names that say
where a value is kept, not what it means: `value14` is the number the game keeps at `+0x14` of the event
or record the native makes, `flag20` the byte at `+0x20`, `flag0` bit 0 of a flag byte. They are what is
known: nothing followed says what the reader does with the value.

## Batch 1: the interface, the law, the statistics

### HUD

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `GET_BLIP_FROM_ENTITY` | `hash1` | `blipKey` | compared with the key of each entry of the entity's blip list (`+0xC1B710`); `BLIP_ADD_FOR_ENTITY.hash2` goes to the same place; the scripts always give 0xEA2BE367 |
| `SET_BLIP_SPRITE` | `p2` | `useAsLabel` | true: the sprite's hash also becomes the blip's text, by the two calls `_BLIP_SET_TEXT_BY_HASH` makes with its label (`+0xC1AC80`, `+0xC1B770`; `+0xC1BA00`) |
| `SET_MINIMAP_FOW_REVEAL_COORDINATE` | `p3` | `layer` | picks the fog layer from the map of layers at `+0x120` (`+0x2A76BA0`), then handed to the reveal `+0x130F670` |
| `_SET_MINIMAP_FOW_REVEAL_SCRIPT_AREA` | `hash1` | `layer` | the same key of the same map (`+0x2A76C50`); the scripts give 0x36548962 to both natives |
| `_CREATE_LOCALIZED_TEXT_FROM_LABEL_WITH_ARG` | `i1` | `value14` | stored at `+0x14` of the new text (`+0x3759640`); not read in what was followed |
| `_GET_ENTITY_RENDER_TARGET_ID` | `i1` | `renderTargetHash:Hash` | compared with the name hashes of the entity's render targets (`+0x2610C70`); the scripts give `_GET_RENDERTARGET_HASH_OF_ENTITY`'s result |
| `_GET_STORED_MESSAGES` | `i0` | `firstIndex` | subtracted from the second to size the list, then the loop's start (`+0x2F6FB40`) |
|  | `i1` | `endIndex` | the loop's end: the list has endIndex - firstIndex entries (`+0x2F6FB40`) |
|  | `i2` | `messageKind` | compared with each record's kind; 5 passes every kind (`+0x2F6FB40`) |
| `_GET_STORED_MESSAGE_COUNT` | `i0` | `messageKind` | the count per kind: 5 gives the whole count, 0 the first kind's, anything else 0 (`+0x2F6FF40`) |
| `_INSERT_LIST_MENU_ITEM` | `b1` | `flag0` | bit 0 of the item message's flags at `+0x1C` (`+0x225E620`) |
|  | `b2` | `flag1` | bit 1 of the same flags |
|  | `b3` | `flag2` | bit 2 of the same flags |
|  | `i4` | `value18` | stored at `+0x18` of the item message (`+0x225E620`); the scripts always give -1 |
| `_INSERT_LIST_MENU_ITEM_WITH_SUBTEXT` | `b2` | `flag0` | bit 0 of the item message's flags at `+0x1C` (`+0x225E7A0`) |
|  | `b3` | `flag1` | bit 1 of the same flags |
|  | `b4` | `flag2` | bit 2 of the same flags |
|  | `i5` | `value18` | stored at `+0x18` of the item message; the scripts always give -1 |
| `_UPDATE_LIST_MENU_ITEM_STATE` | `b0` | `stateFlag` | the only state the message carries, at `+0xC` (`+0x225EBB0`); what it turns on is in the menu's listener, not found |
|  | `state` | `item` | the message's `+8`, where `_REMOVE_LIST_MENU_ITEM.item` goes (`+0x225E890`) |
| `_UPDATE_LIST_MENU_ITEM_LABEL` | `any0` | `text` | a localized text object, read as `UILOG_SET_CACHED_OBJECTIVE.text` is (its text through `+0x100B8B0`) |
|  | `i1` | `item` | stored at `+0x10` of the label message (`+0x225EAB0`); the script hands the menu item's number on |
| `_UPDATE_LIST_MENU_ITEM_TEXT` | `any0` | `text` | a localized text object, as for the label |
|  | `i1` | `item` | stored at `+0x10` of the text message (`+0x225E980`) |
| `_UNHOOK_UI_MESSAGE_CALLBACK` | `i0` | `messageType` | the same two values (`+0x225DC10`) |
| `_SET_NON_FATAL_SCRIPT_ERROR` | `i0` | `errorHash:Hash` | `+0x40` of the error event (`+0x2630FF0`); the scripts give hash constants |
|  | `i1` | `value44` | `+0x44` of the event; the script gives the number it also hands to `VI_CRASH_NOW_INT` |
|  | `i2` | `value48` | `+0x48` of the event; the script prints the same number first |
|  | `i3` | `value4C` | `+0x4C` of the event |
| `_SET_WORLD_OBJECTIVE_MARKER` | `i1` | `value04` | `+0x4` of the marker record (`+0x4341C60`), beside `location` at `+0` |
|  | `i2` | `value0C` | `+0xC` of the marker record; the script gives -1 |
| `_SHOW_DIALOG_WITH_OPTIONS` | `i0` | `dialogIdHigh` | the high half of the dialog's 64-bit id, which the native returns (`+0x2359940`: `shl r10, 0x20; or`) |
|  | `i1` | `dialogIdLow` | its low half |
|  | `any2` | `options` | five pairs, 8 bytes apart: a dword and a flag byte each, gathered into five dwords and five bits (`+0x44CEE80`) |
|  | `i3` | `dialogType` | compared with a fixed set of hashes before the dialog is made (`+0x44CEE80`) |
| `_SHOW_DIRECTIONAL_INDICATOR` | `i0` | `durationMs` | 0 shows nothing; kept as a time at `+0x48`, at most 0x7FFFFFFF, and shown while above 0 (`+0x27F6DA0`); the script gives 2500 |
|  | `i1` | `indicatorHash:Hash` | 0 shows nothing; `+0x4C` of the indicator; the script gives a hash |
|  | `i2` | `position:Hash` | switched on as a hash, two of its values the names RIGHT and TOPLEFT (`+0x27F6DF0`) |
| `_UI_CREDITS_START` | `b1` | `flag18` | `+0x18` of the credits event (`+0x44D0D80`) |
| `_UI_PROMPT_SET_MASH_MANUAL_MODE` | `p1` | `increasePerPress` | the mode's `+0x50`, which `_UI_PROMPT_SET_MASH_MANUAL_MODE_INCREASE_PER_PRESS` sets (`+0x22DD180`) |
|  | `p2` | `decaySpeed` | negated into `+0x58`, as `_UI_PROMPT_SET_MASH_MANUAL_MODE_DECAY_SPEED` does (`+0x22DD1C0`) |
|  | `p3` | `pressedGrowthSpeed` | `+0x70`, which `_UI_PROMPT_SET_MASH_MANUAL_MODE_PRESSED_GROWTH_SPEED` sets (`+0x22DD210`) |
|  | `p4` | `startProgress` | the progress `+0x14` and its two copies `+0x64`/`+0x68` start with it (`+0x22DCDD0`) |
| `_UI_PROMPT_SET_MASH_WITH_RESISTANCE_MODE` | `p2` | `resistance` | divided by `mashes` into the decay speed `+0x58`; refused when not above 0 (`+0x450C450`, `+0x22DC8A0`) |
|  | `p3` | `startProgress` | 0.0 to 1.0, into the progress `+0x14`, `+0x64` and `+0x68` (`+0x22DC8A0`) |
| `_UI_PROMPT_SET_ROTATE_MODE` | `p1` | `value24` | `+0x24` of the rotate mode, the only number beside the direction at `+0x2C` (`+0x22DC330`) |
| `_CREATE_LOCALIZED_TEXT_WITH_ARGS` | `any2` | `value2` | handed to the text maker with the arguments (`+0x3758BB0`); refused native |
|  | `any3` | `args` | a script array of arguments (count `+8`), or none |

### LAW

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_ABSOLVE_PED_BY_FACTION` | `b2` | `toggle` | true puts the faction in the ped's set at `+0xCC68`, false takes it out (`+0x2DC2E50`) |
| `_ABSOLVE_PED_FROM_WITNESSES` | `b2` | `includeRelatedFactions` | true: also for every faction listed at `+0x40` of the faction's entry (`+0x2AF4E00`) |
| `_APPLY_APPEARANCE_HEAT` | `i0` | `value` | kept in the slot found by the key, at `+0xC` (`+0x2637410`) |
|  | `i1` | `key` | finds or makes the slot (`+0x2637350`) |
|  | `b2` | `flag` | kept beside the value at `+0x10`; a change of either is announced |
| `_CREATE_INCIDENT_WITH_PED` | `i2` | `configHash:Hash` | 0 for none; else an entry of the law data's list at `+0x168` is found by it (`+0x1C39670`), and without one no incident is made |
| `_CREATE_LAW_DISPATCH_RESPONSE_FOR_COORDS` | `i2` | `configHash:Hash` | the same list (`+0x3EB6840` -> `+0x1C39670`) |
|  | `b6` | `startNow` | true also runs the new incident's start `+0x2F483A0` (`+0x3EB66F0`) |
| `_FORCE_LAW_ON_LOCAL_PLAYER_IMMEDIATELY` | `hash2` | `configHash` | the same list (`+0x3EB81F0` -> `+0x1C39670`) |
| `_GENERATE_WANTED_INCIDENT_ID` | `i0` | `idHigh` | the high half of the 64-bit id; without a second number it is returned as it is (`+0x2AEDDF0`) |
| `_GET_CRIME_SEVERITY` | `entity2` | `secondEntity` | the third thing the crime's conditions are weighed with (`+0x5B91C60` -> `+0x1DA5D80`) |
|  | `entity3` | `thirdEntity` | the fourth; the scripts give the player's ped |
| `_GET_PED_CRIMES_ENTRY` | `any1` | `crimeId:Hash64` | compared whole, 64 bits, with each record's `+0x118` (`+0x2081F90`); the scripts take it from the list `_GET_PED_CRIMES_FOR_FACTION` gives |
| `_GET_WANTED_INCIDENT_RESPONSE_RADIUS` | `b1` | `radiusFlag` | picks one of two radii beside each other (`xor 1`, `[level + 8*i + 0x2C]`, `+0xF4BDE0`); an incident's own is its state bit `+0xB26F` bit 7 (`+0xF4BC40`) |
|  | `b2` | `useFirstSet` | true takes the first set of radii, false another one (`+0xF4BDE0`) |
|  | `b3` | `useSingleRadius` | with the first set: the radius at `+0x24` in place of the pair |
| `_GET_WANTED_INCIDENT_TYPE_SEARCH_RADIUS` | `b1` | `useFirstSet` | as in the response radius (`+0xBF1BD0`) |
|  | `b2` | `radiusFlag` | the pair at `+0x30`; the scripts give `_GET_WANTED_LAW_INCIDENT_RADIUS_FLAG`'s result |
|  | `b3` | `useSingleRadius` | the radius at `+0x28` in place of the pair |
| `_GIVE_FACTION_NOTORIETY` | `i1` | `value14` | `+0x14` of the queued event, `faction` before it (`+0x332E580`); its reader was not found |
| `_IS_GUARD_PED_INVESTIGATING` | `b1` | `checkPedFlag` | true: bit 3 of the ped's record byte `+0x2C` answers yes at once, before the investigation is looked at (`+0x1AACD30`) |
| `_IS_TRESPASSING_IN_AREA` | `i1` | `area` | finds the area's entry in the map at `+0x1E0` (`+0x1141C0`) |
| `_REVOKE_PED_TIMED_LAW_EXEMPTION` | `i1` | `area` | 0 takes the area at the ped's place (`+0xB43950`); the exemption is removed by it, as `_SET_PED_TIMED_LAW_EXEMPTION.area` sets it |
| `_SET_FACTION_STANDING_FOR_ENTITY` | `i3` | `standing:Hash` | found in the table of standings (`+0x1140040`); the entity's standing at `+0xD0` becomes it, the one before goes to `+0xD4` (`+0x2AF4580`) |
|  | `b4` | `recognizeIdentity` | `+0x3D` of the record: the entry's identity byte `+0xB8` is set (`+0x2AF4A24`), as `_SET_RECOGNITION_FOR_PED` does (`+0x2AEC7A0`) |
|  | `b5` | `recognizeAppearance` | `+0x3E`: the ped's or vehicle's look is added to the entry (`+0x2AEC710`) |
|  | `b7` | `flag3F` | `+0x3F` of the record; not read in what was followed |
| `_SET_RECOGNITION_FOR_PED` | `b3` | `recognizeIdentity` | sets the entry's identity byte (`+0x2AEC7A0`: `mov [rcx+0xA8], 1`) |
|  | `b4` | `recognizeAppearance` | adds the look of a ped (type 3) or a vehicle (type 2) to the entry (`+0x2AEC7A0`) |
| `_SHOULD_LAW_SEARCH_POSITION` | `b2` | `useResponseRadius` | true compares the distance with the response radius (`+0xF4BC40`), false with the search radius (`+0xC22EB0`) |
|  | `b3` | `skipStateCheck` | false answers no while the incident's `+0xB22C` is 0 (`+0xECC120`) |
| `_GET_RECOGNITION_STATE_FOR_PED_APPEARANCE` | `b2` | `useFactionRecord` | looks at what the faction as a whole knows (`+0x81740`, `+0x2DC4410`) |
|  | `b4` | `usePedRecords` | looks at what single peds and groups know (`+0x37E5D0`) |
|  | `b5` | `usePosition` | hands the ped's position to that look (`+0x37E5D0`), else none |
| `_GET_RECOGNITION_STATE_FOR_PED_IDENTITY` | `b2` | `useFactionRecord` | the same three, in the same places of the worker (`+0x2DC45A0`) |
|  | `b4` | `usePedRecords` | as above |
|  | `b5` | `usePosition` | as above |
| `_GET_RECOGNITION_STATE_FOR_PED_VEHICLE` | `b2` | `useFactionRecord` | the same three (`+0x86070`) |
|  | `b4` | `usePedRecords` | as above |
|  | `b5` | `usePosition` | as above |
| `_GET_RECOGNITION_VALUE_FOR_PED_KIT` | `b3` | `useFactionRecord` | the same three (`+0x2DC4720`) |
|  | `b5` | `usePedRecords` | as above |
|  | `b6` | `usePosition` | as above |

### STATS

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `STAT_ID_GET_FLOAT` | `value` | `outValue:float*` | one float is written (`+0x20F30C0`), not a vector |
| `STAT_ID_GET_BOOL` | `value` | `outValue` | written when the stat exists |
| `_STAT_LOG_ELAPSED_TIME` | `hash0` | `nameHash` | `+0x10` of the statistic's event, its only value; the scripts give a hash |
| `_STAT_LOG_MONEY_EARNED` | `hash0` | `nameHash` | `+0x18` of the statistic's event (`+0x33284B0`); the scripts give a hash |
|  | `any1` | `amount` | `+0x10` of the event, 64 bits; the scripts widen a number of dollars to 64 bits |
| `_STAT_LOG_MONEY_FROM_SALE` | `hash0` | `nameHash` | `+0x18` of the event (`+0x332DAC0`); the scripts give a hash |
|  | `any1` | `amount:Hash64` | `+0x10` of the event, a signed 64-bit amount |
| `_STAT_PAID_IN_CASH` | `hash0` | `nameHash` | `+0x10` of the event (`+0x332DB20`) |
|  | `any1` | `amount:Hash64` | `+0x18`, 64 bits (`+0x332DB20`) |
| `_STAT_PAID_VALUE` | `hash0` | `nameHash` | `+0x10` of the event (`+0x3326920`); the scripts give a hash |
|  | `any1` | `amount:Hash64` | `+0x18` of the event, 64 bits |
| `_STAT_PAID_FOR_ITEM` | `i0` | `item:Hash` | `+0x10` of the event (`+0x33263E0`); the scripts give item hashes |
|  | `any1` | `amount:Hash64` | `+0x20`, 64 bits; the script gives price times count, widened |
|  | `i2` | `value14` | `+0x14` of the event |
| `_STAT_FISH_CAUGHT` | `i1` | `value14` | `+0x14` of the event, the fisher's character before it at `+0x10` |
|  | `f2` | `weight` | `+0x18`; the script divides kilograms by 0.4536, so pounds |
| `_STAT_FISH_WEIGHED` | `i0` | `value10` | `+0x10` of the event |
|  | `i1` | `value14` | `+0x14` of the event |
| `_STAT_CHARACTER_CONDITION_EVENT` | `i0` | `characterHash` | the same field of the same script object that `_STAT_HUMAN_ATTRIBUTE_CHANGED` takes, the player character's |
| `_STAT_HUMAN_ATTRIBUTE_CHANGED` | `i0` | `characterHash` | `+0x10` of the event; the script then finds the player of that character hash (`_GET_PLAYER_ID_FROM_PLAYER_CHARACTER_HASH`) and sets its statistic |
|  | `i2` | `value18` | `+0x18` of the event |
| `_STAT_HUNTER_ITEM_SOLD` | `i0` | `characterHash` | goes through the character lookup the ped's character does in `_STAT_FISH_CAUGHT` (`+0x332B970`) |
|  | `any2` | `price:Hash64` | `+0x18` of the event, 64 bits (`+0x332C010`); the script widens a number to 64 bits |
|  | `i3` | `value24` | `+0x24` of the event; the scripts give 0 |
| `_STAT_HUNTER_PED_SOLD` | `entity2` | `soldPed` | must be a ped: its carried item gives the event its kind (`+0x447CB40`) |
|  | `any2` | `price` | the event's 64-bit money; the scripts give 500 and such |
|  | `i3` | `value24` | `+0x24` of the same event; the scripts give 0 |
| `_STAT_HUSTLE_RESULT` | `i0` | `value10` | `+0x10` of the event (`+0x332C050`) |
|  | `i1` | `value14` | `+0x14` of the event |
|  | `any2` | `value18:Hash64` | `+0x18` of the event, 64 bits; the script gives 0 |
| `_STAT_GYM_EXERCISE_RESULT` | `i1` | `exerciseEquipment:Hash` | `+0x14` of the event; the scripts give the names TREADMILL and BENCHPRESS as hashes |
|  | `i2` | `result` | `+0x18` of the event, the number beside the equipment; the scripts give 2, 225 |
|  | `b3` | `flag1C` | `+0x1C` of the event |
| `_STAT_GYM_EXERCISE_STARTED` | `i0` | `value10` | `+0x10` of the event; the script turns the number it keeps for the gym into it with the function it also uses for entering and leaving |
| `_STAT_GYM_ENTERED` | `i0` | `value10` | `+0x10` of the event, as above |
| `_STAT_GYM_EXITED` | `i0` | `value10` | `+0x10` of the event, as above |
| `_STAT_EQUIPMENT_USED` | `i1` | `count` | `+0x14` of the event, beside the equipment; the scripts give 1 |
| `_STAT_ITEM_CONSUMED` | `b2` | `countAlways` | true passes the item without the check of its two kinds (`+0x447C4E0`) |
| `_STAT_BASKETBALL_SHOT_MADE` | `i0` | `value10` | `+0x10` of the event |
|  | `i1` | `shotHash:Hash` | `+0x14` of the event; the script gives a hash |
|  | `f2` | `value18` | `+0x18` of the event |
| `_STAT_GOLF_HOLE_COMPLETE` | `i0` | `value10` | `+0x10` of the golf event (`+0x332E1D0`), which this native and `_STAT_GOLF_STROKES_FOR_HOLE` share |
|  | `i1` | `value14` | `+0x14` of the event |
|  | `b2` | `flag20` | `+0x20` of the event |
|  | `i3` | `value18` | `+0x18` of the event |
|  | `i4` | `value1C` | `+0x1C` of the event |
|  | `i5` | `value24` | `+0x24` of the event |
| `_STAT_GOLF_STROKES_FOR_HOLE` | `i0` | `value10` | the same event, `+0x10` |
|  | `i1` | `value14` | `+0x14` |
|  | `b2` | `flag20` | `+0x20` |
|  | `i3` | `value18` | `+0x18` |
|  | `i4` | `value1C` | `+0x1C` |
| `_STAT_GOLF_ROUND_COMPLETE` | `i0` | `value10` | the event's one number |
| `_STAT_GOLF_ROUND_ENDED` | `b0` | `flag10` | `+0x10` of the event |
|  | `b1` | `flag11` | `+0x11` of the event |
| `_STAT_GOLF_ROUND_STARTED` | `i0` | `courseHash:Hash` | the script picks one hash of a fixed list by what is played, `nameHash` beside it |
| `_STAT_GOLF_SHOT_DISTANCE` | `i0` | `value10` | the event's first number; the script gives 0 |
| `_STAT_POOL_GAME_ENDED` | `i0` | `value10` | `+0x10` of the event (`+0x332E2F0`) |
|  | `b1` | `flag14` | the first of four flag bytes at `+0x14` |
|  | `b2` | `flag15` | the second |
|  | `b3` | `flag16` | the third |
|  | `b4` | `flag17` | the fourth |
| `_STAT_POOL_GAME_EXIT` | `i0` | `value10` | the event's one number |
| `_STAT_POOL_SOLO_GAME_ENDED` | `i0` | `value10` | the event's one number |
| `_STAT_RACE_FINISHED` | `i0` | `value10` | `+0x10` of the event |
|  | `i1` | `value14` | the byte `+0x14` of the event |
|  | `i2` | `value18` | `+0x18` of the event |
|  | `i3` | `value1C` | `+0x1C` of the event |
|  | `f4` | `value20` | the event's last number, a float |
| `_STAT_RECORD_VEHICLE_RACE_RESULT` | `hash0` | `raceHash` | `+0x10` of the event |
|  | `i1` | `value14` | `+0x14` of the event |
|  | `b2` | `flag20` | `+0x20` of the event |
|  | `i3` | `value3` | a later number of the event (`+0x332C880`) |
|  | `i4` | `value4` | the event's last number; the scripts give 0 |
| `_STAT_RECORD_WANTED_HEAT_LOST` | `hash0` | `heatType` | one of a few hashes, one of them the name ALL; the script gives another for each kind of heat that is over |
| `_STAT_DRONE_RACE_BEGIN` | `i0` | `value10` | the event's one number |
| `_STAT_DRONE_RACE_RESULT` | `i0` | `value10` | `+0x10` of the event (`+0x332E790`) |
|  | `i1` | `resultHash:Hash` | `+0x14` of the event; the script picks one of a few hashes by a small number |
|  | `i2` | `value18` | `+0x18` of the event |
|  | `i3` | `value1C` | the byte `+0x1C` of the event; the script gives 1 |
| `_STAT_ELAPSED_TIME_START` | `i0` | `nameHash` | the second part of a statistic's id (`+0x1807D0` puts it at `+4`); the script skips the call for 0 |
| `_STAT_OBJECTIVE_PROGRESS` | `i1` | `value14` | the byte `+0x14` of the event |
|  | `i2` | `value18` | `+0x18` of the event |
| `_STATS_CHALLENGE_NEW_BEST` | `i1` | `value14` | `+0x14` of the event |
|  | `i2` | `value18` | `+0x18` of the event |
| `_STATS_CHALLENGE_START` | `i1` | `value14` | `+0x14` of the event |
|  | `i2` | `value18` | `+0x18` of the event |
| `_STATS_CHALLENGE_UNLOCKED` | `i1` | `value14` | `+0x14` of the event |
|  | `i2` | `value18` | `+0x18` of the event |
| `_STATS_UPDATE_COMPLETION_PERCENTAGE` | `i0` | `category` | `+0x10` of the event, the percentage at `+0x14` (`+0x332E7D0`); the script takes it from the entry whose share it has just counted |
| `_STATS_UPDATE_RECORD_VEHICLE_ITEM` | `i0` | `vehicleItem` | the script gives `_GET_CURRENT_VEHICLE_ITEM`'s result |
| `_STATSTRACKER_SET_WANTED_STATUS` | `i0` | `status:Hash` | compared with 0 and two hashes; any other is ignored (`+0x447BDC0`) |
|  | `b1` | `toggle` | handed on with the status; the scripts give 1 when it begins and 0 with status 0 |
| `_STATSTRACKER_LOG_VEHICLE` | `ref0` | `vehicle` | a vehicle's 16-byte handle, which the handler `+0x4464D70` reads whole (`vmovups`); the scripts give a vehicle variable's address |
| `_STATSTRACKER_LOG_VEHICLE_ITEMS` | `ref0` | `vehicle` | as above |
| `_GET_PACKED_STAT_TYPE_3_CODE` | `i0` | `index` | searched for in the sorted list, as `GET_PACKED_STAT_INT_CODE.index` is in its own (`+0x2F74850`, `+0x2F74710`) |
| `STAT_ID_GET_DATE` | `i2` | `dateFormat` | handed with the date's address to the statistic's reader (`+0x332FA60`); the scripts give 1, once 4 |

## Batch 2: items, sessions, characters, inventory, sound

### ITEMDATABASE

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `ITEMDATABASE_FILLOUT_ACQUIRE_COST` | `i0` | `costType` | looked up among the few cost types the game knows (`+0x33397D0` compares it with three fixed hashes) |
|  | `i2` | `unused2` | loaded by the handler and never read |
| `ITEMDATABASE_FILLOUT_ITEM_BY_NAME` | `i2` | `unused2` | loaded and never read |
| `_ITEMDATABASE_FILLOUT_AWARD_UNLOCK_FLAG` | `i3` | `unused3` | loaded and never read |
| `_ITEMDATABASE_FILLOUT_BUNDLE_UI_DATA` | `i2` | `unused2` | loaded and never read |
| `_ITEMDATABASE_FILLOUT_BUY_AWARD_ACQUIRE_COSTS` | `p3` | `unused2` | loaded and never read |
| `_ITEMDATABASE_FILLOUT_BUY_AWARD_UI_DATA` | `i2` | `unused2` | loaded and never read |
| `_ITEMDATABASE_FILLOUT_UI_DATA` | `i2` | `unused2` | loaded and never read |
| `_ITEMDATABASE_GET_ITEM_SET_ENTRIES` | `i2` | `unused2` | loaded and never read |
| `_ITEMDATABASE_GET_ITEM_SUBSET_ENTRIES` | `i2` | `unused2` | loaded and never read |
| `_ITEMDATABASE_GET_ITEM_TINT_INDEX` | `i1` | `unused1` | loaded and never read; the scripts give 0 |
| `_ITEMDATABASE_GET_ACQUIRE_COST` | `i3` | `unused3` | goes to the shared cost reader `+0x1906B90`, which only reads it when a quantity is given; this native gives it the quantity 0 (`+0x1906B70`) |
|  | `i4` | `unused4` | as `unused3` |
| `_ITEMDATABASE_GET_ITEM_SHOP_COST` | `i3` | `inventoryMode` | picks the inventory the price conditions are tested on: 0 the local player's, 1 the same only when its id is of the game's own range, else inventory 0xC0000002 (`+0x1907400`) |
|  | `i4` | `quantity` | each cost is multiplied by it (`+0x1907150`: `imul`); 0 gives the plain cost without modifiers |
|  | `i5` | `modifierContext` | a price modifier that lists contexts only counts when this one is in its list (`+0x2EC3F40`, the list at `+8`); 0 is in none. The same list as in `_ITEMDATABASE_DOES_PRICE_MODIFIER_APPLY` |
| `_ITEMDATABASE_DOES_PRICE_MODIFIER_APPLY` | `i0` | `priceModifier` | the key the modifier is found by (`+0x1B604C0`) |
|  | `i1` | `modifierContext` | searched in the modifier's own list; a modifier without a list takes any (`+0x5867BA0`) |
| `_ITEMDATABASE_GET_ITEM_SHOP_MODIFIER_INFO` | `i0` | `priceModifier` | the key the modifier is found by (`+0x1B604C0`) |
| `_ITEMDATABASE_GET_BUNDLE_ITEM_DATA` | `i1` | `index` | compared with the bundle's count, then the entry's place (`+0x3E9C4F0`) |
| `_ITEMDATABASE_GET_ITEM_PATHSET` | `i1` | `pathsetKind` | compared with the first number of each of the item's (kind, pathset) pairs (`+0x138C560`); the scripts mostly give the hash of `default` |
| `_ITEMDATABASE_GET_ITEM_SET_ENTRIES` | `i0` | `itemSet` | the key of the set (`+0x5EBBD30`) |
|  | `i1` | `subset` | 0 for the whole set, else the subset's key (`+0x333A7E0`) |
| `_ITEMDATABASE_GET_ITEM_SUBSETS` | `i0` | `itemSet` | the key of the set, as in `_ITEMDATABASE_GET_ITEM_SET_ENTRIES` (`+0x5EBBD30`) |
|  | `any1` | `subsets` | a list the script holds, filled again |
| `_ITEMDATABASE_GET_ITEM_SUBSET_ENTRIES` | `i0` | `itemSet` | the key of the set (`+0x5EBBD30`) |
|  | `any1` | `subsets` | a list of subset keys (`+0x3E9B820`) |
| `_ITEMDATABASE_GET_ITEM_SOURCE_LIST` | `i0` | `sourceList` | the key among the source lists (`+0x3E9B3A0`) |
| `_ITEMDATABASE_GET_ITEM_SOURCE_RULES` | `i0` | `sourceRules` | the key among the source rules (`+0x3E9B3F0`) |
| `_ITEMDATABASE_IS_SOURCE_LIST_ITEM` | `i0` | `item` | compared with the first number of each entry of the list and of the rules (`+0x3E9B220`) |
|  | `i1` | `sourceList` | the key among the source lists (`+0x3E9B3A0`) |
|  | `i2` | `sourceRules` | the key among the source rules (`+0x3E9B3F0`): entries they exclude or add |
|  | `i3` | `entryKey` | 0, or the second number an entry must also have |
|  | `i4` | `unused4` | given as a fifth argument, which `+0x3E9B220` never reads |
| `_ITEMDATABASE_CREATE_ITEM_COLLECTION` | `i9` | `value04` | kept at `+0x4` of the query and handed to its comparer (`+0x3E9F480`); the script gives 0 |

### NETWORK

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `NETWORK_RESURRECT_LOCAL_PLAYER` | `p4` | `value38` | `+0x38` of the respawn request; only whether it is above 0 is read (`+0x4C1DB30`) |
|  | `p6` | `entity28` | an entity, `+0x28` of the respawn request, handed on resolved (`+0x4C1DB30`) |
|  | `p7` | `flag24` | false sets the bit 4 of the request's flags at `+0x24` (`+0x4C1DAD0`) |
| `NETWORK_SET_LOCAL_PLAYER_INVINCIBLE_TIME` | `any0` | `times` | a block of two numbers and four more (`+0x1ABFF00`), of which the scripts fill the first |
| `_GET_STORE_ITEM_INFO` | `i0` | `itemId` | compared with each loaded store item's number at `+8` (`+0x3EC2A40`) |
| `_NETWORK_ACTIVITY_REPORT_RESULT` | `i0` | `activity` | the key the activity is found by (`+0x220F6C0`) |
| `_NETWORK_CAN_ACCESS_AREA` | `ref1` | `outReason` | one number written by the access check, a small signed code (`+0x4C1E010`) |
| `_NETWORK_IS_SIGNED_IN_FOR_ACCESS_AREA` | `ref1` | `outReason` | one number written by the check, -1 before it (`+0x4C1DD40`) |
| `_NETWORK_CAN_USE_ONLINE_PRIVILEGE` | `ref1` | `gamerHandle` | 16 bytes read whole, a player's network handle |
|  | `i2` | `privilege` | which privilege is asked for (`+0x220DC80`); 0 none, 1 has a path of its own |
| `_NETWORK_SHOW_STORE_UI` | `i0` | `storePage:Hash` | 0, or the hash of `offerwallet`, the only other one taken (`+0x220EF80`) |
| `_NETWORK_SPAWN_CONFIG_ADD_POINT` | `f1` | `heading` | made a whole turn's part and packed into the point (`+0x3242B70`) |
|  | `f2` | `weight` | the second packed number of the point (`+0x3242E10`) |
| `_NETWORK_SPAWN_CONFIG_ADD_PROPERTY` | `i0` | `property` | 0 to 25, the place in the config's table (`+0x3243D10`) |
|  | `i1` | `value` | one byte, kept at the property's place |
| `_NETWORK_SPAWN_CONFIG_ADD_PROPERTY_SCRIPTED` | `i0` | `property` | 0 to 25 (`+0x3243CD0`) |
|  | `i1` | `value` | one byte, kept at the property's place |
|  | `f2` | `value08` | the float beside it, at `+0x8` of the entry |
| `_NETWORK_SPAWN_CONFIG_ADD_VOLUME` | `b1` | `flag10` | the byte `+0x10` of the volume's entry (`+0x3242B20`) |
|  | `i2` | `value12` | the byte `+0x12` of the entry |
|  | `i3` | `value13` | the byte `+0x13` of the entry; the script gives 0 |
| `_NETWORK_SPAWN_CONFIG_ADD_VOLUME_WITH_WEIGHT` | `b1` | `flag10` | as in `_NETWORK_SPAWN_CONFIG_ADD_VOLUME` |
|  | `i3` | `value12` | as in `_NETWORK_SPAWN_CONFIG_ADD_VOLUME` |
|  | `i4` | `value13` | as in `_NETWORK_SPAWN_CONFIG_ADD_VOLUME` |
| `_REFRESH_SUBSCRIPTION_STATUS` | `b0` | `option1` | true: another request object goes to another worker (`+0x40EB500`) than false (`+0x40EC050`); what they differ in was not read |

### PERSCHAR

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_CLAIM_FORCED_EVENT_PERSCHAR` | `b2` | `flag09` | the byte `+0x9` of the claim (`+0x4488100`) |
|  | `b3` | `flag04` | the byte `+0x4` of the message sent with it |
|  | `b4` | `flag05` | the byte `+0x5` of the message |
| `_DECREASE_PERSCHAR_DIRT_LEVELS` | `i1` | `minLevel` | only levels above it go down, by one (`+0x27CA080`) |
| `_EVOLVE_PERSCHAR_DIRT_LEVELS` | `i1` | `minElapsed` | a level only goes up when at least this much time passed since its last change (`+0x27C9B70`) |
|  | `i2` | `levelDuration` | the time one level takes: the part done is the time since the change divided by it (`+0x27C8E00`) |
| `_DISABLE_INDEXED_PERSISTENT_CHARACTER` | `i1` | `reason` | added to the character's list of reasons at `+0x198`, once each; it stays disabled while one is left (`+0x285B810`) |
| `_ENABLE_INDEXED_PERSISTENT_CHARACTER` | `i1` | `reason` | taken out of that list |
| `_DOES_PERSCHAR_RECORD_HAVE_FLAG` | `i0` | `perschar` | the key of the record table (`+0x27C8D20`) |
| `_DOES_THREAD_OWN_PERSCHAR` | `i1` | `threadId` | compared with the owner's id; the scripts give `GET_ID_OF_THIS_THREAD` |
|  | `i2` | `priority` | must be the priority the owner claimed with (`+0x1310340`) |
| `_TRY_TO_CLAIM_PERSCHAR_OWNERSHIP` | `i2` | `priority` | a smaller number is stronger: it takes the character over from an owner with a larger one, and an equal one doesn't (`+0x4BDDBD0`, `+0x2857D20`) |
| `_GET_ACTIVE_PERSCHAR_OUTFIT_HASH` | `b1` | `secondSlot` | which of the two outfit slots at `+0x20` of the record is read (`+0x1AAA7A0`) |
| `_SET_ACTIVE_PERSCHAR_OUTFIT_HASH` | `b2` | `secondSlot` | which of the two outfit slots is set (`+0x2771980`) |
| `_IS_PERSCHAR_TIMESTAMP_VALID` | `ref1` | `outValue30` | 8 bytes, the record's `+0x30` (`+0x3EA0220`) |
|  | `ref2` | `outElapsed` | 8 bytes, the time now less the record's time at `+0x38` |
| `_SAVEGAME_AWAIT_PERSCHAR` | `i1` | `timeoutMs` | added to the game's timer: until then it waits (`+0x447F0E0`); the scripts give 5000 and 10000 |
| `_SAVEGAME_WAIT_FOR_PLAYER_PERSCHAR` | `i0` | `timeoutMs` | as in `_SAVEGAME_AWAIT_PERSCHAR` |
| `_TRIGGER_PERSCHAR_MAKEUP_DEGRADATION` | `i1` | `level` | 0 to 4, looked up as the level's number (`+0x27C8B40`); nothing happens when the makeup is that far already |

### INVENTORY

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `INVENTORY_IS_INVENTORY_ITEM_EQUIPPED` | `b2` | `option1` | true: an item in the inventory's own list at `+0x148` counts as not there (`+0x3EA7410`); what the list is for was not found |
| `_INVENTORY_GET_INVENTORY_ITEM_COUNT_WITH_GUID` | `p2` | `option1` | the same list as in `INVENTORY_IS_INVENTORY_ITEM_EQUIPPED` (`+0x3EA7960`) |
| `_INVENTORY_GET_INVENTORY_ITEM_COUNT_WITH_ITEMID` | `p2` | `option1` | true counts the items one by one (`+0x3339ED0`), false asks for the total (`+0xB1EE10`) |
| `INVENTORY_COMPARE_GUIDS` | `ref1` | `guids` | a list the script holds (`+0x3EAC0E0`) |
| `_APPLY_INVENTORY_ITEM_TO_PED` | `b3` | `flag30` | the byte `+0x30` of the queued request (`+0x2778520`) |
| `_CHECK_MISSION_INVENTORY_ACTIVE` | `b0` | `option1` | true also asks `+0x3E9A5D0` before the shared check (`+0x3EB8870`) |
| `_INVENTORY_CREATE_ITEM_COLLECTION_BY_SLOT` | `i1` | `value160` | `+0x160` of the collection's filter (`+0x112DB20`), beside the slot's bit |
| `_INVENTORY_FIND_GUID_FROM_ITEMID` | `i1` | `itemId` | the inventory's own number of the item (`+0x544F0A0`) |
| `_INVENTORY_GET_IS_ITEM_TAGGED` | `i1` | `itemId` | as in `_INVENTORY_FIND_GUID_FROM_ITEMID` (`+0x544F0A0`) |
| `_INVENTORY_IS_ITEM_BUNDLE_ITEM_COUNT` | `i1` | `itemId` | the same (`+0x544F0A0`) |
| `_INVENTORY_IS_ITEM_BUNDLE_ITEM_ID_AT_INDEX` | `i1` | `itemId` | the same (`+0x544F0A0`) |
| `_INVENTORY_GET_INVENTORY_ITEM_EQUIPPED_IN_SLOT` | `p3` | `index` | counts the item's children in that slot, from 0 (`+0x3EA8280`) |
| `_INVENTORY_IS_ITEM_KIT_ENTRY_AT_INDEX` | `ref3` | `outValue0` | the entry's first number (`+0x3EA7230`) |
|  | `ref4` | `outValue4` | its second |
|  | `ref5` | `outValue8` | its third |
| `_INVENTORY_COMMIT_BUY_AWARD` | `ref1` | `request` | an object of the script, by its own class |
| `_INVENTORY_COMMIT_ITEMS` | `ref1` | `request` | an object of the script, by its own class |
| `_INVENTORY_COMMIT_ITEM_CHANGE` | `ref1` | `request` | an object of the script, by its own class |
| `_INVENTORY_COMMIT_ITEM_REQUEST` | `ref1` | `request` | an object of the script, by its own class |
| `_INVENTORY_CONSUME_ITEM_REQUEST` | `ref1` | `request` | an object of the script, by its own class |
| `_INVENTORY_CREATE_ITEM_COLLECTION_BY_REQUEST` | `ref1` | `request` | an object of the script, by its own class |
| `_INVENTORY_MOVE_INVENTORY_ITEM` | `ref1` | `request` | an object of the script, by its own class |
| `_INVENTORY_SELL_ITEM` | `ref1` | `request` | an object of the script, by its own class |
| `_INVENTORY_UNEQUIP_ITEM` | `ref1` | `request` | an object of the script, by its own class |
| `_INVENTORY_USE_STACKABLE_ITEM` | `ref1` | `request` | an object of the script, by its own class |
| `_INVENTORY_LISTENER_CREATE` | `ref0` | `filter` | an object of the script; the second is the callback (`+0x3EA6F30`) |
|  | `ref1` | `callback` | a callback of the script |
| `_INVENTORY_SET_ITEM_CHANGED_CALLBACK` | `i1` | `itemId` | the inventory's own number of the item (`+0xC38280`) |
| `_INVENTORY_SET_TRANSACTION_INFO` | `i1` | `itemId` | as in `_INVENTORY_SET_ITEM_CHANGED_CALLBACK` (`+0xC38280`) |
| `_GET_MODIFIER_KEYS_OF_WEAPON` | `ref2` | `outKeys` | a list the script holds, filled again (`+0x14A2360`) |
| `_GET_ALL_INVENTORY_ITEMS_FOR_SLOT` | `any4` | `outItems` | a list the script holds, filled again (`+0x14A2360`) |
| `_GET_ROLE_ITEMS_IN_INVENTORY` | `any4` | `outItems` | a list the script holds, filled again (`+0x14A2360`) |
| `_GET_ALL_INVENTORY_ITEMS_FOR_SLOT` | `i3` | `maxQuantity` | the quantity asked for: each stack found takes its own count off it; 0 or less is no limit (`+0x2EC2CA0`, `+0x8F8C70`) |
| `_GET_ROLE_ITEMS_IN_INVENTORY` | `i3` | `maxQuantity` | the quantity asked for: each stack found takes its own count off it; 0 or less is no limit (`+0x2EC2CA0`, `+0x8F8C70`) |
| `_INVENTORY_GET_INVENTORY_ITEM_FIT_SLOT` | `p1` | `outSlots` | a list the script holds, filled again (`+0x14A2360`) |
| `_INVENTORY_LOOKUP_ITEMS_ASYNC` | `any1` | `items` | a list of the script: count, item size, items (`+0x3EA6750`) |
| `_INVENTORY_USE_MISSION_INVENTORY` | `ref1` | `setup` | one byte read (`+0x3EA4B90`) |
|  | `ref2` | `options` | seven bytes read: a number and three flags (`+0x3EA4B90`) |

### AUDIO

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `ADD_ENTITY_TO_AUDIO_MIX_GROUP` | `p2` | `fadeTime` | above 0 the change takes this long, else it is at once (`+0x4C10620`) |
| `REMOVE_ENTITY_FROM_AUDIO_MIX_GROUP` | `p1` | `fadeTime` | as in `ADD_ENTITY_TO_AUDIO_MIX_GROUP` (`+0x4C04740`) |
| `ADD_PED_TO_CONVERSATION` | `p2` | `speaker` | the number of the speaker this ped takes: compared with each speaker's at `+0x6C` (`+0x1B118D0`) |
| `_SET_CONVERSATION_PARTICIPANT_VEHICLE` | `i1` | `speaker` | the speaker's number, as in `ADD_PED_TO_CONVERSATION` (`+0x1B118D0`) |
| `CREATE_ANIM_SCENE` | `i0` | `sceneHash:Hash` | looked up among the scenes the game knows (`+0x31473E0`) |
|  | `i2` | `value9A8` | `+0x9A8` of the scene (`+0x313EBB0`) |
|  | `b3` | `option1` | one of two choices handed to the scene's start (`+0x179D2D0`) |
|  | `b4` | `option2` | the other |
| `INTERRUPT_CONVERSATION` | `i0` | `conversationId` | compared with each conversation's id at `+0x188` (`+0x2AA6C00`) |
|  | `i2` | `value18` | `+0x18` of the interruption (`+0x2AA82D0`) |
|  | `i3` | `value1C` | `+0x1C` of the interruption |
|  | `i4` | `value20` | `+0x20` of the interruption |
|  | `b5` | `flag24` | the byte `+0x24` of the interruption |
|  | `b6` | `flag25` | the byte `+0x25` |
|  | `b7` | `flag26` | the byte `+0x26` |
| `IS_PED_IN_CURRENT_CONVERSATION` | `p2` | `option1` | false looks through the conversation's speakers (`+0x219500`), true asks `+0x521C90` |
| `_IS_PED_IN_ANY_CONVERSATION` | `p1` | `option1` | picks one of two ways through the running conversations (`+0x50E52F0`) |
| `PAUSE_SCRIPTED_CONVERSATION` | `p1` | `flag10` | the byte `+0x10` of the pause (`+0x2A99730`) |
|  | `p2` | `flag11` | the byte `+0x11` |
|  | `p3` | `flag12` | the byte `+0x12` |
|  | `p4` | `flag13` | the byte `+0x13` |
| `PLAY_SOUND` | `b3` | `skipWhileBusy` | true: nothing plays while the ped's sound source is in use (`+0x44F2180`: its state 1, or `+0x3E6660`) |
| `SET_AMBIENT_ZONE_STATE` | `p1` | `enabled` | the zone's own two-bit state (`+0x1CED8E0`) |
|  | `p2` | `option1` | true also goes through the list of changed zones (`+0x1CED8E0`) |
| `SET_ANIMAL_MOOD` | `b1` | `mood` | one of two moods, a bit of the ped's sound settings (`+0x4AA3C20`) |
| `SET_PED_WALLA_DENSITY` | `f0` | `minDensity` | nothing happens when it is above the second; below 0 both are set back (`+0x3CDCC50`, `+0x3C78DE0`) |
|  | `f1` | `maxDensity` | as `minDensity` |
| `SET_VEHICLE_CONVERSATIONS_PERSIST` | `b0` | `option1` | any of the three asks for it; which case each is for was not found (`+0x4859AA0`) |
|  | `p0` | `option2` | as `option1` |
|  | `p1` | `option3` | as `option1` |
| `START_TASK_ITEM_INTERACTION` | `i3` | `section` | 0 to 3, one of the group's four parts (`+0x5BAA230`, `+0x1DB2AE0`) |
|  | `i4` | `value270` | -1 to 7, kept at `+0x270` of the part (`+0x1DB2AE0`) |
| `STOP_SCRIPTED_CONVERSATION` | `p1` | `option1` | sets the conversation's bit 0x40 at `+0x218` (`+0x1CF05D0`) |
|  | `p2` | `option2` | true works out where the running line is first (`+0x1CF05D0`) |
| `_STOP_ALL_SCRIPTED_CONVERSIONS` | `p0` | `onlyThisScript` | true: only the conversations the calling script started (`+0x4C10CA0`: its id; `+0x5A507B0` compares it) |
|  | `p1` | `option1` | as in `STOP_SCRIPTED_CONVERSATION` |
|  | `p2` | `option2` | as in `STOP_SCRIPTED_CONVERSATION` |
| `USE_FOOTSTEP_SCRIPT_SWEETENERS` | `p1` | `value70` | one byte at `+0x70` of the ped's footsteps, -1 for none (`+0x156ADC0`) |
| `_ADD_BLACKBOARD_BOOL` | `i0` | `blackboard` | the outer key of the script blackboards (`+0x2F71E10`) |
|  | `i1` | `key` | the key in that blackboard |
| `_ADD_BLACKBOARD_DATA_ARRAY` | `i0` | `blackboard` | as in `_ADD_BLACKBOARD_BOOL` (`+0x2F71E10`) |
|  | `i1` | `key` | the key in that blackboard |
| `_ADD_BLACKBOARD_HASH` | `i0` | `blackboard` | as in `_ADD_BLACKBOARD_BOOL` (`+0x2F71E10`) |
|  | `i1` | `key` | the key in that blackboard |
| `_REMOVE_BLACKBOARD_VALUE` | `i0` | `blackboard` | the outer key (`+0x2F72E20`) |
|  | `i1` | `key` | the key in that blackboard |
| `_TRY_GET_BLACKBOARD_BOOL` | `i0` | `blackboard` | the outer key (`+0x2F736A0`) |
|  | `i1` | `key` | the key in that blackboard |
| `_TRY_GET_BLACKBOARD_DATA_ARRAY` | `i0` | `blackboard` | the outer key (`+0x2F736A0`) |
|  | `i1` | `key` | the key in that blackboard |
| `_TRY_GET_BLACKBOARD_HASH` | `i0` | `blackboard` | the outer key (`+0x2F736A0`) |
|  | `i1` | `key` | the key in that blackboard |
| `_ADD_ITEM_TO_AI_GROUP_SECTION` | `i2` | `section` | 0 to 3, one of the group's four parts (`+0x599A920`, `+0x599A9B0`) |
|  | `ref1` | `item` | a tagged value of the script: the first byte says its kind (`+0x1A7C3E0`) |
| `_ADD_MEMBER_TO_AI_GROUP` | `i1` | `slot` | the member's place, which must be free; -1 for the next one (`+0x5B93120`) |
|  | `entity2` | `ped:Ped` | taken as a ped (`+0x526E340`) |
| `_ADD_RADIO_STATION_TRACK_LIST` | `b2` | `option1` | handed to the station's list builder (`+0x2460D90`) |
|  | `b3` | `option2` | handed to the same |
| `_ADD_SCRIPTED_MUSIC_CALLBACK` | `i0` | `value18` | `+0x18` of the listener (`+0x864100`) |
| `_APPLY_AUDIO_SETTINGS_TO_ENTITY` | `b2` | `useSharedOwner` | whose change it is: false the calling script's own number, true one all share (`+0x19770A0`) |
| `_CHANGE_ENTITY_RADIO_STATION` | `b3` | `useSharedOwner` | as in `_APPLY_AUDIO_SETTINGS_TO_ENTITY` (`+0x19770A0`) |
| `_SET_ENTITY_RADIO_VOLUME` | `b2` | `useSharedOwner` | the same (`+0x19770A0`) |
| `_TURN_ENTITY_RADIO_OFF` | `b1` | `useSharedOwner` | the same (`+0x19770A0`) |
| `_TURN_ENTITY_RADIO_ON` | `b1` | `useSharedOwner` | the same (`+0x19770A0`) |
| `_TURN_LOCAL_PLAYER_RADIO_OFF` | `b0` | `useSharedOwner` | the same (`+0x19770A0`) |
| `_TURN_PLAYER_RADIO_OFF` | `b0` | `useSharedOwner` | the same (`+0x19770A0`) |
| `_TURN_PLAYER_RADIO_ON` | `b0` | `useSharedOwner` | the same (`+0x19770A0`) |
| `_AUDIO_ASSET_CREATE` | `i0` | `value28` | `+0x28` of the asset (`+0x4C0FAE0`) |
|  | `i1` | `assetId` | an asset with the same id is used again (`+0x4C0FAE0`) |
|  | `b2` | `flag78` | the byte `+0x78` of the asset |
| `_AUDIO_ASSET_ITEM_CREATE` | `i0` | `asset` | the asset's number, below 16 (`+0x4C0FA40`) |
|  | `i1` | `itemId` | kept at `+0x10` of the item (`+0x4864D90`) |
|  | `b2` | `reuseExisting` | true: an item with the same id of the same asset is given back; false always makes one (`+0x4864D90`) |
|  | `b3` | `flag30` | the byte `+0x30` of the item, also set by the asset's own `flag78` |
| `_AUDIO_SOUNDBANK_CREATE` | `i0` | `soundbankId` | a bank with the same id is used again (`+0x4C0EA10`) |
|  | `b1` | `flag41` | the byte `+0x41` of the bank |
| `_AUDIO_SOUNDBANK_SOUND_CREATE` | `i1` | `soundId` | a sound of the bank with the same id is found again (`+0x4862A20`) |
|  | `ref2` | `params` | an object of the script, 0 for none |
| `_AUDIO_SOUNDBANK_SOUND_PLAY` | `ref1` | `params` | an object of the script, 0 for none |
| `_AUDIO_SOUND_SET_SOUND_CHANGE_SOUND` | `i1` | `changeSound` | `+0x7C` of the sound (`+0x4862C30`); named by the native, which sets nothing else |
| `_CHECK_PED_VEHICLE_STATE` | `i1` | `state` | compared with the state at `+0xAD0` of the ped's vehicle data, or its last queued one (`+0x4C0E320`) |
| `_CLEAR_DIALOGUE_HISTORY` | `i0` | `value04` | entries with this number at `+0x4` are cleared (`+0x2AA7230`) |
| `_CREATE_ASYNC_PED_INSIDE_VEHICLE` | `i2` | `seat` | -1 the driver's, 0 on the others: checked against the vehicle's seats and free (`+0x4C0CC00`) |
|  | `b3` | `option1` | handed to the ped's creation (`+0x4C0CC00`) |
|  | `b4` | `option2` | the same |
|  | `b5` | `option3` | the same |
| `_CREATE_NEW_SCRIPTED_CONVERSATION_WITH_HASH` | `i1` | `value198` | `+0x198` of the conversation (`+0x2A96310`) |
| `_DO_AI_GROUP_CLEANUP` | `ref0` | `group` | 16 bytes, the group's handle; emptied afterwards (`+0x58061D0`) |
|  | `b1` | `option1` | how each member leaves (`+0x1A987A0`) |
| `_EMPTY_AI_GROUP` | `b1` | `option1` | as in `_DO_AI_GROUP_CLEANUP` (`+0x1A987A0`) |
| `_GET_ENTITY_RADIO_IS_ON` | `b1` | `switchOnly` | true: only whether it is switched on; false: it must also be playing (`+0x58CBD30`) |
| `_GET_PLAYER_RADIO_STATION_HAS_STARTED` | `b0` | `switchOnly` | as in `_GET_ENTITY_RADIO_IS_ON` (`+0x4C07F20`) |
| `_IS_ENTITY_AUDIO_EMITTER_ENABLED` | `i1` | `emitterId` | 0 the entity's first emitter, else compared with each one's id (`+0x4875650`) |
| `_SET_ENTITY_AUDIO_EMITTER_ENABLED` | `i1` | `emitterId` | the same (`+0x48755D0`) |
| `_IS_SCRIPT_AUDIO_BANK_LOADED` | `i0` | `audioBank` | compared with each registered bank's (`+0x2F71D10`) |
| `_PLAY_PED_AMBIENT_SPEECH_FROM_ENTITY_NATIVE` | `any1` | `speechParams` | the object the other speech natives take (`+0x2AAA9E0`) |
| `_PUSH_AMBIENT_EMITTER_RADIO_OVERRIDE` | `any1` | `radioOverride` | the settings all four of these natives take (`+0x1976F80`) |
| `_PUSH_ENTITY_RADIO_OVERRIDE` | `ref1` | `radioOverride` | the same (`+0x1976F80`) |
| `_PUSH_LOCAL_PLAYER_RADIO_OVERRIDE` | `any0` | `radioOverride` | the same (`+0x1976F80`) |
| `_PUSH_PLAYER_RADIO_OVERRIDE` | `any0` | `radioOverride` | the same (`+0x1976F80`) |
| `_QUEUE_LAW_REPORT_INCIDENT_AT_COORDS` | `i3` | `wantedLevel` | 1 to 6, each its own report (`+0x4C05370`); a script gives `GET_PLAYER_WANTED_LEVEL` |
| `_QUEUE_LAW_REPORT_WITNESS_AT_COORDS` | `i3` | `wantedLevel` | the same (`+0x4C04B70`) |
| `_QUEUE_LAW_REPORT_PED` | `b1` | `option1` | picks one of two reports (`+0x4C05220`) |
| `_REGISTER_ANIM_SCENE_BY_NAME` | `ref1` | `name` | an object of the script |
| `_REGISTER_TIMED_AUDIO_SCENE` | `i2` | `value20` | `+0x20` of the entry; without a duration it must not be 0 (`+0x2F711B0`) |
| `_SET_PLAYER_FOLLOWER_AUDIO_ENTITY` | `f1` | `value128` | `+0x128` of the player's sounds (`+0x40F2160`) |
|  | `f2` | `value12C` | `+0x12C` |
| `_SPEECH_EVENT_ADD_SCRIPT_OVERRIDE` | `i1` | `value04` | `+0x4` of the event's override (`+0x2AAA050`) |
|  | `b2` | `flag0C` | the byte `+0xC` of the override |
| `_START_AUDIO_SCENE_BY_HASH` | `b1` | `flag08` | the byte `+0x8` of the scene's entry (`+0x1416DB0`) |

## Batch 3: the player

### PLAYER

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `CHANGE_PLAYER_PED` | `b4` | `option4` | false also resets something on the old ped, true leaves it out (`+0x284A940`) |
| `GET_PLAYER_INTERACTION_TARGET_ENTITY` | `p2` | `option2` | true takes the target from another place than false (`+0x20F4C30`) |
|  | `p3` | `option3` | a second choice of the same function (`+0x20F4C30`) |
| `IS_PLAYER_TARGETTING_ENTITY` | `p2` | `option2` | true tests the player's targeting state first (`+0x501BB20`, `+0x45157A0`) |
| `REPORT_POLICE_SPOTTED_PLAYER` | `i1` | `incident` | the incident's number; 0 the running one (`+0x3E97550`) |
| `_REQUEST_POLICE_SPAWN_AT_COORDS` | `vec1` | `direction` | made one long before it is used, and must not be 0 (`+0x2F38E10`) |
|  | `i2` | `key2` | a key looked up in a sorted table (`+0xFF260`); what the table holds was not found |
|  | `i4` | `incident` | the incident's number; 0 the running one (`+0x3E97550`) |
|  | `b5` | `option5` | the last choice handed to `+0x3E974A0` |
| `SET_CLOUD_SETTINGS_OVERRIDE` | `i0` | `value0` | kept as it is in one global number (`+0x2371FB0`); a script gives the season's day plus a number |
| `SET_PLAYER_FORCED_AIM` | `p3` | `value13D4` | `+0x13D4` of the player's targeting (`+0x4510B10`); the scripts give -1 |
|  | `b4` | `flag13D0` | the byte `+0x13D0` (`+0x351A0D0`) |
|  | `p4` | `flag13D2` | the byte `+0x13D2` (`+0x351A0D0`) |
| `_SET_PLAYER_COOPERATE_PROMPT_THIS_FRAME` | `b2` | `flag13D0` | the byte `+0x13D0`, as in `SET_PLAYER_FORCED_AIM` (`+0x352E610`) |
|  | `b3` | `flag13D2` | the byte `+0x13D2` (`+0x352E610`) |
| `SET_PLAYER_MODEL` | `p2` | `flag10` | the byte `+0x10` of the queued change (`+0x451BDA0`) |
| `SET_PLAYER_TARGETING_MODE` | `b1` | `option1` | true also calls `+0x3508030` with the mode (`+0x35333B0`) |
| `SIMULATE_PLAYER_INPUT_GAIT` | `p4` | `flagE3C` | the byte `+0xE3C` of the player's input (`+0x40F7ED0`) |
|  | `p5` | `flagE3E` | the byte `+0xE3E` (`+0x40F7ED0`) |
| `START_PLAYER_TELEPORT` | `b3` | `option1` | the first of five choices of the teleport (`+0x1C2D3A0`) |
|  | `b4` | `option2` | the second (`+0x1C2D3A0`) |
|  | `p5` | `option3` | the third (`+0x1C2D3A0`) |
|  | `p6` | `option4` | the fourth (`+0x1C2D3A0`) |
|  | `p7` | `option5` | the fifth (`+0x1C2D3A0`) |
| `SUPPRESS_CRIME_THIS_FRAME` | `p2` | `value0A` | how many places the entry has, up to 8 (`+0x3E94F40`, `+0x3020200`); what fills them was not found |
|  | `p3` | `value16` | `+0x16` of the entry; not above the number before it |
|  | `p4` | `value18` | `+0x18` of the entry; the scripts give -1 |
| `_ADD_PLAYER_DISCOVERABLE_SUPPRESSION` | `any1` | `discoverable:Hash64` | compared whole, 64 bits, with each entry (`+0x2845F40`) |
|  | `i2` | `kind` | the entry's second key (`+0x2845F40`) |
| `_ADD_TO_PLAYER_ALT_LIST` | `any1` | `discoverable:Hash64` | as in `_ADD_PLAYER_DISCOVERABLE_SUPPRESSION` (`+0x2845F40`) |
|  | `i2` | `kind` | the entry's second key |
| `_REMOVE_PLAYER_DISCOVERABLE_OVERRIDE` | `any1` | `discoverable:Hash64` | compared whole, 64 bits (`+0x2847570`) |
|  | `i2` | `kind` | the entry's second key (`+0x2847570`) |
| `_REMOVE_PLAYER_DISCOVERABLE_SUPPRESSION` | `any1` | `discoverable:Hash64` | compared whole, 64 bits (`+0x2847570`) |
|  | `i2` | `kind` | the entry's second key (`+0x2847570`) |
| `_GET_HAS_PLAYER_DISCOVERED_CHARACTER_NAME_SP` | `p1` | `kind` | 0 to 6: which of the player's seven tables of discovered things (`+0x1C47620`) |
| `_GET_IS_DISCOVERED_CHARACTER_NAME_KNOWN` | `i1` | `kind` | 0 to 6, the same seven tables (`+0x1C47560`) |
| `_MARK_DISCOVERABLE_DISCOVERED` | `i1` | `kind` | 0 to 6, the same (`+0x1C47620`) |
| `_MARK_DISCOVERABLE_KNOWN` | `i1` | `kind` | 0 to 6, the same (`+0x1C47620`) |
| `_SET_PLAYER_HAS_DISCOVERED_CHARACTER_NAME_SP` | `p1` | `kind` | 0 to 6, the same (`+0x1C47620`) |
|  | `b3` | `option3` | true: when it was not discovered before, `+0x2846870` is told too (`+0x161FCF0`) |
|  | `b4` | `option4` | true: `+0x2846870` is told in any case |
| `_GET_DISCOVERABLE_NAME_STRING_FOR_ENTITY` | `b1` | `option1` | two ways of making the name (`+0x2846180`) |
| `_ADD_PLAYER_INTERACTIVE_FOCUS_AREA_ON_ENTITY` | `hash2` | `preset:Hash` | the focus preset's key (`+0x361F450`) |
|  | `b5` | `option5` | two ways of making the area (`+0x5E54040`) |
|  | `vec6` | `vector6` | only used when it is not 0 (`+0x451AD00`) |
|  | `entity2` | `otherEntity` | a second entity the focus is given (`+0x451AD00`) |
|  | `i8` | `focusKey` | a focus with the same key is replaced; 0 takes one key all share (`+0x361EAF0`) |
|  | `f9` | `float9` | handed to the new focus (`+0x361EA60`) |
|  | `vec10` | `vector10` | a turn, only used when it is not 0 (`+0x96B6E0`) |
| `_ADD_PLAYER_INTERACTIVE_FOCUS_TARGET_AT_COORDS` | `i2` | `preset` | looked up in the sorted list of focus presets (`+0x3622F00`) |
|  | `vec3` | `anchorCoords` | used when no anchor entity is given and it is not 0 (`+0x451A7D0`) |
|  | `entity` | `anchorEntity` | the entity the focus hangs on, before the coordinates (`+0x451A7D0`) |
|  | `i5` | `focusKey` | a focus with the same key is replaced; 0 takes one key all share (`+0x361EAF0`) |
|  | `f6` | `float6` | handed to the new focus (`+0x361F040`) |
| `_ADD_PLAYER_INTERACTIVE_FOCUS_TARGET_ON_ENTITY` | `i2` | `preset` | looked up in the sorted list of focus presets (`+0x3622F00`) |
|  | `vec3` | `anchorCoords` | used when no anchor entity is given and it is not 0 (`+0x451A7D0`) |
|  | `entity2` | `anchorEntity` | the entity the focus hangs on, before the coordinates (`+0x451A7D0`) |
|  | `i5` | `focusKey` | a focus with the same key is replaced; 0 takes one key all share (`+0x361EAF0`) |
| `_UPDATE_PLAYER_INTERACTIVE_FOCUS_PRESET` | `i3` | `focusKey` | 0 takes the key all share (`+0x450CD70`) |
| `_ADD_RELATIONSHIP_SCRIPT_EVENT` | `hash0` | `event:Hash` | two of them have a path of their own, the others are looked up (`+0x2852360`) |
|  | `i1` | `amount` | added to the event's running number (`+0x51CCF40`) |
| `_ALTER_PLAYER_ACTION_SET_CONTEXT` | `i7` | `value5C` | `+0x5C` of the action, beside the context at `+0x58` (`+0x36D1CA0`) |
| `_CHANGE_PLAYER_PERSCHAR_ASYNC` | `b1` | `option1` | the first of three choices of the change (`+0x284AA10`) |
|  | `b2` | `option2` | the second (`+0x284AA10`) |
|  | `b3` | `option3` | the third, as `option4` of `CHANGE_PLAYER_PED` (`+0x284A940`) |
| `_GET_LOCAL_PLAYER_INTERACTIVE_FOCUS_EXISTS` | `i0` | `focus` | the number the focus natives give back, checked against those given out (`+0xAE4920`) |
| `_GET_PLAYER_FITNESS_LEVEL_ENTRY` | `i0` | `fitnessStat` | the key of the fitness table (`+0x2B311A0`) |
|  | `i1` | `value1` | 0 to 3, each a way of its own to pick the entry (`+0x2B311A0`) |
|  | `i2` | `value2` | the number that way uses |
| `_GET_PLAYER_FITNESS_LEVEL_VALUE` | `i0` | `fitnessStat` | the key of the fitness table (`+0x2B31490`) |
|  | `i1` | `points` | compared with the least each level needs (`+0x2B31490`) |
| `_GET_PLAYER_FITNESS_TABLE_ENTRY_BY_ID` | `i0` | `fitnessStat` | the key of the fitness table (`+0x2B313B0`) |
|  | `i1` | `entryId` | compared with the first number of each entry (`+0x2B313B0`) |
| `_GET_PLAYER_FITNESS_TABLE_ENTRY_BY_LEVELS` | `i0` | `fitnessStat` | the key of the fitness table (`+0x2B312C0`) |
|  | `i1` | `value10` | compared with each entry's `+0x10` (`+0x2B312C0`) |
|  | `i2` | `value14` | compared with each entry's `+0x14` |
| `_HAS_PLAYER_STORED_CURRENT_VEHICLE` | `b0` | `option0` | handed to `+0x3D62DF0` |
| `_IS_INTERACTION_READY` | `b1` | `option1` | handed to the shared check (`+0x5071430`) |
| `_IS_IN_AMBIENT_SPAWN_GROUP_AREA` | `b1` | `ignoreHeight` | true: the area's own height takes the place of the given one (`+0x5206B00`) |
| `_IS_STORED_ROUTE_TO_BLIP` | `i0` | `routeKind` | 0 or another number: two routes kept apart (`+0x45155B0`) |
|  | `b2` | `option2` | true also looks at the first of the two lists of the route (`+0x28239C0`) |
|  | `b3` | `option3` | handed to the test of that list (`+0x1B602E0`) |
| `_IS_STORED_ROUTE_TO_COORD` | `i0` | `routeKind` | as in `_IS_STORED_ROUTE_TO_BLIP` (`+0x4515530`) |
|  | `b2` | `option2` | as in `_IS_STORED_ROUTE_TO_BLIP` |
|  | `b3` | `option3` | as in `_IS_STORED_ROUTE_TO_BLIP` |
| `_PLAYER_ADD_ROUTE_TO_BLIP` | `i0` | `routeKind` | 0 or 1, nothing happens for others (`+0x4514C60`) |
|  | `i1` | `blip:Blip` | looked up as a blip (`+0x92EA70`) |
| `_PLAYER_ADD_ROUTE_TO_COORD` | `i0` | `routeKind` | 0 or 1 (`+0x4514BA0`) |
| `_UNLOCK_BLIP_FROM_LOCATION` | `i0` | `blip:Blip` | found among the blips by its number (`+0x2823AC0`) |
|  | `i1` | `location` | taken out of the blip's own list (`+0x2823240`) |
| `_NOTIFY_LOCAL_PLAYER_OF_COORDS_AND_HEADING` | `b1` | `option1` | true asks `+0x3AA56C0` for the point, false works it out (`+0x39AAF40`) |
|  | `i3` | `value35BD4` | `+0x35BD4` of the player's camera data (`+0x39AAF40`); the scripts give -1 |
| `_PLAYER_GET_ITEM_EFFECTS` | `i0` | `item` | the item's key (`+0x33397F0`) |
| `_REFRESH_SCRIPT_AREA_STATE` | `b1` | `option1` | kept with the area's entry (`+0x3B45320`) |
| `_REGISTER_ENTITY_FOCUS_TARGET` | `ref0` | `params` | a block with an entity, two numbers and a flag (`+0x5E53BB0`) |
| `_REGISTER_ENTITY_INTERACTION` | `ref0` | `params` | the interaction's block (`+0x5BEE410`) |
|  | `ref1` | `promptParams` | a second block, read after it (`+0x5BEE630`) |
| `_REGISTER_GENERIC_INTERACTIVE_FOCUS` | `any0` | `params` | a block with a point, numbers and flags (`+0x1BE4E80`) |
| `_REGISTER_WORLD_TRIGGER_FROM_STRUCT` | `any0` | `params` | the trigger's block (`+0x5A7D590`) |
| `_REGISTER_INTERACTION_GROUP` | `vec3` | `vector3` | another way is taken when it is 0 (`+0x4513E70`) |
|  | `b4` | `option4` | two ways of making the area (`+0x5430D40`) |
|  | `b5` | `option5` | true also registers it with `+0x36D47F0` |
|  | `i6` | `value6` | not 0: the entity is asked for the part with this number (`+0x1028F90`) |
|  | `b7` | `option7` | true registers it a second time (`+0x4513E70`) |
|  | `b8` | `option8` | handed to `+0x36D47F0` |
| `_REGISTER_STANDALONE_INTERACTION` | `i0` | `nameHash` | the interaction's key; must not be 0 nor one of the game's own (`+0x36E7620`) |
|  | `vec3` | `vector3` | another way is taken when it is 0 (`+0x45137E0`) |
|  | `b4` | `option4` | two ways of making the area (`+0x5430D40`) |
|  | `b5` | `option5` | true also calls `+0x417E80` |
|  | `i6` | `value6` | not 0: the entity is asked for the part with this number (`+0x1028F90`) |
|  | `b7` | `option7` | handed to `+0x417E80` |
| `_REGISTER_TRACKED_SUBSCRIPTION` | `i0` | `key0` | the outer key of the tracked lists (`+0x1731E30`) |
|  | `i1` | `key1` | the inner key |
| `_UNREGISTER_TRACKED_SUBSCRIPTION` | `i0` | `key0` | as in `_REGISTER_TRACKED_SUBSCRIPTION` (`+0x15A8340`) |
|  | `i1` | `key1` | the inner key |
| `_UNREGISTER_TRACKED_CALLBACK` | `i0` | `key0` | compared with each tracked callback's first number (`+0x29E5D10`) |
|  | `i1` | `key1` | compared with its second |
| `_REMOVE_AMBIENT_PEDS_IN_VOLUME` | `i1` | `flags1` | 29 bits (`+0x4513280`); which ped each stands for was not found |
|  | `i2` | `key2` | 0, or a key looked up in a list (`+0x50F80C0`) |
| `_SET_AMBIENT_PED_FILTER` | `i0` | `flags0` | 29 bits, kept in one global number (`+0x24A66B0`) |
|  | `i1` | `flags1` | 29 bits, kept in the next |
|  | `i2` | `key2` | 0, or a key looked up in the list `_REMOVE_AMBIENT_PEDS_IN_VOLUME` uses (`+0x50F80C0`) |
|  | `f5` | `float5` | kept with the filter (`+0x24A66B0`) |
| `_REQUEST_OUTFIT_FOR_BODY_TYPE_FROM_KIT` | `i2` | `variant` | 0 takes the variant with the hash of `base` (`+0x1A67930`) |
|  | `b3` | `option3` | true asks for all four parts at once (`+0x3E99700`) |
| `_REQUEST_OUTFIT_FOR_PED_FROM_KIT` | `i2` | `variant` | as in `_REQUEST_OUTFIT_FOR_BODY_TYPE_FROM_KIT` (`+0x1A67930`) |
| `_REQUEST_OUTFIT_FROM_MODEL` | `i1` | `outfit` | looked up among the model's own outfits (`+0x27946F0`, `+0xDDDF80`) |
| `_REQUEST_OUTFIT_FROM_PED` | `i1` | `outfit` | looked up among the ped's model's outfits (`+0x27946F0`, `+0xDDDF80`) |
| `_REQUEST_OUTFIT_HASH_FOR_BODY_TYPE` | `b2` | `option2` | true asks for all four parts at once (`+0x3E97F80`) |
| `_REQUEST_SCRIPT_TAG_ENTRY` | `i0` | `key0` | the entry's first key (`+0x29E7EC0`) |
|  | `i1` | `key1` | the entry's second key |
|  | `b3` | `flag0C` | the byte `+0xC` of the entry |
|  | `b4` | `flag0D` | the byte `+0xD` of the entry |
| `_REVOKE_SCRIPT_TAG_ENTRY` | `i0` | `key0` | as in `_REQUEST_SCRIPT_TAG_ENTRY` (`+0x29E80C0`) |
|  | `i1` | `key1` | the entry's second key |
| `_SET_CRIME_INCIDENT_DISPATCH_FLAGS` | `b2` | `toggle` | true sets the flags, false clears them (`+0x3E96790`) |
|  | `b3` | `force` | false does nothing when the incident's own test (`[+0x88]`) says yes, true leaves the test out (`+0x3E96790`) |
| `_SET_DRIVE_ARTICULATED_JOINT` | `f3` | `value08` | `+0x8` of the joint's drive (`+0x3BE5290`) |
|  | `f4` | `value0C` | `+0xC` of the drive |
| `_SET_OUTCOME_COOLDOWN_FOR_INSTANCE` | `any0` | `params` | a block with the area, an entity and the time (`+0x4511C60`) |
| `_SET_PHOTO_MODE_FILTER_SETTINGS` | `i1` | `value428` | above 0 it is kept at `+0x428` (`+0x3224290`); the script gives 0 |
| `_SET_PLAYER_ACTION_LABEL_FOR_HASH` | `any1` | `label` | an object of the script |
|  | `i2` | `value08` | `+0x8` of the label's entry (`+0x45118B0`) |
|  | `i3` | `value20` | `+0x20` of the entry; the script gives 0 |
| `_SET_PLAYER_ACTION_PROMPT_HOLD_TIMING` | `i1` | `value08` | `+0x8` of the prompt's hold mode, the time before it (`+0x45115F0`); the script gives 0 |
| `_SET_PLAYER_ACTION_PROMPT_INPUT_TIMING` | `i1` | `value08` | `+0x8` of the prompt's mode (`+0x4511580`); the scripts give 1000 and 3000 |
|  | `i2` | `value0C` | `+0xC` of the mode; the scripts give 5000 and 10000 |
| `_SET_PLAYER_ACTION_PROMPT_KEY_MASH_PARAMS` | `i1` | `value08` | `+0x8` of the mash mode (`+0x45113B0`); the scripts give 20 and 13 |
|  | `f2` | `value0C` | `+0xC` of the mode |
|  | `f3` | `value10` | `+0x10` of the mode |
|  | `i4` | `value1C` | `+0x1C` of the mode; the scripts give 700 and 800 |
|  | `f5` | `value20` | `+0x20` of the mode |
| `_SET_PLAYER_ACTION_PROMPT_KEY_RHYTHM_PARAMS` | `i1` | `value08` | `+0x8` of the rhythm mode (`+0x4511300`); the scripts give 40 and 6 |
|  | `f2` | `value0C` | `+0xC` of the mode |
|  | `f3` | `value20` | `+0x20` of the mode |
| `_SET_PLAYER_ACTION_PROMPT_RADIAL_PROGRESS` | `b1` | `flag93C` | the byte `+0x93C` of the prompt (`+0x45110B0`) |
|  | `f2` | `value940` | `+0x940` of the prompt |
|  | `b3` | `flag944` | the byte `+0x944` |
|  | `f4` | `value948` | `+0x948` of the prompt |
| `_SET_PLAYER_ACTION_PROMPT_SLOT_HASH` | `i1` | `value0` | the first number of the new slot entry (`+0x36CFE30`) |
|  | `i2` | `value4` | its second |
| `_SET_PLAYER_ACTION_TARGET_AT_COORDS` | `any2` | `values2C:Hash64` | two numbers: the upper half goes to `+0x2C` of the target, the lower to `+0x30` (`+0x36D8890`) |
| `_SET_PLAYER_ACTION_TARGET_ENTITY` | `any2` | `values2C:Hash64` | two numbers, as in `_SET_PLAYER_ACTION_TARGET_AT_COORDS` (`+0x36D6690`) |
| `_SET_PLAYER_AUTOPILOT_DISABLED` | `b0` | `disabled` | one bit of the player's flags (`+0x4510EC0`) |
|  | `b1` | `option1` | true also acts on the autopilot that is running (`+0x4A11C30`) |
| `_SET_PLAYER_HEALTH_BOOST_ACTIVE` | `b1` | `active` | true makes the boost, false only changes one that exists (`+0x4510A60`) |
|  | `b2` | `option2` | handed on with it (`+0x4510A60`) |
| `_SET_PLAYER_SPECIAL_ABILITY_BOOST_ACTIVE` | `b1` | `active` | as in `_SET_PLAYER_HEALTH_BOOST_ACTIVE` (`+0x45103C0`) |
|  | `b2` | `option2` | the same second choice (`+0x44FB890`) |
| `_SET_PLAYER_STAMINA_BOOST_ACTIVE` | `b1` | `active` | as in `_SET_PLAYER_HEALTH_BOOST_ACTIVE` (`+0x4510230`) |
|  | `b2` | `option2` | the same second choice (`+0x44FB890`) |
| `_SET_PLAYER_LEAD_AND_CONVERSE_TARGET` | `ref2` | `params` | two flags are read (`+0x45108A0`) |
| `_SET_PLAYER_WALK_AND_TALK_TARGET` | `ref2` | `params` | a block of 35 bytes (`+0x450FFD0`) |
| `_SET_PLAYER_POSITION_OFFSET_FROM_VEHICLE` | `f3` | `float3` | held between 0 and an upper limit (`+0x45105A0`) |
|  | `f4` | `value46C4` | `+0x46C4` of the player (`+0x45105A0`); the scripts give 200 and 0 |
| `_SET_PLAYER_WORLD_TRIGGER_TARGET` | `i0` | `worldTrigger` | the trigger's key (`+0x282D910`) |
|  | `ref1` | `target` | a block with a kind and an entity (`+0x450FEE0`) |
| `_SET_SNEAK_NOISE_MULTIPLIERS` | `f1` | `value1464` | `+0x1464` of the player (`+0x450FD60`) |
|  | `f2` | `value1468` | `+0x1468` of the player |
| `_SET_TENSION_OVERRIDE` | `b2` | `flag180` | the byte `+0x180` beside the tension (`+0x450FAE0`) |
| `_SET_TIME_OF_LAST_ARREST_OR_DEATH` | `b0` | `arrest` | true sets the first of the two times, false the second (`+0x5F183E0`); the script gives whether what happened has the hash of `arrest` |
| `_SET_VEHICLE_TYPES_SUPPRESSED` | `any0` | `vehicleTypes` | a list of the script: count, item size, items (`+0x450F8E0`) |
| `_START_PLAYER_SWITCH_SCENE` | `any0` | `params` | a block with an entity and a number (`+0x450F5E0`) |
| `_SUBSCRIBE_PED_TO_INTERACTIVE_FOCUS` | `b1` | `option1` | handed to `+0x450F5C0`; the scripts give both |
| `_TRIGGER_PLAYER_STORED_VEHICLE_REQUEST` | `any0` | `params` | a number and two flags (`+0x450F560`) |
| `_TRY_GET_LOCATION_DISPLAY_INFO` | `i1` | `state` | the location's state, one byte, picks the entry (`+0x450DFF0`); the script gives `_GET_CONTENT_LOCATION_STATE` |
| `_TRY_GET_LOCATION_ZONE_DISPLAY_INFO` | `i1` | `state` | the same (`+0x450D6E0`) |
| `_UI_PROMPT_SET_PLAYER_PED_MODE` | `b1` | `flag35C15` | the byte `+0x35C15` of the ped's input data (`+0x39AA7F0`) |
| `_UNLINK_ENTITY_FOCUS_TARGET` | `i0` | `focusTarget` | the number `_REGISTER_ENTITY_FOCUS_TARGET` gives (`+0xAE5D10`) |
| `_UNLINK_INTERACTIVE_FOCUS` | `any0` | `focus` | the number the focus natives give; set to 0 (`+0x11A3EA0`) |

## Batch 4: scripts, data, phone, pad and what was left

### SCRIPT

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `BG_DOES_LAUNCH_PARAM_EXIST` | `i0` | `index` | the place in the list of background scripts (`+0x2F5AAA0`) |
|  | `i1` | `param` | the parameter's key, asked of that script |
| `BG_GET_LAUNCH_PARAM_VALUE` | `i0` | `index` | the place in the list of background scripts (`+0x2F5AAA0`) |
|  | `i1` | `param` | the parameter's key, asked of that script |
| `_CLEAR_SCRIPT_SIGNAL` | `i1` | `subKey` | the lower half of the signal's 64-bit key, the hash being the upper (`+0x29D13B0`); the scripts give 0 |
| `_DEQUEUE_SCRIPT_SIGNAL` | `i1` | `subKey` | the same (`+0x29CD460`) |
| `_HAS_SCRIPT_SIGNAL` | `i1` | `subKey` | the same (`+0x29CDFC0`) |
| `_PEEK_SCRIPT_SIGNAL` | `i1` | `subKey` | the same (`+0x29CD460`) |
| `_CREATE_SCRIPT_ARGUMENT_PACKET` | `any0` | `argument` | an object of the script (`+0x29CED60`) |
|  | `b1` | `flag51` | the byte `+0x51` of the packet (`+0x29CED60`) |
|  | `i2` | `value40` | `+0x40` of the packet |
| `_EVICT_IPL_HASH` | `ipl` | `ipl:Hash64` | compared whole, 64 bits (`+0x13D6380`), as `REQUEST_IPL_HASH`'s key |
| `_GET_SCRIPT_TYPE_FROM_ID` | `scriptId` | `scriptId:Hash64` | compared whole, 64 bits, with each type's id (`+0x3DDFC50`) |
| `_FIND_SCRIPT_HANDLER` | `i0` | `handler` | compared with each registered handler's key (`+0x1456480`) |
|  | `any1` | `outValue0` | one number, -1 when there is none (`+0x1456480`) |
| `_FIND_SCRIPT_HANDLER_THREAD` | `i0` | `handler` | compared with each registered handler's key (`+0x5505AE0`) |
| `_FIND_SCRIPT_HANDLER_THREADS` | `i0` | `key0` | the outer key of the handler lists (`+0x16B7720`) |
|  | `i1` | `key1` | the inner key |
|  | `any3` | `outThreads` | a count, then the entries (`+0x16B7720`) |
| `_FIND_SCRIPT_HANDLER_WITH_CALLBACK` | `i0` | `handler` | as in `_FIND_SCRIPT_HANDLER` (`+0x1456480`) |
|  | `any1` | `callback` | compared with each handler's callback |
|  | `any2` | `outValue0` | one number, -1 when there is none |
| `_FORCE_RESET_ROBBERY_SITE` | `b1` | `option1` | the first of three choices of the reset (`+0x18C7190`) |
|  | `b2` | `option2` | the second (`+0x18C7190`) |
|  | `b3` | `option3` | the third; true also uses the site's own place (`+0x18C7190`) |
| `_GET_ENTITY_FIXTURE_CONTENTS` | `i1` | `fixtureKind` | which of the site's lists of fixtures (`+0x17AC7D0`; `+0x55D640` picks the list by it) |
|  | `i2` | `index` | the fixture's place in that list |
| `_GET_ENTITY_FIXTURE_TYPE_COUNT` | `hash0` | `siteHash:Hash` | the robbery site's key (`+0x194DF00`) |
|  | `i1` | `fixtureKind` | 0 to 16, which list's count is given back (`+0x194DF70`) |
| `_GET_FIXTURE_ROBBERY_INFO` | `hash0` | `siteHash:Hash` | the robbery site's key (`+0x190FD20`) |
|  | `i1` | `index` | the fixture's place in the site's list (`+0x55D640`) |
| `_GET_NEAREST_ROBBERY_SITE` | `b2` | `option2` | true leaves out sites whose state (`+0x18C`) isn't 1 (`+0x446CE20`) |
|  | `b3` | `option3` | true looks through the seven sites that are loaded, false through others (`+0x446CE20`) |
| `_GET_OPEN_ROBBERY_SITE_FLAG` | `i0` | `siteHash` | the robbery site's key (`+0x446CD70`) |
|  | `i1` | `flagIndex` | 0 to 3 (`+0x446CD70`) |
| `_GET_SCRIPT_AREA_PED_IS_IN` | `b1` | `option1` | true asks for the area another way (`+0x16F4D30`: `+0x4EFB2C0`), false `+0x16F4DA0` |
| `_INVOKE_SCRIPT_THREAD_METHOD` | `i0` | `threadId` | looked up among the running scripts (`+0x54BFED0`) |
|  | `i1` | `method` | the key of the method that script offers (`+0x29CD780`) |
|  | `any2` | `argument` | handed to the method |
| `_LINK_ENTITIES_TO_ROBBERY_SITE` | `b2` | `option2` | the scripts give true |
| `_REFRESH_SCRIPT_INSTANCE_TIMER` | `b1` | `clear` | true sets the time to 0, false to now (`+0x1338750`) |
| `_REGISTER_SAVE_DATA_STRUCT` | `i2` | `flags` | tested bit by bit (`+0x68B2E0`, `+0x17B6800`) |
| `_REGISTER_SAVE_DATA_WRAPPED` | `i2` | `flags` | the same (`+0x68B2E0`) |
| `_REGISTER_SCRIPT_EVENT_HANDLER` | `ref0` | `callback` | a callback of the script (`+0x1825390`) |
| `_REGISTER_SCRIPT_TIMER` | `i0` | `clock` | 1 to 8, which of the game's clocks counts (`+0x5332A70`) |
|  | `ref1` | `callback` | a callback of the script (`+0x5F2F00`) |
|  | `i3` | `value24` | `+0x24` of the timer (`+0x5F2F00`); the scripts give 0 |
| `_START_SCRIPT_TIMER` | `i0` | `clock` | 1 to 8, which of the game's clocks counts (`+0x5332A70`) |
|  | `i1` | `durationMs` | added to the clock's time now; divided by 1000 for clocks 7 and 8, which count seconds (`+0x5BD31A0`) |
|  | `any2` | `cancelToken` | the same object as other natives' cancel token (`+0x1DCE280`) |
|  | `i3` | `taskTypeToken` | the scripts give 0x8000002E, looked up as a task type (`+0x5D53770`) |
| `_SAVEGAME_IS_RESTORE_PENDING` | `ref0` | `outValue0` | one number (`+0x447F570`) |
|  | `ref1` | `outValue1` | one number (`+0x447F570`) |
| `_SERIALIZE_SCRIPT_OBJECT` | `ref0` | `object` | an object of the script |
| `_SET_PED_ROBBERY_ITEM_TASK` | `i2` | `fixtureKind` | which of the site's lists of fixtures (`+0x17AC7D0`) |
|  | `i3` | `index` | the fixture's place in that list |
|  | `entity2` | `fixture` | the fixture's own entity, when it has one (`+0x17AC740`) |
| `_SET_PROGRAM_GUID_FOR_THREAD` | `i2` | `value420` | `+0x420` of the thread (`+0x29D5F30`) |
| `_SET_ROBBERY_CONFIG_OVERRIDES` | `i0` | `siteHash` | the robbery site's key (`+0x446B3B0`) |
|  | `ref1` | `overrides` | two floats are read, at `+0x8` and `+0xC` (`+0x446B3B0`) |
| `_START_WATCHING_SCRIPT_ITEM` | `i1` | `item` | the watched item's number (`+0x29CCDA0`) |
| `_STOP_WATCHING_SCRIPT_ITEM` | `i1` | `item` | the same (`+0x29CCDA0`) |
| `_SUBMIT_SCRIPT_EVENT_TO_THREAD` | `any1` | `event` | an object of the script (`+0x447B520`) |
|  | `i2` | `threadId` | 0 the calling script's own (`+0x447B520`) |
| `_SYNC_GET_DATA_AS_OBJECT_OF_TYPE` | `i0` | `data` | the data's key (`+0x2B399C0`) |
|  | `any1` | `objectType:Hash64` | compared whole, 64 bits, with each type's id (`+0x447B2D0`) |
|  | `ref2` | `outObject` | an object of the script is written here (`+0x447B2D0`) |
| `_SYNC_GET_DATA_LIST` | `i1` | `data` | the data's key (`+0x2B247A0`) |
|  | `ref2` | `outOwner` | 8 bytes, what the list belongs to (`+0x447AFF0`) |
|  | `any3` | `outList` | where the list is, its count and the item size 8 (`+0x447AFF0`) |
| `_TAG_ACTIVATE_SCOPE_WITH_FILTER` | `i1` | `filterFlags` | bits, tested one by one with the tags (`+0x2A19690`) |
| `_TAG_CLEANUP_SCOPE_ENTITIES_WITH_FILTER` | `i1` | `filterFlags` | the same (`+0x2A19690`) |
| `_TAG_CLEANUP_SCOPE_LIST_WITH_FILTER` | `i2` | `filterFlags` | the same (`+0x1E68090`, `+0x29FA0F0`) |
| `_TAG_CLEANUP_SCOPE_REQUEST_WITH_FILTER` | `i1` | `filterFlags` | the same (`+0x2A19690`) |
| `_TAG_ARE_LIST_REQUESTS_COMPLETE` | `b2` | `option2` | two ways of counting what is still loading (`+0x2A1CB20`) |
| `_TAG_ARE_SCOPE_REQUESTS_COMPLETE` | `b1` | `option1` | handed to `+0x13D74B0` |
| `_TAG_CLEANUP_ALL_SCOPES` | `b0` | `option0` | handed to `+0x1B6C3A0` |
| `_TAG_DEACTIVATE_ALL_SCOPES` | `b0` | `option0` | the first of two choices (`+0x2A1C190`) |
|  | `b1` | `option1` | the second |
| `_TAG_DEACTIVATE_SCOPE` | `b1` | `option1` | as in `_TAG_DEACTIVATE_ALL_SCOPES` (`+0x2A1BE80`) |
|  | `b2` | `option2` | the second |
| `_TAG_FLUSH_DEACTIVATED_SCOPES` | `b0` | `option0` | handed to `+0x1B7BEC0` |
| `_TAG_GET_ALL_OF_TYPE_WITH_FILTER` | `hash0` | `type:Hash` | one of a fixed set of kinds, told apart by their hashes (`+0x2999C10`) |
| `_TAG_GET_HOLDING_LIST` | `i0` | `nameHash:Hash` | looked up among the calling script's tags (`+0x1E02A90`) |
| `_TAG_GET_NON_ENTITY_RESOURCE` | `i0` | `key0` | the tag's number |
| `_TAG_CANCEL` | `i0` | `key0` | handed to `+0x29EE840` with the calling script |
| `_TAG_GET_STATE` | `i0` | `scope` | looked up among the scopes (`+0x2A19040`) |
| `_TAG_GET_TRANSFORM` | `i1` | `scope` | looked up among the scopes (`+0x29F96F0`) |
|  | `any2` | `outCoords:Vector3*` | 16 bytes (`+0x1AC0D90`) |
|  | `any3` | `outRotation:Vector3*` | 16 bytes (`+0x1AC0D90`) |
| `_TAG_TRY_GET_TRANSFORM` | `i1` | `scope` | looked up among the scopes (`+0x29F96F0`) |
|  | `any2` | `outCoords:Vector3*` | 16 bytes (`+0x1AC0D90`) |
|  | `any3` | `outRotation:Vector3*` | 16 bytes (`+0x1AC0D90`) |
| `_TAG_IS_IN_LABEL_IN_SCOPE` | `i1` | `label:Hash` | looked up among the scope's labels (`+0x1817E90`) |
| `_TAG_REQUEST_SCOPE` | `i1` | `value14` | `+0x14` of the request; one that runs with another number is not taken for the same (`+0x1D53CB0`) |
|  | `b2` | `option2` | true also calls `+0x2A15F90` |
| `_TASK_SETUP_ROBBERY_FIXTURE` | `i1` | `key1` | 0, or a key of a sorted table (`+0x2DF62D0`) |
| `_TRIGGER_ROBBERY_ALERT_PEDS` | `any1` | `peds` | a list of the script: count, item size, items (`+0x446AC00`) |
| `_TRIGGER_ROBBERY_ITEM_EVENT` | `i1` | `fixtureKind` | which of the site's lists of fixtures (`+0x55D640`) |
|  | `i2` | `index` | the fixture's place in that list (`+0x55D640`) |
| `_TRIGGER_ROBBERY_ITEM_EVENT_WITH_ENTITY` | `i1` | `fixtureKind` | which of the site's lists of fixtures (`+0x17AC7D0`) |
|  | `i2` | `index` | the fixture's place in that list |
| `_TRIGGER_ROBBERY_SITE_PED_REACTION` | `f4` | `duration` | seconds, kept in milliseconds; below 0 leaves the time as it is (`+0x296EEA0`) |
|  | `b5` | `flag0C` | the byte `+0xC` of the reaction's entry (`+0x296EEA0`) |
| `_TRY_BEGIN_SCRIPT_INSTANCE_FOR_GUID` | `ref1` | `outInstance` | the new instance's number (`+0x1B9B970`) |
|  | `any2` | `argument` | an object of the script for the new instance |
|  | `b3` | `option3` | a choice of the check `+0x2B2D320` |
|  | `b4` | `option4` | or'ed with a flag of the instance's kind (`+0x1B9BA00`); the script asks `_IS_CURRENT_GAME_MODE_USING_AVATAR` |
| `_TRY_CHECK_SCRIPT_INSTANCE_READY` | `b1` | `option1` | the same choice as `option3` of `_TRY_BEGIN_SCRIPT_INSTANCE_FOR_GUID` (`+0x2B2D320`) |
| `_WORLD_STATE_IS_ACTIVE` | `i1` | `key1` | 0, or a key of the state's own table (`+0x5E6AE0`) |
| `_WORLD_STATE_RELEASE_REQUEST` | `i1` | `requester` | the entry with this number is taken off the state's requests (`+0x1BF2130`) |
| `_WORLD_STATE_REQUEST` | `i1` | `requester` | one entry a number: a second request with it replaces the first (`+0x1DF8350`) |
|  | `i2` | `value2` | kept with the request (`+0x1DF8350`) |
|  | `i3` | `value3` | kept with the request |

### DATABINDING

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `DATABINDING_ADD_DATA_BOOL_FROM_PATH` | `i1` | `value38` | `+0x38` of the new entry (`+0x44F93B0`) |
| `_REGISTER_OBJECT` | `i0` | `key0` | the object's key, not 0 (`+0x59D4340`) |
| `_REGISTER_TYPE_FIELD` | `ref1` | `field` | an object of the script (`+0x133BC10`) |

### DATAFILE

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_PARSEDDATA_GET_SUBNODES` | `any2` | `outNodes` | a list the script holds, filled from the count on (`+0x1663AA0`) |
|  | `ref3` | `count` | how many are in the list; raised by those added (`+0x1663AA0`) |
| `_PARSEDDATA_REQUEST_FILE_ASYNC` | `i0` | `file` | the file's key (`+0x294EFF0`) |
|  | `any1` | `cancelToken` | handed on beside the task type, as in the other async natives (`+0x192D3C0`) |
|  | `i2` | `taskTypeToken` | looked up as a task type (`+0x192D3C0`) |

### MOBILE

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_CAN_PED_ENTER_MOBILE_PHONE_STATE` | `b2` | `option2` | two ways of the check (`+0x18D5A50`) |
| `_CREATE_MOBILE_PHONE_FOR_PED` | `i2` | `state` | the phone's state, -1 for the first one: the same check as in `_CAN_PED_ENTER_MOBILE_PHONE_STATE` (`+0x18D5A50`) |
|  | `f3` | `value7C` | `+0x7C` of the phone's task, when it is not below 0 (`+0x24B2280`) |
|  | `b4` | `option4` | as `option2` of `_CAN_PED_ENTER_MOBILE_PHONE_STATE` (`+0x18D5A50`) |
|  | `any5` | `modelKey:Hash64` | looked up as a model, 64 bits (`+0xBF810`); 0 for the ped's own phone |
|  | `b6` | `option6` | a choice of the phone's creation (`+0x4C221A0`) |
| `_CYCLE_CELL_CAM_FILTER_FOR_PED` | `b1` | `flag130` | a bit of the byte `+0x130` of the phone's task (`+0x308FED0`); the scripts give both |
| `_SET_MOBILE_PHONE_TASK_STATE_FOR_PED` | `b2` | `flag2D1` | a bit of the byte `+0x2D1` of the phone's data (`+0x11C4BF0`) |
|  | `f3` | `duration` | seconds, made milliseconds; the scripts give -1 (`+0x4C18420`) |

### PAD

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_ADD_CONTROL_REQUEST` | `hash0` | `control:Hash` | looked up among the game's controls (`+0x41CA110`) |
|  | `i1` | `value1` | handed to the request (`+0x41CA200`) |
|  | `i2` | `value2` | the last number of the request (`+0x41CA020`) |
| `_ADD_CONTROL_REQUEST_THIS_FRAME` | `hash0` | `control:Hash` | looked up among the game's controls (`+0x41CA110`) |
|  | `i1` | `value1` | the last number of the request, as `value2` of `_ADD_CONTROL_REQUEST` (`+0x41CA020`) |
| `_GET_GAMEPLAY_PRESET_LAYER` | `hash0` | `preset:Hash` | compared with each preset's hash (`+0x41CAA40`) |
| `_SET_PAD_TRIGGER_EFFECT` | `hash1` | `key1:Hash` | handed to the pad with the effect; 0 in one script |

### UIAPPS

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_PUSH_UI_NAVIGATION` | `i1` | `value10` | `+0x10` of the navigation (`+0x2318F90`) |
| `_PUSH_UI_NAVIGATION_ASYNC` | `i1` | `value10` | `+0x10` of the navigation (`+0x2318F60`) |
| `_UNREGISTER_UIAPP_EVENT_HANDLER` | `i1` | `event` | 0 to 9 (`+0x44CE820`) |

### UIEVENTS

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_EVENTS_UI_LOAD_ASSET` | `i0` | `asset` | the asset's key (`+0x2262120`) |
| `_EVENTS_UI_NOTIFY_FIELD_CHANGED` | `any0` | `field` | where the script keeps the field |
| `_EVENTS_UI_NOTIFY_FIELD_CHANGED_BY_HASH` | `any1` | `field` | where the script keeps the field |
| `_EVENTS_UI_NOTIFY_OBJECT_CHANGED` | `any0` | `object` | an object of the script |
| `_EVENTS_UI_NOTIFY_OBJECT_CHANGED_BY_HASH` | `any1` | `object` | an object of the script |

### UNLOCK

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_UNLOCK_SET_NEW` | `b1` | `isNew` | compared with the unlock's mark now, and set (`+0x2B258F0`, `+0x2B25950`) |

### HUD

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `UI_PROMPT_SET_TAG` | `tag` | `tag:Hash64` | kept whole, 64 bits, at `+0xBD0` of the prompt (`+0x508DB0`) |

### INVENTORY

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_INVENTORY_SET_TRANSFER_CALLBACK` | `ref0` | `filter` | an object of the script |
|  | `ref1` | `callback` | a callback of the script |
| `_INVENTORY_SPEND_ITEM` | `ref1` | `request` | an object of the script, by its own class |
| `_INVENTORY_LOOKUP_ITEMS_ASYNC` | `b2` | `flag47` | a byte of the lookup (`+0x3EA6750`) |
|  | `b3` | `flag46` | a byte of the lookup (`+0x3EA6750`) |
| `_INVENTORY_VALIDATE_ITEM_LIST` | `any1` | `items` | a list of the script: count, item size, items (`+0x3EA0790`) |
| `_SET_ITEM_PROMPT_INFO_REQUEST` | `p0` | `promptInfo` | a block of 80 bytes and more (`+0x183B0F0`) |
| `_INVENTORY_TRY_GET_ITEMS_BY_PATHSET` | `i2` | `value2` | compared while the slot's items are gone through (`+0x3EA4EE0`) |
| `_INVENTORY_TRY_GET_ITEMS_BY_PATHSET_DEEP` | `i2` | `value2` | the same (`+0x3EA5120`) |

### ITEMDATABASE

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `ITEMDATABASE_FILLOUT_ACQUIRE_COST` | `any1` | `outCost` | a block the cost is written to (`+0x3E9EE30`) |

### AUDIO

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `CREATE_ANIM_SCENE` | `any1` | `value80:Hash64` | kept whole, 64 bits, at `+0x80` of the scene (`+0x313EBB0`); mostly 0 |
| `_ADD_STREAMED_VEHICLE_ENTRY_REQUEST_FOR_PED` | `i3` | `value08` | one more than it is kept at `+0x8` of the request (`+0x37E11D0`), as seats are elsewhere; the scripts give 6 and 1 |
|  | `i4` | `value0C` | `+0xC` of the request, not 0 (`+0x37E11D0`); the scripts give 17 and 21 |
|  | `i5` | `durationMs` | added to the game's timer, 0 for no end (`+0x37E11D0`); the scripts give 0, 20000 and 120000 |
| `_TRIGGER_VEHICLE_ITEM_EVENT` | `i1` | `value4C` | `+0x4C` of the event (`+0x4BFB7C0`) |

## Batch 5: the last placeholders

### LAW

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_GET_RECOGNITION_BY_LAW_OF_PED_WITH_OUTFIT` | `b3` | `useFactionRecord` | as in the other recognition natives |
|  | `b5` | `usePedRecords` | as in the other recognition natives |
|  | `b6` | `usePosition` | as in the other recognition natives |
| `_GET_RECOGNITION_STATE_FOR_PED_WITH_OUTFIT_BY_LAW` | `b3` | `useFactionRecord` | as in the other recognition natives |
|  | `b5` | `usePedRecords` | as in the other recognition natives |
|  | `b6` | `usePosition` | as in the other recognition natives |
| `_MAKE_PED_REPORT_CRIME` | `ref1` | `crime` | the block `REPORT_CRIME` takes too |
| `_REPORT_PED_CRIME_WITH_ID` | `any1` | `crime` | the block `REPORT_CRIME` takes too |

### PLAYER

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `REPORT_CRIME` | `ref0` | `crime` | the crime's block (`+0x5BB2D70`) |
| `SET_ANIM_FILTER` | `any0` | `data0` | 64 bits, compared with the entries of a chain (`+0x3E96910`) |
|  | `i1` | `key1` | searched in that entry's list (`+0x3E96910`) |
|  | `b2` | `option2` | two ways through the function (`+0x3E96910`) |
|  | `i3` | `value3` | kept with it |
| `_UPDATE_PLAYER_INTERACTIVE_FOCUS_PRESET_WITH_HEADING` | `b3` | `option3` | true uses the vector when it is not 0 (`+0x450CF80`) |
|  | `i4` | `focusKey` | looked up among the player's focuses (`+0x361E970`) |
|  | `vec6` | `vector6` | only used when it is not 0 (`+0x450CF80`) |
| `_REGISTER_STANDALONE_INTERACTION_FROM_STRUCT` | `vec3` | `vector3` | as in `_REGISTER_STANDALONE_INTERACTION` |
|  | `b7` | `option7` | as in `_REGISTER_STANDALONE_INTERACTION` |
|  | `ref50` | `data50` | an object of the script at `+0x50` (`+0x59ED7C0`) |
|  | `i58` | `value58` | `+0x58` of the block |
|  | `ref60` | `data60` | a list of the script at `+0x60` |
|  | `i68` | `value68` | `+0x68` of the block |
|  | `ref70` | `data70` | an object of the script at `+0x70` |
|  | `i78` | `value78` | `+0x78` of the block |
|  | `ref80` | `data80` | an object of the script at `+0x80` |
|  | `ref88` | `data88` | an object of the script at `+0x88` |
|  | `ref90` | `data90` | an object of the script at `+0x90` |
|  | `ref98` | `data98` | an object of the script at `+0x98` |
|  | `refA0` | `dataA0` | an object of the script at `+0xA0` |
| `_REGISTER_TRACKED_CALLBACK` | `i0` | `key0` | the outer key, as in `_REGISTER_TRACKED_SUBSCRIPTION` (`+0x196F1B0`) |
|  | `i1` | `key1` | the inner key |
| `_SET_OUTCOME_COOLDOWN_FOR_AREA` | `i1` | `outcome` | looked up in the area's own table (`+0x4511EE0`); a script gives 14 |
| `_SET_RELATIONSHIP_VALUE` | `value` | `reason` | which event the change is put down to; 0 takes a hash of the game's own (`+0x2851BD0`) |
|  | `i0` | `value` | held between the lowest and the highest value and at most 100 (`+0x2851BD0`) |
| `_UNREGISTER_TRACKED_CLIENT` | `any0` | `client` | an object of the script |

### SCRIPT

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `BG_DOES_LAUNCH_PARAM_EXIST` | `param` | `paramKey` | the parameter's key |
| `BG_GET_LAUNCH_PARAM_VALUE` | `param` | `paramKey` | the parameter's key |
| `_SUBMIT_SCRIPT_EVENT_TO_THREAD` | `any0` | `data0` | copied into the event (`+0x1F9FBE0`) |
| `_TAG_UPDATE_SCOPE_ASYNC` | `i2` | `options:Hash64` | six bytes are read, as `_TAG_UPDATE_SCOPE`'s options (`+0x44687D0`) |
| `_TAG_UPDATE_SCOPE_ASYNC_WITH_CALLBACK` | `i2` | `options:Hash64` | as in `_TAG_UPDATE_SCOPE_ASYNC` |
|  | `ref3` | `callback` | a callback of the script |

### DATABINDING

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_REGISTER_TYPE_FIELD` | `i0` | `key0` | the field's key (`+0x133BC10`) |

### HUD

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_CREATE_LOCALIZED_TEXT_FROM_LABEL_WITH_ARG` | `arg` | `argument` | 64 bits, kept for the text (`+0x3759640`) |

### INVENTORY

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_INVENTORY_TRANSFER_ITEM` | `any2` | `guid` | the item that is moved, 16 bytes |
|  | `any4` | `otherGuid` | the second item of the transfer, 16 bytes (`+0x3EA55F0`) |
|  | `i5` | `value5` | the last number of the transfer |

### NETWORK

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `NETWORK_RESURRECT_LOCAL_PLAYER` | `entity28` | `respawnEntity` | an entity, `+0x28` of the respawn request, handed on resolved (`+0x4C1DB30`) |
| `_NETWORK_RESURRECT_LOCAL_PLAYER_2` | `vehicle40` | `vehiclePart40` | the middle eight bytes of the vehicle's handle, which starts in the cell before (`+0x4C1DB30`) |
| `_REGISTER_REPLICATED_OBJECT_ASYNC` | `any3` | `cancelToken` | the cell before the task type, as in the other async natives |

### AUDIO

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `DOES_CONTEXT_EXIST_FOR_THIS_PED` | `p2` | `option2` | handed to the voice's own test (`+0x4C0C390`) |
| `PLAY_PAIN` | `p2` | `value10` | `+0x10` of the pain's settings (`+0x4C0DA60`) |
|  | `p3` | `flag2D` | the byte `+0x2D` of the settings |
| `START_TASK_ITEM_INTERACTION` | `i5` | `value274` | `+0x274` of the part, only for section 1 (`+0x5BAA230`) |
| `_CAN_CREATE_ANIM_SCENE` | `i0` | `sceneHash` | looked up as in `CREATE_ANIM_SCENE` (`+0x31473E0`) |
| `_CHANGE_AMBIENT_EMITTER_RADIO_STATION` | `b2` | `option2` | as in `_CHANGE_ENTITY_RADIO_STATION` |
| `_CHANGE_ENTITY_RADIO_STATION` | `b2` | `option2` | handed to the change (`+0x2432760`) |
| `_PLAY_AMBIENT_SPEECH_WITH_PARAMS` | `b1` | `option1` | handed to `+0x2437EC0` |
| `_PLAY_VEHICLE_AUDIO_EVENT` | `i2` | `key2` | 0, or a second key looked up in the sound data (`+0x4E7E1B0`) |
| `_QUEUE_LAW_REPORT_INCIDENT_AT_COORDS` | `i2` | `value2` | handed to each of the six reports (`+0x4C05370`) |
| `_QUEUE_LAW_REPORT_WITNESS_AT_COORDS` | `i2` | `value2` | the same (`+0x4C04B70`) |

## Batch 6: types that could be made exact

### INVENTORY

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `INVENTORY_GET_GUID_FROM_ITEMID` | `outGuid` | `outGuid:InventoryGuid*` | 16 bytes written, a GUID |
| `_INVENTORY_FIND_GUID_AT_SLOT` | `outGuid` | `outGuid:InventoryGuid*` | 16 bytes written, a GUID |
| `_INVENTORY_GET_CHARACTER_ROOT_GUID` | `outGuid` | `outGuid:InventoryGuid*` | 16 bytes written, a GUID |
| `_INVENTORY_IS_INVENTORY_ROOT_GUID` | `guid` | `outGuid:InventoryGuid*` | only written, 16 bytes, never read |

### PLAYER

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `GET_PLAYER_INTERACTION_TARGET_ENTITY` | `outEntity` | `outEntity:Entity*` | 16 bytes written, an entity's handle (`+0x2A6520`) |
| `_GET_PLAYER_CURRENT_FOCUS_ENTITY` | `outEntity` | `outEntity:Entity*` | 16 bytes written, an entity's handle |
| `_GET_PLAYER_FREE_AIM_CLOSEST_ENTITY` | `entity` | `outEntity:Entity*` | only written, 16 bytes, an entity's handle |
| `_GET_LOCAL_PLAYER_TARGET_OF_ITEM_INTERACTION` | `outTarget` | `outTarget:Entity*` | 16 bytes written, an entity's handle |
| `_TRY_GET_LOCATION_CATEGORY` | `outCategory` | `outCategory:int*` | one byte written |
| `_TRY_GET_LOCATION_ZONE_CATEGORY` | `outCategory` | `outCategory:int*` | one byte written |
| `_TRY_GET_LOCATION_FLAGS` | `outFlags` | `outFlags:int*` | one byte, written bit by bit |
| `_TRY_GET_LOCATION_ZONE_FLAGS` | `outFlags` | `outFlags:int*` | one byte, written bit by bit |

### SCRIPT

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_SYNC_GET_PROPERTY_COORDS` | `outCoords` | `outCoords:Vector3*` | three numbers written, 12 bytes |

### STATS

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_STATSTRACKER_LOG_VEHICLE` | `vehicle` | `vehicle:Entity*` | 16 bytes read, the vehicle's handle (`+0x4464D70`) |
| `_STATSTRACKER_LOG_VEHICLE_ITEMS` | `vehicle` | `vehicle:Entity*` | 16 bytes read, the vehicle's handle |

### AUDIO

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_DO_AI_GROUP_CLEANUP` | `group` | `inOutGroup:Entity*` | 16 bytes, the group's handle as the other AI group natives take it; read, then emptied (`+0x58061D0`) |

### HUD

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_SET_MISSION_HUD_ITEM_SUBTITLE_STRING` | `text` | `subtitle:Hash64` | 64 bits, compared and kept whole (`+0x2396780`); a script gives the number 0x5C22A975BBEA8505 |

### INVENTORY

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_INVENTORY_GET_FULL_INVENTORY_ITEM_DATA` | `outData` | `guid:InventoryGuid*` | 16 bytes, only read (`+0x10FF7B0`): the item asked for |

## Batch 7: second pass: what the statistics are for

### STATS

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_STAT_RACE_FINISHED` | `value10` | `race` | the race its statistics are kept under (`+0x33149E0`) |
|  | `value14` | `medal` | kept as the race's `highestmedal`; 4 counts one more (`+0x33149E0`) |
|  | `value18` | `time` | kept as the race's `besttime`, 0 for none |
|  | `value1C` | `score` | kept as the race's `bestscore`, 0 for none |
|  | `value20` | `highestJump` | kept as the race's `highestjump` |
| `_STAT_RECORD_VEHICLE_RACE_RESULT` | `value14` | `race` | the single race of the series: `raceswon` is counted for it, and its first win for the series (`+0x3314790`) |
|  | `flag20` | `completed` | only then `racescompleted` goes up (`+0x3314790`) |
|  | `value3` | `position` | 1 in a completed race is a win, anything else a loss (`+0x332C880`: `cmp ecx, 1`) |
|  | `value4` | `cashWon` | added to the series' `cashwon` |
| `_STAT_DRONE_RACE_BEGIN` | `value10` | `race` | marked as `found` (`+0x33150B0`) |
| `_STAT_DRONE_RACE_RESULT` | `value10` | `race` | the race `attempts` and `besttime` are kept under (`+0x3314F90`) |
|  | `value18` | `time` | kept as `besttime` of the race and of the variant |
|  | `value1C` | `completionFlags` | 0 for an unfinished race; else or'ed into the variant's `completionstate` |
| `_STAT_OBJECTIVE_PROGRESS` | `value14` | `medal` | compared with the objective's `highestmedal`; 0 is not looked at (`+0x3314BD0`) |
|  | `value18` | `goalFlags` | one bit a goal: the set bits are counted against the best so far (`popcnt`) |
| `_STAT_HUMAN_ATTRIBUTE_CHANGED` | `value18` | `value` | the attribute's new value: compared with the last one to count it as gone up or down (`+0x33162E0`) |
| `_STAT_GYM_ENTERED` | `value10` | `gym` | kept as the gym the character is in until they leave (`+0x331A7B0`) |
| `_STAT_GYM_EXITED` | `value10` | `unused0` | no listener of the event reads it (`+0x331A7D0`) |
| `_STAT_GYM_EXERCISE_STARTED` | `value10` | `gym` | marks this gym's `gymused` (`+0x331A800`) |
| `_STAT_GYM_EXERCISE_RESULT` | `flag1C` | `completed` | only then the result is compared with `gympersonalbest` and the exercise counted (`+0x331A880`) |
| `_STAT_BASKETBALL_SHOT_MADE` | `value10` | `court` | marks this court as used, once each (`+0x331C0F0`) |
|  | `value18` | `distance` | the longest one is kept (`+0x331C0F0`) |
| `_STAT_FISH_CAUGHT` | `value14` | `key14` | a second count of the catch is kept under it (`+0x3317F60`) |
| `_STAT_FISH_WEIGHED` | `value10` | `species` | the `totallost` of this species goes up: the key `_STAT_FISH_CAUGHT` takes from the fish itself (`+0x3318080`) |
|  | `value14` | `unused1` | no listener of the event reads it (`+0x3318080`) |
| `_STAT_HUNTER_ITEM_SOLD` | `value24` | `unused4` | no listener of the event reads it (`+0x3317C00`); the scripts give 0 |
| `_STAT_HUNTER_PED_SOLD` | `value24` | `unused4` | no listener of the event reads it (`+0x3317C00`); the scripts give 0 |
| `_STAT_HUSTLE_RESULT` | `value10` | `characterHash` | the statistic is kept for this character (`+0x3317B70`); 0 sends nothing (`+0x332C050`) |
|  | `value14` | `huntingSet` | `huntingsetscompleted` goes up for it and in total (`+0x3317B70`) |
|  | `value18` | `unused2:Hash64` | no listener of the event reads it (`+0x3317B70`); the script gives 0 |
| `_STAT_GOLF_HOLE_COMPLETE` | `value10` | `course` | 0 for the course the round was started on (`+0x331B990`) |
|  | `value14` | `hole` | the hole's `bestscore` and `besttime` are kept under it |
|  | `value18` | `strokes` | kept as the hole's `bestscore`; 1 can be one of the `holesinone` |
|  | `value1C` | `par` | added up beside the strokes: a round at or under it is counted (`+0x331BBB0`) |
|  | `value24` | `time` | kept as the hole's `besttime` |
| `_STAT_GOLF_STROKES_FOR_HOLE` | `value10` | `course` | as in `_STAT_GOLF_HOLE_COMPLETE` (`+0x331B990`) |
|  | `value14` | `hole` | as in `_STAT_GOLF_HOLE_COMPLETE` |
|  | `value18` | `strokes` | as in `_STAT_GOLF_HOLE_COMPLETE` |
|  | `value1C` | `par` | as in `_STAT_GOLF_HOLE_COMPLETE` |
| `_STAT_GOLF_ROUND_COMPLETE` | `value10` | `course` | the course the round's score is kept under (`+0x331BE40`) |
| `_STAT_GOLF_ROUND_ENDED` | `flag10` | `won` | counts `gameswon`, else `gameslost` (`+0x331BBB0`) |
|  | `flag11` | `abandoned` | then `gamescompleted` and the best score are left alone (`+0x331BBB0`) |
| `_STAT_GOLF_SHOT_DISTANCE` | `value10` | `course` | `longestdrive` is kept under it (`+0x331BB60`) |
| `_STAT_POOL_GAME_ENDED` | `value10` | `table` | its `tablecompleted` and `gameswon` are kept under it (`+0x331B780`) |
|  | `flag14` | `won` | counts `gameswon`, else `gameslost` (`+0x331B780`, `+0x5731DD0`) |
|  | `flag16` | `unused3` | no listener of the event reads it (`+0x331B780`, `+0x59151C0`) |
|  | `flag17` | `withPartner` | counts `gameswithpartner` (`+0x331B780`); it is the byte `+0x18` of the event |
| `_STAT_POOL_GAME_EXIT` | `value10` | `unused0` | the event's only listener doesn't read it (`+0x331B770`) |
| `_STAT_POOL_SOLO_GAME_ENDED` | `value10` | `table` | as in `_STAT_POOL_GAME_ENDED` (`+0x331B780`) |
| `_STATS_CHALLENGE_NEW_BEST` | `challenge` | `shots` | added to the challenge's `shots` (`+0x331AC50`) |
|  | `value14` | `hits` | added to its `hits`; `accuracy` is worked out from both |
|  | `value18` | `bullseyes` | added to its `bullseyes` |
| `_STATS_CHALLENGE_START` | `challenge` | `challengeGroup` | the highest of three levels its statistics are kept under (`+0x331AC00`) |
|  | `value14` | `challengeSet` | the middle one (`+0x331AC00`) |
|  | `value18` | `challenge` | the challenge itself: `hits`, `shots` and the medal are kept under it and its set |
| `_STATS_CHALLENGE_UNLOCKED` | `challenge` | `challengeGroup` | marked as `unlocked` first (`+0x331AA10`) |
|  | `value14` | `challengeSet` | then this set of the group; 0 for the group alone |
|  | `value18` | `challenge` | then this challenge, counted in `challengesunlocked`; 0 for the set alone |
| `_STATS_CHALLENGE_END_WITH_SCORE` | `challenge` | `medal` | compared with the running challenge's `highestmedal`, at most 4 (`+0x331ADF0`) |
| `_STATS_CHALLENGE_END_WITH_TIME` | `challenge` | `medal` | as in `_STATS_CHALLENGE_END_WITH_SCORE` (`+0x331ADF0`) |

### LAW

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_GIVE_FACTION_NOTORIETY` | `value14` | `amount` | added to the number kept for the faction (`+0x330EB70`) |

## Batch 8: second pass: names proven by shared functions and the reflection data

### PLAYER

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_SET_PLAYER_ACTION_PROMPT_PROFILE` | `profile` | `tag:Hash64` | a 64-bit name hash, not a pointer: kept at `+0x40` of the action's label block (`+0x36CC560`), which `+0x15BE210` copies from the interaction definition; the game's reflection data calls that field `Tag` |

### INVENTORY

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_INVENTORY_CREATE_ITEM_COLLECTION_BY_SLOT` | `value160` | `reasonHash:Hash` | the reason of GIVE_LOADOUT_TO_PED and SET_PED_AMMO_BY_TYPE: the same function `+0x2EC2410` takes it |

### SCRIPT

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_REQUEST_SCRIPT_TAG_ENTRY` | `key1` | `entityTag` | the tag of an entity: `+0x40D6BC0` takes it as the entity tag natives do |
| `_REVOKE_SCRIPT_TAG_ENTRY` | `key1` | `entityTag` | the tag of an entity: `+0x40D6DB0` takes it as the entity tag natives do |

### PAD

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_ADD_CONTROL_REQUEST` | `value2` | `layer` | the input layer, as _GET_INPUT_LAYER_PRESET.layer (`+0x41CA020`) |
| `_ADD_CONTROL_REQUEST_THIS_FRAME` | `value1` | `layer` | the input layer, as _GET_INPUT_LAYER_PRESET.layer (`+0x6CCFB0`) |

## Batch 9: second pass: names from the readers of the fields

### HUD

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_SET_NON_FATAL_SCRIPT_ERROR` | `value44` | `issueSubType` | the event writes it as `IssueSubType` (`+0x2631110`), after the error's hash as `IssueType` |
|  | `value48` | `context` | the event writes it as `Ctx` (`+0x2631110`) |
|  | `value4C` | `programName` | the event writes it as `PrgmName` (`+0x2631110`) |
| `_UI_PROMPT_SET_ROTATE_MODE` | `value24` | `speed` | a second: the mode adds it times the seconds passed to its progress every frame (`+0x22D9190`) |

### PLAYER

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `SIMULATE_PLAYER_INPUT_GAIT` | `flagE3C` | `relativeHeading` | true: the heading is added to the one the ped has at the call, kept at `+0xE50` (`+0x40F7ED0`, `+0xDF5050`) |
|  | `flagE3E` | `ignorePlayerInput` | false: the gait ends when the player pushes the stick at least as far; true: only its duration ends it (`+0xDF5050`) |
| `SET_PLAYER_FORCED_AIM` | `value13D4` | `targetBone:Hash` | the target's bone by its name's hash, as in `skel_head`: `+0x3E2D30` looks it up in the target's bone list (`+0xFF1A0`); 0 is not looked up |
| `START_PLAYER_TELEPORT` | `option1` | `withVehicle` | true: the vehicle the player is in is moved along; false: the ped is taken out of it first (`+0x1C2D3A0`) |

## Batch 9: types the writes prove

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `GET_HUD_SCREEN_POSITION_FROM_WORLD_POSITION` | `screenX:float*` | `screenX:Vector3*` | one float is written, a store of 4 bytes |
| `GET_HUD_SCREEN_POSITION_FROM_WORLD_POSITION` | `screenY:float*` | `screenY:Vector3*` | one float is written, a store of 4 bytes |
| `_TRY_GET_INSTANCE_ATTRIBUTE_FLOAT` | `outValue:float*` | `outValue:Vector3*` | one float is written (`+0x450F000`) |
| `_TRY_GET_LOCATION_ATTRIBUTE_FLOAT` | `outValue:float*` | `outValue:Vector3*` | one float is written (`+0x450E928`) |
| `_PARSEDDATA_TRY_GET_GUID` | `outValue:InventoryGuid*` | `outValue:Any*` | 16 bytes, an id |
| `_TRY_GET_INSTANCE_ATTRIBUTE_GUID` | `outValue:InventoryGuid*` | `outValue:Any*` | 16 bytes, an id |
| `_TRY_GET_LOCATION_ATTRIBUTE_GUID` | `outValue:InventoryGuid*` | `outValue:Any*` | 16 bytes, an id |
| `_PARSEDDATA_TRY_GET_VECTOR` | `outValue:Vector3*` | `outValue:Any*` | three floats are written |
| `_GET_PLAYER_FITNESS_LEVEL_ENTRY` | `outFound:BOOL*` | `outEntry:Any*` | one byte: whether there is one; the entry itself is the result |
| `_GET_PLAYER_FITNESS_SETTINGS` | `outFound:BOOL*` | `outSettings:Any*` | one byte: whether there are any; the settings themselves are the result (`+0x930000`) |
| `_GET_PLAYER_FITNESS_TABLE_ENTRY_BY_ID` | `outFound:BOOL*` | `outEntry:Any*` | one byte: whether there is one; the entry itself is the result |
| `_GET_PLAYER_FITNESS_TABLE_ENTRY_BY_LEVELS` | `outFound:BOOL*` | `outEntry:Any*` | one byte: whether there is one; the entry itself is the result |
| `_GET_STORE_ITEM_INFO` | `outInfo:Any*` | `outInfo:int*` | a block of 0x3B bytes, not one number |
| `_ITEMDATABASE_FILLOUT_BUY_AWARD_ACQUIRE_COSTS` | `outCosts:Any*` | `outUnk:int*` | a script array the game fills, not one number |
| `_ALTER_PLAYER_ACTION_SET_CONTEXT` | `contextAndValue:Hash64` | `context:Any*` | two numbers of 4 bytes in one cell, not an address: `+0x451C9B0` hands on the halves one by one (`+0x36D85A0`) |

## Parameters that stay `Any` or `Any*`

The table has no narrower type for these. Each group says what the parameter is and, where it is a block, which fields the game
reads and writes in it.

**Tokens.** What the async natives are handed beside the task type, and the outfit requests' `wait`. 0 is none, and works
everywhere; what else a script could give here comes from the game's own async calls.

`_CREATE_ASYNC_PED_INSIDE_VEHICLE.cancelToken`, `_PARSEDDATA_REQUEST_FILE_ASYNC.cancelToken`, `_TEXT_BLOCK_REQUEST_ASYNC.cancelToken`, `_INVENTORY_LOOKUP_ITEMS_ASYNC.cancelToken`, `_REGISTER_REPLICATED_OBJECT_ASYNC.cancelToken`, `_FORCE_SPAWN_PERSCHAR_ASYNC.cancelToken`, `_SAVEGAME_AWAIT_PERSCHAR.cancelToken`, `_SAVEGAME_WAIT_FOR_PLAYER_PERSCHAR.cancelToken`, `_CHANGE_PLAYER_PERSCHAR_ASYNC.cancelToken`, `_LOAD_SCRIPT_MODULE_ASYNC.cancelToken`, `_REQUEST_OUTFIT_FOR_BODY_TYPE_FROM_KIT.wait`, `_REQUEST_OUTFIT_FROM_PED.wait`, `_REQUEST_OUTFIT_HASH_FOR_BODY_TYPE.wait`, `_REQUEST_SCRIPT_WITH_NAME_HASH_ASYNC.cancelToken`, `_START_SCRIPT_TIMER.cancelToken`, `_TAG_ACQUIRE_PED_ASYNC.unused08`, `_TAG_ACQUIRE_PED_ASYNC.cancelToken`, `_TAG_ACQUIRE_VEHICLE_ASYNC.unused08`, `_TAG_ACQUIRE_VEHICLE_ASYNC.cancelToken`, `_TAG_UPDATE_SCOPE_ASYNC.cancelToken`, `_PUSH_UI_NAVIGATION_ASYNC.cancelToken`.

**Callbacks.** A function of a game script, with what it holds. A resource has none to give.

`_ADD_CONVERSATION_CALLBACK.callback`, `_ADD_RADIO_EMITTER_STATE_CALLBACK.callback`, `_ADD_RADIO_EMITTER_TOGGLE_CALLBACK.callback`, `_ADD_RADIO_EMITTER_TUNE_CALLBACK.callback`, `_ADD_RADIO_STATION_CALLBACK.callback`, `_ADD_SCRIPTED_MUSIC_CALLBACK.callback`, `_ADD_SCRIPTED_MUSIC_EVENT_CALLBACK.callback`, `_UNREGISTER_SCRIPTED_AUDIO_CALLBACK.callback`, `_UNREGISTER_SCRIPTED_AUDIO_SCENE_CALLBACK.callback`, `_INVENTORY_LISTENER_CREATE.callback`, `_INVENTORY_SET_ITEM_CHANGED_CALLBACK.callback`, `_INVENTORY_SET_TRANSFER_CALLBACK.callback`, `_REGISTER_LAW_RECORD_CALLBACK.callback`, `_REGISTER_LAW_RECORD_UPDATE_CALLBACK.callback`, `_UNREGISTER_LAW_RECORD_CALLBACK.callback`, `_UNREGISTER_LAW_RECORD_UPDATE_CALLBACK.callback`, `_REGISTER_PERSCHAR_OUTFIT_CHANGED_CALLBACK.callback`, `_REGISTER_PERSCHAR_OUTFIT_ITEMS_CHANGED_CALLBACK.callback`, `_REGISTER_INTERACTION_CANCELLED_CALLBACK.callback`, `_REGISTER_INTERACTION_COMPLETION_CALLBACK.callback`, `_REGISTER_INTERACTION_END_CALLBACK.callback`, `_REGISTER_INTERACTION_ON_TRIGGERED.callback`, `_REGISTER_INTERACTION_ON_USE_BEGIN.callback`, `_REGISTER_INTERACTION_ON_USE_CHANGED.callback`, `_REGISTER_INTERACTION_ON_USE_ENDED.callback`, `_REGISTER_TRACKED_CALLBACK.callback`, `_UNREGISTER_INTERACTION_CANCEL_CALLBACK.callback`, `_UNREGISTER_INTERACTION_COMPLETION_CALLBACK.callback`, `_UNREGISTER_INTERACTION_ON_TRIGGERED.callback`, `_UNREGISTER_INTERACTION_ON_USE_BEGIN.callback`, `_UNREGISTER_INTERACTION_ON_USE_COMPLETED.callback`, `_UNREGISTER_INTERACTION_ON_USE_END.callback`, `_UNREGISTER_TRACKED_CLIENT.client`, `_FIND_SCRIPT_HANDLER_WITH_CALLBACK.callback`, `_REGISTER_GAMEMODE_CALLBACK.callback`, `_REGISTER_SCRIPT_EVENT_HANDLER.callback`, `_REGISTER_SCRIPT_TIMER.callback`, `_SYNC_STOP_MODELS_LOADED_CALLBACK.callback`, `_TAG_ASSIGN_SCOPE_LOADED_CALLBACK.callback`, `_TAG_ASSIGN_SCOPE_SPAWNED_CALLBACK.callback`, `_TAG_UPDATE_SCOPE_ASYNC_WITH_CALLBACK.callback`, `_UNREGISTER_CALLBACK_FOR_THIS_SCRIPT.callback`.

**Objects, texts and lists of a game script.** Made by the game's script machine: a text object, a list with its count and
item size, or an object with a class of its own. An `out` one is filled again or made by the native, in that same form.

`START_TASK_ITEM_INTERACTION.unused3`, `_ADD_BLACKBOARD_DATA_ARRAY.data`, `_ADD_ITEM_TO_AI_GROUP_SECTION.item`, `_REGISTER_ANIM_SCENE_BY_NAME.name`, `DATABINDING_ADD_DATA_BOOL_FROM_PATH.path`, `_DATABINDING_ADD_DATA_CONTAINER_FROM_PATH_BY_HASH.path`, `_DATABINDING_UNREGISTER_OBJECT.object`, `_REGISTER_OBJECT.object`, `_REGISTER_TYPE.type`, `_REGISTER_TYPE_FIELD.field`, `_REGISTER_TYPE_FIELD.array`, `_PARSEDDATA_GET_SUBNODES.outNodes`, `_PARSEDDATA_GET_SUBNODES.count`, `_CREATE_COPY_OF_LOCALIZED_TEXT.text`, `_CREATE_LOCALIZED_TEXT.args`, `_CREATE_LOCALIZED_TEXT_FROM_LABEL_WITH_ARG.argument`, `_CREATE_LOCALIZED_TEXT_WITH_ARGS.value2`, `_CREATE_LOCALIZED_TEXT_WITH_ARGS.args`, `_IS_LOCALIZED_TEXT_EMPTY.text`, `_PLAY_HUD_MESSAGE_00.message`, `_PLAY_HUD_MESSAGE_01.message`, `_PLAY_HUD_MESSAGE_02.message`, `_PLAY_HUD_MESSAGE_03.message`, `_PLAY_HUD_MESSAGE_04.message`, `_PLAY_HUD_MESSAGE_06.message`, `_PLAY_HUD_MESSAGE_07.message`, `_PLAY_HUD_MESSAGE_08.message`, `_PLAY_HUD_MESSAGE_11.message`, `_PLAY_HUD_MESSAGE_12.message`, `_SET_MISSION_HUD_ITEM_TEXT_STRING.text`, `_SET_PAUSEMAP_MESSAGE.message`, `_TUTORIAL_GET_DATA.outData`, `_UPDATE_LIST_MENU_ITEM_LABEL.text`, `_UPDATE_LIST_MENU_ITEM_TEXT.text`, `INVENTORY_COMPARE_GUIDS.guids`, `_GET_ALL_INVENTORY_ITEMS_FOR_SLOT.outItems`, `_GET_MODIFIER_KEYS_OF_WEAPON.outKeys`, `_GET_ROLE_ITEMS_IN_INVENTORY.outItems`, `_INVENTORY_ADD_ITEM_BY_GUID.guid`, `_INVENTORY_COMMIT_BUY_AWARD.request`, `_INVENTORY_COMMIT_ITEMS.request`, `_INVENTORY_COMMIT_ITEM_CHANGE.request`, `_INVENTORY_COMMIT_ITEM_REQUEST.request`, `_INVENTORY_CONSUME_ITEM_REQUEST.request`, `_INVENTORY_CREATE_ITEM_COLLECTION_BY_REQUEST.request`, `_INVENTORY_CREATE_ITEM_COLLECTION_WITH_FILTER.filter`, `_INVENTORY_GET_INVENTORY_ITEM_EQUIPPED_IN_SLOT.outItem`, `_INVENTORY_GET_INVENTORY_ITEM_FIT_SLOT.outSlots`, `_INVENTORY_GET_KIT_ITEM_DATA_AT_INDEX.record`, `_INVENTORY_LISTENER_CREATE.filter`, `_INVENTORY_LOOKUP_ITEMS_ASYNC.items`, `_INVENTORY_MOVE_INVENTORY_ITEM.request`, `_INVENTORY_SELL_ITEM.request`, `_INVENTORY_SET_TRANSACTION_INFO.info`, `_INVENTORY_SET_TRANSACTION_ITEM_COLLECTION_INFO.info`, `_INVENTORY_SET_TRANSFER_CALLBACK.filter`, `_INVENTORY_SPEND_ITEM.request`, `_INVENTORY_SWAP_INVENTORY_ITEM.guid2`, `_INVENTORY_TRY_GET_ITEMS_BY_PATHSET.outItems`, `_INVENTORY_TRY_GET_ITEMS_BY_PATHSET_DEEP.outItems`, `_INVENTORY_UNEQUIP_ITEM.request`, `_INVENTORY_USE_STACKABLE_ITEM.request`, `_INVENTORY_VALIDATE_ITEM_LIST.items`, `ITEMDATABASE_FILLOUT_ACQUIRE_COST.outCost`, `_GET_MODEL_ITEMS.outItems`, `_GET_MODEL_ITEM_KEYS.outItemKeys`, `_GET_MODIFIER_ITEM_KEYS.outItemKeys`, `_GET_MODIFIER_TAGS.outTags`, `_ITEMDATABASE_DOES_ITEM_HAVE_ANY_TAG.tags`, `_ITEMDATABASE_GET_AWARD_ITEMS.outItems`, `_ITEMDATABASE_GET_BUNDLE_ITEM_COUNT.data`, `_ITEMDATABASE_GET_BUNDLE_ITEM_INFO.data`, `_ITEMDATABASE_GET_BUNDLE_ITEM_INFO.outItems`, `_ITEMDATABASE_GET_ITEM_SUBSETS.subsets`, `_ITEMDATABASE_GET_ITEM_SUBSET_ENTRIES.subsets`, `_GET_LIST_OF_ONLINE_ITEMS.outItems`, `SET_ANIM_FILTER.data0`, `_ADD_PLAYER_INTERACTIVE_FOCUS_AREA_ON_ENTITY.unused4`, `_ADD_PLAYER_INTERACTIVE_FOCUS_AREA_ON_ENTITY.unused5`, `_ALTER_PLAYER_ACTION_SET_CONTEXT.context`, `_ALTER_PLAYER_ACTION_SET_HELP_TEXT.helpText`, `_ALTER_PLAYER_ACTION_SET_LABEL.label`, `_GET_PRESET_MODELS_WITH_ALL_TAGS.tags`, `_GET_PRESET_MODELS_WITH_ALL_TAGS.outModels`, `_GET_SCRIPT_AREAS_PLAYER_IS_IN.outAreas`, `_QUERY_DATA_ITEM_GET_TAGS.outTags`, `_REGISTER_STANDALONE_INTERACTION_FROM_STRUCT.data50`, `_REGISTER_STANDALONE_INTERACTION_FROM_STRUCT.data60`, `_REGISTER_STANDALONE_INTERACTION_FROM_STRUCT.data70`, `_REGISTER_STANDALONE_INTERACTION_FROM_STRUCT.data80`, `_REGISTER_STANDALONE_INTERACTION_FROM_STRUCT.data88`, `_REGISTER_STANDALONE_INTERACTION_FROM_STRUCT.data90`, `_REGISTER_STANDALONE_INTERACTION_FROM_STRUCT.data98`, `_REGISTER_STANDALONE_INTERACTION_FROM_STRUCT.dataA0`, `_RESET_SPECIFIC_PERSCHAR_DIRT_ZONES.zones`, `_SET_PLAYER_ACTION_LABEL_FOR_HASH.label`, `_SET_PLAYER_ACTION_POINT_CONTEXT_NAME.contextName`, `_SET_PLAYER_ACTION_PROMPT_LABEL_TEXT.text`, `_SET_VEHICLE_TYPES_SUPPRESSED.vehicleTypes`, `_CREATE_SCRIPT_ARGUMENT_PACKET.argument`, `_FIND_SCRIPT_HANDLER_THREADS.outThreads`, `_GET_ENTITY_FIXTURE_CONTENTS.outContents`, `_GET_FIXTURE_ROBBERY_INFO.outInfo`, `_INVOKE_SCRIPT_THREAD_METHOD.argument`, `_LINK_ENTITIES_TO_ROBBERY_SITE.entities`, `_REGISTER_GLOBAL_SAVE_DATA.unused2`, `_REGISTER_SAVE_DATA_STRUCT.unused3`, `_REGISTER_SAVE_DATA_WRAPPED.unused3`, `_SERIALIZE_SCRIPT_OBJECT.object`, `_SUBMIT_SCRIPT_EVENT_TO_THREAD.data0`, `_SUBMIT_SCRIPT_EVENT_TO_THREAD.event`, `_SYNC_GET_DATA_AS_OBJECT_OF_TYPE.outObject`, `_SYNC_GET_DATA_LIST.outOwner`, `_TAG_ACTIVATE_SCOPE_WITH_FILTER.includeTags`, `_TAG_ACTIVATE_SCOPE_WITH_FILTER.excludeTags`, `_TAG_CLEANUP_SCOPE_ENTITIES_WITH_FILTER.includeTags`, `_TAG_CLEANUP_SCOPE_ENTITIES_WITH_FILTER.excludeTags`, `_TAG_CLEANUP_SCOPE_LIST_WITH_FILTER.includeTags`, `_TAG_CLEANUP_SCOPE_LIST_WITH_FILTER.excludeTags`, `_TAG_CLEANUP_SCOPE_REQUEST_WITH_FILTER.includeTags`, `_TAG_CLEANUP_SCOPE_REQUEST_WITH_FILTER.excludeTags`, `_TAG_CLEANUP_SCOPE_STREAMING_WITH_FILTER.includeTags`, `_TAG_CLEANUP_SCOPE_STREAMING_WITH_FILTER.excludeTags`, `_TAG_GET_ALL_OF_TYPE_WITH_FILTER.includeTags`, `_TAG_GET_ALL_OF_TYPE_WITH_FILTER.excludeTags`, `_TAG_GET_ANY_IN_LIST_WITH_FILTER.includeTags`, `_TAG_GET_ANY_IN_LIST_WITH_FILTER.excludeTags`, `_TAG_GET_HASHES_OF_LIST_IN_SCOPE_WITH_FILTER.includeTags`, `_TAG_GET_HASHES_OF_LIST_IN_SCOPE_WITH_FILTER.excludeTags`, `_TAG_GET_SCOPE_HASHES_WITH_FILTER.includeTags`, `_TAG_GET_SCOPE_HASHES_WITH_FILTER.excludeTags`, `_TRIGGER_ROBBERY_ALERT_PEDS.peds`, `_TRY_BEGIN_SCRIPT_INSTANCE_FOR_GUID.argument`, `_EVENTS_UI_NOTIFY_ARRAY_ADDED_AT.array`, `_EVENTS_UI_NOTIFY_ARRAY_ADDED_BY_HASH.array`, `_EVENTS_UI_NOTIFY_ARRAY_ALL_CHANGED.array`, `_EVENTS_UI_NOTIFY_ARRAY_APPENDED.array`, `_EVENTS_UI_NOTIFY_ARRAY_APPENDED_BY_HASH.array`, `_EVENTS_UI_NOTIFY_ARRAY_CLEARED.array`, `_EVENTS_UI_NOTIFY_ARRAY_CLEARED_BY_HASH.array`, `_EVENTS_UI_NOTIFY_ARRAY_REMOVED_AT.array`, `_EVENTS_UI_NOTIFY_ARRAY_REMOVED_AT_BY_HASH.array`, `_EVENTS_UI_NOTIFY_FIELD_CHANGED.field`, `_EVENTS_UI_NOTIFY_FIELD_CHANGED_BY_HASH.field`, `_EVENTS_UI_NOTIFY_OBJECT_CHANGED.object`, `_EVENTS_UI_NOTIFY_OBJECT_CHANGED_BY_HASH.object`, `UILOG_SET_CACHED_OBJECTIVE.text`.

**Single values.**



**Blocks.** `4@+0x10` is a field of four bytes at `+0x10`. The list is what the code shows up to eight calls deep; `...` marks
those where it goes on deeper, or through a call that could not be followed. A block shown with nothing is handed on whole.

| Native | Parameter | Read | Written |
|---|---|---|---|
| `PLAY_AMBIENT_SPEECH_FROM_POSITION_NATIVE` | `params` | 8@+0x0, 4@+0x8, 4@+0xC, 4@+0x10, 4@+0x14, 4@+0x18, 4@+0x1C, 4@+0x20, 16@+0x24, 1@+0x34, 1@+0x38, 1@+0x3C, 1@+0x3D, 1@+0x3E, 1@+0x3F, 4@+0x40, 4@+0x44 ... |  |
| `PLAY_PED_AMBIENT_SPEECH_NATIVE` | `params` | 8@+0x0, 4@+0x8, 4@+0xC, 4@+0x10, 4@+0x14, 4@+0x18, 4@+0x1C, 4@+0x20, 16@+0x24, 1@+0x34, 1@+0x38, 1@+0x3C, 1@+0x3D, 1@+0x3E, 1@+0x3F, 4@+0x40, 4@+0x44 ... |  |
| `_AUDIO_SOUNDBANK_SOUND_CREATE` | `params` | 16@+0x0, 4@+0x10, 1@+0x14, 1@+0x15 |  |
| `_AUDIO_SOUNDBANK_SOUND_PLAY` | `params` | 4@+0x0, 8@+0x4, 8@+0xC, 16@+0x20, 1@+0x30, 4@+0x34, 1@+0x38, 4@+0x3C, 1@+0x40 |  |
| `_CREATE_NEW_SCRIPTED_PED_AMBIENT_SPEECH` | `params` | 8@+0x0, 4@+0x8, 4@+0xC, 4@+0x10, 4@+0x14, 4@+0x18, 4@+0x1C, 4@+0x20, 16@+0x24, 1@+0x34, 1@+0x38, 1@+0x3C, 1@+0x3D, 1@+0x3E, 1@+0x3F, 4@+0x40, 4@+0x44 ... |  |
| `_GET_PED_FLAG_FOR_ITEM_INTERACTION` | `outData` | 8@+0x0 | 4@+0x0, 4@+0x4, 1@+0x8, 4@+0xC, 8@+0x10, 4@+0x18, 4@+0x1C, 8@+0x20, 8@+0x28, 8@+0x30, 8@+0x38 |
| `_GET_RADIO_STATION_INFO` | `outInfo` |  | 4@+0x0, 4@+0x4, 8@+0x8, 4@+0x10 |
| `_PLAY_AMBIENT_SPEECH_WITH_PARAMS` | `speechParams` | 8@+0x0, 4@+0x8, 4@+0xC, 4@+0x10, 4@+0x14, 4@+0x18, 4@+0x1C, 4@+0x20, 16@+0x24, 1@+0x34, 1@+0x38, 1@+0x3C, 1@+0x3D, 1@+0x3E, 1@+0x3F, 4@+0x40, 4@+0x44 ... |  |
| `_PLAY_PED_AMBIENT_SPEECH_FROM_ENTITY_NATIVE` | `speechParams` | 8@+0x0, 4@+0x8, 4@+0xC, 4@+0x10, 4@+0x14, 4@+0x18, 4@+0x1C, 4@+0x20, 16@+0x24, 1@+0x34, 1@+0x38, 1@+0x3C, 1@+0x3D, 1@+0x3E, 1@+0x3F, 4@+0x40, 4@+0x44 ... |  |
| `_PUSH_AMBIENT_EMITTER_RADIO_OVERRIDE` | `radioOverride` | 4@+0x0, 4@+0x4, 4@+0x8, 4@+0xC, 4@+0x10, 8@+0x14, 8@+0x1C, 1@+0x24, 1@+0x25, 1@+0x26, 1@+0x27, 1@+0x28, 1@+0x29 ... |  |
| `_PUSH_ENTITY_RADIO_OVERRIDE` | `radioOverride` | 4@+0x0, 4@+0x4, 4@+0x8, 4@+0xC, 4@+0x10, 8@+0x14, 8@+0x1C, 1@+0x24, 1@+0x25, 1@+0x26, 1@+0x27, 1@+0x28, 1@+0x29 ... |  |
| `_PUSH_LOCAL_PLAYER_RADIO_OVERRIDE` | `radioOverride` | 4@+0x0, 4@+0x4, 4@+0x8, 4@+0xC, 4@+0x10, 8@+0x14, 8@+0x1C, 1@+0x24, 1@+0x25, 1@+0x26, 1@+0x27, 1@+0x28, 1@+0x29 ... |  |
| `_PUSH_PLAYER_RADIO_OVERRIDE` | `radioOverride` | 4@+0x0, 4@+0x4, 4@+0x8, 4@+0xC, 4@+0x10, 8@+0x14, 8@+0x1C, 1@+0x24, 1@+0x25, 1@+0x26, 1@+0x27, 1@+0x28, 1@+0x29 ... |  |
| `_PARSEDDATA_TRY_GET_ANY` | `outValue` |  | 8@+0x0 |
| `_PARSEDDATA_TRY_GET_GUID` | `outValue` |  | 16@+0x0 |
| `_PARSEDDATA_TRY_GET_INT64` | `outValue` |  | 8@+0x0 |
| `_PARSEDDATA_TRY_GET_VECTOR` | `outValue` |  | float@+0x0 |
| `_SHOW_DIALOG_WITH_OPTIONS` | `options` | 4@+0x0, 1@+0x4, 4@+0x8, 1@+0xC, 4@+0x10, 1@+0x14, 4@+0x18, 1@+0x1C, 4@+0x20, 1@+0x24 |  |
| `INVENTORY_GET_INVENTORY_ITEM` | `outData` |  | 4@+0x0, 4@+0x4, 4@+0x8, 4@+0xC, 4@+0x10, 4@+0x24, 1@+0x28, 8@+0x30, 4@+0x38, 1@+0x3C |
| `_INVENTORY_GET_ALL_KIT_INFO` | `outInfo` |  | 4@+0x0, 4@+0x4, 4@+0x8, 4@+0xC |
| `_INVENTORY_GET_INVENTORY_ITEM_CHILD` | `outInventoryItem` |  | 4@+0x0, 4@+0x4, 4@+0x8, 4@+0xC, 4@+0x10, 4@+0x24, 1@+0x28, 8@+0x30, 4@+0x38, 1@+0x3C |
| `_INVENTORY_GET_ITEM_FROM_COLLECTION_INDEX` | `itemData` |  | 4@+0x0, 4@+0x4, 4@+0x8, 4@+0xC, 4@+0x10, 4@+0x24, 1@+0x28, 8@+0x30, 4@+0x38, 1@+0x3C |
| `_INVENTORY_USE_MISSION_INVENTORY` | `setup` | 1@+0x0 |  |
| `_INVENTORY_USE_MISSION_INVENTORY` | `options` | 4@+0x0, 1@+0x4, 1@+0x5, 1@+0x6 |  |
| `_SET_ITEM_PROMPT_INFO_REQUEST` | `promptInfo` | 16@+0x0, 8@+0x10, 4@+0x18, 16@+0x20, 4@+0x30, 8@+0x34, 8@+0x3C, 4@+0x44, 4@+0x48, 4@+0x4C, 4@+0x50 |  |
| `ITEMDATABASE_FILLOUT_ITEM_BY_NAME` | `outData` | 8@+0x0 | 32@+0x0, 4@+0x0, 8@+0x0, 4@+0x8, 8@+0x8, 4@+0xC, 8@+0x10, 8@+0x18, 4@+0x20, 8@+0x28, 8@+0x30, 8@+0x38 |
| `ITEMDATABASE_FILLOUT_ITEM_EFFECT_ID_INFO` | `outData` |  | 4@+0x0, 16@+0x4, float@+0x14, 4@+0x18 |
| `ITEMDATABASE_FILLOUT_ITEM_INFO` | `outData` |  | 8@+0x0, 4@+0x8, 4@+0xC, 8@+0x10, 8@+0x18, 4@+0x20 |
| `_ITEMDATABASE_FILLOUT_AWARD_ITEM_INFO` | `outData` |  | 4@+0x0, 8@+0x4 |
| `_ITEMDATABASE_FILLOUT_AWARD_UNLOCK_FLAG` | `outData` | 8@+0x0 | 4@+0x0, 8@+0x8 |
| `_ITEMDATABASE_FILLOUT_BUNDLE_UI_DATA` | `outData` | 8@+0x0 | 4@+0x0, 8@+0x8, 8@+0x10 |
| `_ITEMDATABASE_FILLOUT_BUY_AWARD_PRICE_MODIFIERS` | `outData` | 8@+0x0 | 8@+0x0 |
| `_ITEMDATABASE_FILLOUT_BUY_AWARD_UI_DATA` | `outData` | 8@+0x0 | 4@+0x0, 8@+0x8, 8@+0x10 |
| `_ITEMDATABASE_FILLOUT_ITEM_EFFECT_IDS` | `outData` | 8@+0x0 | 8@+0x0 |
| `_ITEMDATABASE_FILLOUT_UI_DATA` | `outData` | 8@+0x0 | 4@+0x0, 8@+0x8, 8@+0x10 |
| `_ITEMDATABASE_GET_ACQUIRE_COST` | `outData` | 8@+0x0 ... | 8@+0x0, 4@+0x8, 8@+0x10, 8@+0x18 |
| `_ITEMDATABASE_GET_AWARD_COST_MODIFIERS` | `outData` | 8@+0x0 | 8@+0x0 |
| `_ITEMDATABASE_GET_BUNDLE_ACQUIRE_COST` | `outData` | 8@+0x0 | 8@+0x0, 4@+0x8, 8@+0x10, 8@+0x18 |
| `_ITEMDATABASE_GET_BUNDLE_ITEM_DATA` | `outData` | 8@+0x0 | 4@+0x0, 4@+0x4, 1@+0x8, 4@+0xC, 4@+0x10, 4@+0x14, 8@+0x18, 8@+0x20 |
| `_ITEMDATABASE_GET_BUNDLE_PRICE_MODIFIERS` | `outData` | 8@+0x0 | 8@+0x0 |
| `_ITEMDATABASE_GET_HAS_SLOT_INFO` | `outSlotId` |  | 4@+0x0, 4@+0x4, 4@+0x8 |
| `_ITEMDATABASE_GET_ITEM_PRICE_MODIFIERS` | `outData` | 8@+0x0 | 8@+0x0 |
| `_ITEMDATABASE_GET_ITEM_SHOP_COST` | `outCost` | 8@+0x0 ... | 8@+0x0, 4@+0x8, 8@+0x10, 8@+0x18 |
| `_ITEMDATABASE_GET_ITEM_SHOP_MODIFIER_INFO` | `outData` | 8@+0x0 | 8@+0x0, 8@+0x8, 8@+0x10 |
| `_ITEMDATABASE_GET_ITEM_SHOP_OVERRIDE_INFO` | `outInfo` | 8@+0x0 | 8@+0x0, 4@+0x8, 8@+0x10 |
| `_ITEMDATABASE_GET_ITEM_SOURCE_LIST` | `outData` |  | 4@+0x0, 8@+0x8, 4@+0x10, 4@+0x14 |
| `_ITEMDATABASE_GET_ITEM_SOURCE_RULES` | `outData` |  | 8@+0x0, 8@+0x8, 4@+0x10, 4@+0x14, 8@+0x18, 4@+0x20, 4@+0x24 |
| `_GET_PED_CRIMES_AT_POSITION_BY_FACTION_TYPE` | `outData` | 8@+0x0 | 8@+0x0 |
| `_GET_PED_CRIMES_BY_FACTION_TYPE` | `outData` | 8@+0x0 | 8@+0x0 |
| `_GET_PED_CRIMES_ENTRY` | `outData` | 8@+0x0 | 8@+0x0 |
| `_GET_PED_CRIMES_FOR_FACTION` | `outData` | 8@+0x0 | 8@+0x0 |
| `_GET_WANTED_INCIDENT_INFO` | `outInfo` |  | 4@+0x0, 16@+0x10, 16@+0x20, 16@+0x30, 4@+0x40, 4@+0x44, 4@+0x48, 4@+0x4C, 4@+0x50, 4@+0x54, 4@+0x58, 4@+0x5C, 1@+0x60, 1@+0x61, 1@+0x62, 1@+0x63, 1@+0x64, 1@+0x65 |
| `_MAKE_PED_REPORT_CRIME` | `crime` | 16@+0x10, 4@+0x20, 16@+0x24, 8@+0x34, 8@+0x3C, 8@+0x44, 8@+0x4C, 8@+0x54, 8@+0x5C, 4@+0x64, 4@+0x68, 4@+0x6C, 4@+0x70, 2@+0x74, 4@+0x84, 1@+0x88, 1@+0x89, 1@+0x8B, 1@+0x8E, 1@+0x8F, 1@+0x90, 1@+0x92, 1@+0x93, 1@+0x94, 1@+0x95, 1@+0x97, 1@+0x9E |  |
| `_REPORT_PED_CRIME_WITH_ID` | `crime` | 4@+0x8, 8@+0xC, 8@+0x14, 4@+0x1C, 8@+0x20, 16@+0x28, float@+0x38, float@+0x3C, 1@+0x40, 1@+0x41, 1@+0x42, 4@+0x4C ... |  |
| `_CREATE_MOBILE_PHONE_FOR_PED_WITH_PARAMS` | `params` | 4@+0x0, 4@+0x4, float@+0x4, 1@+0x8, 8@+0x10, 1@+0x18, 16@+0x1C, 1@+0x2C, 4@+0x30 |  |
| `NETWORK_ARE_HANDLES_THE_SAME` | `gamerHandle1` |  ... |  |
| `NETWORK_ARE_HANDLES_THE_SAME` | `gamerHandle2` |  ... |  |
| `NETWORK_GET_LOCAL_HANDLE` | `gamerHandle` | 1@+0x0 ... | 1@+0x0, 8@+0x0, 4@+0x8 |
| `NETWORK_GET_PLAYER_FROM_GAMER_HANDLE` | `gamerHandle` |  |  |
| `NETWORK_HANDLE_FROM_FRIEND` | `gamerHandle` |  |  |
| `NETWORK_HANDLE_FROM_MEMBER_ID` | `gamerHandle` | 1@+0x0 ... | 1@+0x0, 8@+0x0, 4@+0x8 |
| `NETWORK_HANDLE_FROM_PLAYER` | `gamerHandle` | 1@+0x0 ... | 1@+0x0, 8@+0x0, 4@+0x8 |
| `NETWORK_HANDLE_FROM_STRING` | `outHandle` | 1@+0x0 ... | 1@+0x0, 8@+0x0, 4@+0x8 |
| `NETWORK_HANDLE_FROM_USER_ID` | `gamerHandle` | 1@+0x0 ... | 1@+0x0, 8@+0x0, 4@+0x8 |
| `NETWORK_HASH_FROM_GAMER_HANDLE` | `gamerHandle` |  ... |  |
| `NETWORK_IS_HANDLE_VALID` | `gamerHandle` |  ... |  |
| `NETWORK_SET_LOCAL_PLAYER_INVINCIBLE_TIME` | `times` | 4@+0x0, 4@+0x4, 16@+0x8 |  |
| `_NETWORK_CAN_USE_ONLINE_PRIVILEGE` | `gamerHandle` | 16@+0x0 |  |
| `_NETWORK_CHECK_PRIVILEGE_FOR_GAMER_HANDLE` | `gamerHandle` |  ... |  |
| `_NETWORK_GET_DISPLAY_NAME_FROM_HANDLE` | `gamerHandle` |  ... |  |
| `_NETWORK_GET_DISPLAY_NAME_FROM_HANDLE` | `outName` |  | 2@+0x0 |
| `_NETWORK_GET_PROFILE_DATA_FROM_HANDLE` | `gamerHandle` |  ... |  |
| `_NETWORK_GET_PROFILE_DATA_FROM_HANDLE` | `outData` | 1@+0x0 ... | 1@+0x0, 8@+0x0, 4@+0xC, 4@+0x10, 4@+0x14, 4@+0x18, 4@+0x1C, 4@+0x20, 1@+0x30 |
| `_NETWORK_SPAWN_SEARCH_GET_RESULT` | `outCoords` |  | 16@+0x0, float@+0x10, 4@+0x14, float@+0x18 |
| `_IS_PERSCHAR_TIMESTAMP_VALID` | `outValue30` |  | 8@+0x0 |
| `_IS_PERSCHAR_TIMESTAMP_VALID` | `outElapsed` |  | 8@+0x0 |
| `GIVE_PLAYER_RAGDOLL_CONTROL` | `outData` |  | 4@+0x0, 4@+0x4, 4@+0x8, 4@+0xC, 16@+0x10, 4@+0x20, 16@+0x24, 16@+0x34, 16@+0x44, 16@+0x54, 8@+0x64, 4@+0x6C, 4@+0x70, 2@+0x74, 4@+0x78, 4@+0x7C, 4@+0x80, 4@+0x84, 1@+0x8F, 1@+0x90, 1@+0x91, 1@+0x92 |
| `REPORT_CRIME` | `crime` | 16@+0x10, 4@+0x20, 16@+0x24, 8@+0x34, 8@+0x3C, 8@+0x44, 8@+0x4C, 8@+0x54, 8@+0x5C, 4@+0x64, 4@+0x68, 4@+0x6C, 4@+0x70, 2@+0x74, 4@+0x84, 1@+0x88, 1@+0x89, 1@+0x8B, 1@+0x8E, 1@+0x8F, 1@+0x90, 1@+0x92, 1@+0x93, 1@+0x94, 1@+0x95, 1@+0x97 |  |
| `_GET_CURRENT_PLAYER_SCRIPT_AREA_OF_TYPE` | `outArea` |  | 4@+0x0, 4@+0x4, 4@+0x8, 4@+0xC |
| `_GET_PLAYER_CURRENT_FOCUS_INFO` | `outInfo` | 16@+0x0 ... | 16@+0x0, 4@+0x0, 4@+0x4, 4@+0x8, 4@+0xC, 4@+0x10, 8@+0x10, 4@+0x14, 32@+0x20 |
| `_GET_PLAYER_FITNESS_LEVEL_ENTRY` | `outEntry` |  | 1@+0x0 |
| `_GET_PLAYER_FITNESS_SETTINGS` | `outSettings` |  | 1@+0x0 |
| `_GET_PLAYER_FITNESS_TABLE_ENTRY_BY_ID` | `outEntry` |  | 1@+0x0 |
| `_GET_PLAYER_FITNESS_TABLE_ENTRY_BY_LEVELS` | `outEntry` |  | 1@+0x0 |
| `_PLAYER_GET_ITEM_EFFECTS` | `outEffects` |  | 16@+0x0, 8@+0x10 |
| `_READ_NEAREST_SCRIPT_AREA_OF_TYPE` | `outArea` |  | 4@+0x0, 4@+0x4, 4@+0x8, 4@+0xC |
| `_REGISTER_ENTITY_FOCUS_TARGET` | `params` | 16@+0x0, 4@+0x10, 4@+0x14, 1@+0x18 |  |
| `_REGISTER_ENTITY_INTERACTION` | `params` | 16@+0x0, 4@+0x0, 4@+0x4, 16@+0x10, 4@+0x24 |  |
| `_REGISTER_ENTITY_INTERACTION` | `promptParams` | 16@+0x0, 4@+0x0, 4@+0x4, 4@+0x8, 8@+0xC, 16@+0x10, 8@+0x14, 16@+0x20, 4@+0x24, 4@+0x44, float@+0x50, 4@+0x54, 1@+0x58, 4@+0x5C, 4@+0x60 |  |
| `_REGISTER_GENERIC_INTERACTIVE_FOCUS` | `params` | 16@+0x0, 16@+0x10, 1@+0x20, 1@+0x21, 1@+0x22, 4@+0x24, 4@+0x28 |  |
| `_REGISTER_WORLD_TRIGGER_FROM_STRUCT` | `params` | 16@+0x0, 16@+0x10, float@+0x20, 4@+0x24, 1@+0x28, float@+0x2C, 1@+0x30 |  |
| `_SETUP_INTERACTION_PARAMETERS` | `parameters` | 16@+0x0, 8@+0x10 |  |
| `_SET_CAMERA_FILTER_TINT` | `tint` | 16@+0x0, 16@+0x10, float@+0x20 |  |
| `_SET_OUTCOME_COOLDOWN_FOR_INSTANCE` | `params` | 16@+0x4, 4@+0x14, 4@+0x20 |  |
| `_SET_PHOTO_MODE_FILTER_SETTINGS` | `settings` | 32@+0x0 |  |
| `_SET_PLAYER_LEAD_AND_CONVERSE_TARGET` | `params` | 1@+0x0, 1@+0x1 |  |
| `_SET_PLAYER_SPECIAL_ABILITY_PARAMS` | `params` | 8@+0x0, float@+0x8 |  |
| `_SET_PLAYER_WALK_AND_TALK_TARGET` | `params` | 32@+0x0, 1@+0x20, 8@+0x20, 1@+0x22 |  |
| `_SET_PLAYER_WORLD_TRIGGER_TARGET` | `target` | 4@+0x0, 16@+0x4, 16@+0x20 |  |
| `_START_PLAYER_SWITCH_SCENE` | `params` | 4@+0x0, 16@+0x4, 4@+0x14, 4@+0x18, 4@+0x1C, 4@+0x20, 1@+0x24, 1@+0x25, 1@+0x26, 1@+0x27 |  |
| `_TRIGGER_PLAYER_STORED_VEHICLE_REQUEST` | `params` | 4@+0x0, 1@+0x4, 1@+0x5 |  |
| `_TRY_GET_DATA_FOR_LOCATION` | `outData` | 8@+0x0 | 16@+0x0, 4@+0x0, 4@+0x4, 8@+0x8 |
| `_TRY_GET_INSTANCE_ATTRIBUTE_BITSET` | `outValue` |  | 8@+0x0 |
| `_TRY_GET_INSTANCE_ATTRIBUTE_GUID` | `outValue` |  | 16@+0x0 |
| `_TRY_GET_LOCATION_ATTRIBUTE_BITSET` | `outValue` |  | 8@+0x0 |
| `_TRY_GET_LOCATION_ATTRIBUTE_GUID` | `outValue` |  | 16@+0x0 |
| `_TRY_GET_LOCATION_ATTRIBUTE_STRING` | `outValue` |  | 8@+0x0 |
| `_TRY_GET_LOCATION_DISPLAY_INFO` | `outInfo` |  | 16@+0x0, 8@+0x10 |
| `_TRY_GET_LOCATION_SUBLOCATION_AT_INDEX` | `outSublocation` |  | 8@+0x0 |
| `_TRY_GET_LOCATION_TAG_TARGET` | `outTarget` |  | 8@+0x0 |
| `_TRY_GET_LOCATION_TEMPLATE` | `outTemplate` |  | 8@+0x0 |
| `_TRY_GET_LOCATION_ZONE_DISPLAY_INFO` | `outInfo` |  | 32@+0x0 |
| `_GET_NAMED_ROBBERY_SITE_INFO` | `outInfo` |  | float@+0x0, float@+0x4, float@+0x8, float@+0xC, 4@+0x10, 4@+0x14, 4@+0x18, 8@+0x18 |
| `_JUNCTION_GET_ENTRANCE_INFO` | `outInfo` |  | 16@+0x0, 32@+0x0, float@+0x10, 4@+0x14, 8@+0x18, 32@+0x20, 8@+0x20, 1@+0x28, 1@+0x29, 1@+0x2A, 1@+0x2B, 1@+0x2C, 4@+0x30, float@+0x34 |
| `_SET_ROBBERY_CONFIG_OVERRIDES` | `overrides` | float@+0x8, float@+0xC |  |
| `_SYNC_GET_DATA_LIST` | `outList` |  | 8@+0x0, 4@+0x8, 4@+0xC |
| `_TAG_GET_ACTOR_DATA` | `outData` |  | 32@+0x0, 32@+0x10 |
| `_TAG_GET_AI_COMBAT_GROUP_DATA` | `outData` | 8@+0x0 | 16@+0x0, 8@+0x0, 4@+0x10, float@+0x14, 4@+0x18, 4@+0x1C, 8@+0x20, float@+0x28, 8@+0x2C, 4@+0x34, 16@+0x38, 4@+0x48, 4@+0x60, 4@+0x64, 4@+0x70, 4@+0x74, 4@+0x78, 1@+0x7C, 1@+0x7D |
| `_TAG_GET_ANY_ENTITY_DATA` | `outData` |  | 32@+0x0, 32@+0x10 |
| `_TAG_GET_NODE_DATA` | `outData` |  | 32@+0x0, 32@+0x10 |
| `_TAG_GET_PED_DATA` | `outData` |  | 32@+0x0, 32@+0x20 |
| `_TAG_GET_PICKUP_DATA` | `outData` |  | 32@+0x0, 32@+0x20, 32@+0x30 |
| `_TAG_GET_PROP_DATA` | `outData` |  | 32@+0x0, 32@+0x10 |
| `_TAG_GET_SCENARIO_POINT_DATA` | `outData` |  | 32@+0x0, 32@+0x10 |
| `_TAG_GET_VEHICLE_DATA` | `outData` |  | 32@+0x0, 32@+0x10 |
| `_TAG_GET_VOLUME_DATA` | `outData` |  | 32@+0x0, 32@+0x20, 32@+0x40 |
| `_TAG_GET_WEAPON_PICKUP_DATA` | `outData` |  | 32@+0x0, 32@+0x20, 32@+0x30 |
| `_TASK_SETUP_ROBBERY_FIXTURE` | `outFixture` |  | 8@+0x0, float@+0x8, 16@+0x10, 4@+0x20, 4@+0x24 |
| `STAT_ID_GET_BOOL` | `statId` | 4@+0x0, 4@+0x4, 4@+0x8 |  |
| `STAT_ID_GET_DATE` | `statId` | 4@+0x0, 4@+0x4, 4@+0x8 |  |
| `STAT_ID_GET_DATE` | `date` |  |  |
| `STAT_ID_GET_FLOAT` | `statId` | 4@+0x0, 4@+0x4, 4@+0x8 |  |
| `STAT_ID_GET_INT` | `statId` | 4@+0x0, 4@+0x4, 4@+0x8 |  |
| `STAT_ID_IS_VALID` | `statId` | 4@+0x0, 4@+0x4, 4@+0x8 |  |
| `STAT_ID_SET_BOOL` | `statId` | 4@+0x0, 4@+0x4, 4@+0x8 |  |
| `STAT_ID_SET_FLOAT` | `statId` | 4@+0x0, 4@+0x4, 4@+0x8 |  |
| `STAT_ID_SET_INT` | `statId` | 4@+0x0, 4@+0x4, 4@+0x8 |  |
| `_STAT_ID_GET_UINT64` | `statId` | 4@+0x0, 4@+0x4, 4@+0x8 |  |
| `_STAT_ID_GET_UINT64` | `outValue` |  | 8@+0x0 |
| `_STAT_ID_INCREMENT_FLOAT` | `statId` | 4@+0x0, 4@+0x4, 4@+0x8 |  |
| `_STAT_ID_INCREMENT_INT` | `statId` | 4@+0x0, 4@+0x4, 4@+0x8 |  |
| `_STAT_ID_SET_GREATER_INT` | `statId` | 4@+0x0, 4@+0x4, 4@+0x8 |  |
| `EVENTS_UI_PEEK_MESSAGE` | `eventData` |  | 16@+0x0, 8@+0x10 |


## Natives renamed

The old name stays an alias.

| Native | Was | Why |
|---|---|---|
| `_STAT_HUNTING_SET_COMPLETED` | `_STAT_HUSTLE_RESULT` | its listener counts `huntingsetscompleted` for the set and in total (`+0x3317B70`) |
| `_STATS_CHALLENGE_ADD_SHOTS` | `_STATS_CHALLENGE_NEW_BEST` | adds shots, hits and bullseyes to the running challenge (`+0x331AC50`) |
| `_STAT_FISH_LOST` | `_STAT_FISH_WEIGHED` | its listener counts `totallost` for the species (`+0x3318080`) |
| `_STAT_POOL_GAME_STARTED` | `_STAT_POOL_GAME_EXIT` | its listener counts `gamesstarted` (`+0x331B770`, the counter made at `+0x5731DF2`) |
| `_SET_PLAYER_ACTION_TAG` | `_SET_PLAYER_ACTION_PROMPT_PROFILE` | sets the field `Tag` of the action, a 64-bit name hash (`+0x36CC560`) |
