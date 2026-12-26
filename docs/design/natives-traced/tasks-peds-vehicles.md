# Natives traced: tasks, peds, vehicles and weapons

The evidence for the rows of `tools/natives/traced/tasks-peds-vehicles.tsv`: TASK, PED, VEHICLE, WEAPON, ANIMSCRIPT, EVENT, POPULATION, AITRANSPORT, AICOVERPOINT, PROPSET and COLLECTABLE.
How a handler reads its cells, what the confidences mean and everything read before is in
[NATIVES-TRACED.md](../NATIVES-TRACED.md). Offsets are from the image base of build 1.0.2.1.
Everything here was read in the executable; nothing was run.

## Tasks

Read in the C a decompiler makes of the handlers and of what they call, each named place checked there. A name such as `taskValue174` or `nodeFlag28` says where the value is kept and nothing more: what reads it was not found.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `ADD_COVER_POINT` | `heading` | `f2` | radians: times 40.58 (256 for a full turn) it is the cover's packed direction (`+0x632C70`) |
|  | `usage` | `i3` | the cover's usage, switched on at `+0x632C70` |
|  | `height` | `i4` | 0, 1 or 2, turned into the cover's height by a table (`+0x44F8460`) |
|  | `arc` | `i5` | picks the two angles of the cover's arc from a table (`+0xC4E6A0`) |
|  | `unused8` | `b6` | stored in the request; what builds the cover point does not read it (`+0x632C70`) |
| `_ASSISTED_MOVEMENT_GET_ROUTE_PROGRESS` | `outProgress` | `ref0` | gets the route's number at `+0x1140` (`+0x451C0E0`) |
| `_ASSISTED_MOVEMENT_SET_ROUTE_POINT_STRENGTH` | `route:Hash` | `i0` | compared with each route's own `+0x112C` (`+0x4ABD520`) |
|  | `strength` | `f1` | written to the route's points |
|  | `pointIndex` | `i2` | -1 for all; else below the route's count (`+0x1124`) |
| `_ASSISTED_MOVEMENT_SET_STRENGTH` | `strength` | `f0` | held to 0..1 (`+0x451BEF0`) |
|  | `secondStrength` | `f1` | held to 0..1 |
| `_BREACH_DOOR` | `breachType` | `i2` | 1 takes another way in than the rest (`+0x44F8090`) |
| `CAN_START_ITEM_INTERACTION` | `args` | `ref1` | the block _START_ITEM_INTERACTION takes (`args` there), read up to 0x48 bytes |
| `_CLEAR_PED_TASKS_ADVANCED` | `resetCrouch` | `b1` | goes where CLEAR_PED_TASKS puts its resetCrouch (`+0x44F74C0`, `+0x9C4A90`); only with resetMovement |
|  | `clearPrimary` | `b3` | the second argument of `+0x5C79E80`: CLEAR_PED_TASKS passes TRUE, CLEAR_PED_SECONDARY_TASK FALSE |
|  | `clearSecondary` | `b4` | its third argument: both of those natives pass TRUE, and it is all CLEAR_PED_SECONDARY_TASK asks for |
|  | `resetMovement` | `b5` | resets the ped's movement component (`+0x5419180`); needed for resetCrouch to matter |
| `CLEAR_PED_TASKS_IMMEDIATELY` | `removeFromVehicle` | `p1` | worker `+0x1C97B40` calls `+0x5D0E900` only when set: it takes the ped out of the vehicle or off the mount it is on (component `+0x4DD7540`), and every occupant of its own seats |
| `_CLEAR_SCRIPT_TASK` | `endOption` | `b2` | the first argument of the task's own can-it-end test (virtual `+0x30`, called at `+0x44F73B0`) |
| `_CONFIGURE_CLOTHING_HEAT` | `heatValue` | `i0` | kept as the entry's `+4` (`+0x5806260`) |
|  | `item:Hash` | `i1` | the entry's key, added when it is new (`+0x2637350`) |
|  | `active` | `b2` | kept as the entry's `+8` |
| `_CREATE_ANIM_CLIP_NODE` | `nodeValue2C` | `f1` | kept in the clip's data at `+0x2C` |
|  | `nodeValue30` | `i2` | kept in the clip's data at `+0x30`, copied on at `+0x4353800` |
|  | `nodeValue34` | `i3` | kept in the clip's data at `+0x34` |
|  | `nodeValue3C` | `i4` | kept in the clip's data at `+0x3C` |
|  | `nodeFlag28` | `b5` | kept in the node at `+0x28` |
| `_CREATE_ANIM_CLIP_NODE_FROM_DICTIONARY` | `dictionary:Hash` | `i0` | binary search by hash in the sorted table of dictionaries (`+0x5B17990`) |
|  | `entry:Hash` | `i1` | binary search by hash in the dictionary's own sorted entries |
|  | `nodeFlag28` | `b2` | kept in the node at `+0x28`, as _CREATE_ANIM_CLIP_NODE's last |
| `_CREATE_ANIM_ITEM_NODE` | `animItem` | `i0` | the first entry of the node's weighted list, with weight 1.0 (`+0x1D006D0`) |
|  | `nodeValue58` | `f1` | kept in the node at `+0x58`; who reads it was not found |
|  | `nodeValue50` | `i2` | kept in the node at `+0x50` |
|  | `nodeFlag72` | `b3` | kept in the node at `+0x72` |
|  | `nodeFlag73` | `b4` | kept in the node at `+0x73` |
|  | `nodeValue6C` | `i5` | kept in the node at `+0x6C` |
| `_CREATE_ANIM_MOTION_NODE` | `motionValue8` | `i2` | kept in the motion's settings at `+0x8` |
|  | `motionValueC` | `i3` | kept at `+0xC` of the settings |
|  | `motionValue10` | `f4` | kept at `+0x10` of the settings |
|  | `nodeValue118` | `i5` | kept in the node at `+0x118` |
|  | `nodeValue110` | `i6` | kept in the node at `+0x110` |
|  | `nodeValue114` | `i7` | kept in the node at `+0x114` |
|  | `rotationA:Vector3` | `vec8` | normalised before it is kept in the node (`+0x5E86770`) |
|  | `rotationB:Vector3` | `vec9` | normalised before it is kept in the node |
|  | `nodeFlag28` | `b10` | kept in the node at `+0x28`, as _CREATE_ANIM_CLIP_NODE's last |
| `_CREATE_ANIM_MOTION_NODE_EXTENDED` | `motionValue8` | `i2` | as in _CREATE_ANIM_MOTION_NODE |
|  | `motionValueC` | `i3` | as in _CREATE_ANIM_MOTION_NODE |
|  | `motionValue10` | `f4` | as in _CREATE_ANIM_MOTION_NODE |
|  | `nodeValue118` | `i5` | as in _CREATE_ANIM_MOTION_NODE |
|  | `nodeValue110` | `i6` | as in _CREATE_ANIM_MOTION_NODE |
|  | `nodeValue114` | `i7` | as in _CREATE_ANIM_MOTION_NODE |
|  | `rotationA:Vector3` | `vec8` | as in _CREATE_ANIM_MOTION_NODE |
|  | `rotationB:Vector3` | `vec9` | as in _CREATE_ANIM_MOTION_NODE |
|  | `motionScaleA` | `f10` | kept with the node's further settings (`+0x5E864B0`) |
|  | `motionScaleB` | `f11` | kept with the node's further settings |
|  | `motionMode` | `i12` | kept with the node's further settings |
|  | `flags` | `i13` | taken apart by bits, 0x10 among them (`+0x5E864B0`) |
|  | `limitA` | `f14` | spread into a vector of the node's settings |
|  | `limitB` | `f15` | spread into a vector of the node's settings |
|  | `limitC` | `f16` | spread into a vector of the node's settings |
|  | `nodeFlag28` | `b17` | as in _CREATE_ANIM_CLIP_NODE |
| `_CREATE_ANIM_TARGET_NODE` | `rotation:Vector3` | `vec0` | normalised as a rotation before it is kept (`+0x2130D70`) |
|  | `offset:Vector3` | `vec1` | kept in the node at `+0x70` |
|  | `nodeValue80` | `f2` | kept in the node at `+0x80` |
|  | `nodeValue84` | `f3` | kept in the node at `+0x84` |
|  | `nodeFlag90` | `b4` | kept in the node at `+0x90` |
| `_CREATE_SCENARIO_POINT_ATTACHED_TO_ENTITY` | `nameHash:Hash` | `i1` | looked up in a table keyed by name hash (`+0x439DF40`) |
|  | `pointFlag27` | `b2` | bit 27 of the point's flags `+0x50`; on for the points of CREATE_SCENARIO_POINT_HASH |
|  | `pointFlag25` | `b3` | bit 25 of the same flags; on for the same points |
| `CREATE_SCENARIO_POINT_HASH` | `pointFlag24` | `p7` | bit 24 of the point's flags (`+0x4487380`); the scripts pass 1 |
| `CREATE_SCENARIO_POINT_HASH_ATTACHED_TO_ENTITY` | `pointFlag24` | `p8` | the same bit 24 |
|  | `existingPoint` | `entity0` | the point's own handle; empty for a new one, and nothing is made when the handle is in use (`+0x4487380`) |
| `_CREATE_WAYPOINT_RECORDING_PLAYBACK` | `waypointRecording` | `i1` | the recording's id, kept as the request's own (`+0x2E12F40`) |
|  | `playbackFlags` | `i2` | 0 takes the recording's default (`+0x1B35550`, `+0x5852B30`) |
|  | `playbackValue330` | `i3` | kept in the playback at `+0x330`; the scripts pass 0 |
|  | `playbackValue340` | `i4` | kept in the playback at `+0x340`; the scripts pass 0 |
| `_CREATE_WAYPOINT_RECORDING_REQUEST` | `recordingName:Hash` | `i0` | looked up in a table keyed by hash (`+0x2E0F7E0`) |
| `_DISABLE_PED_ITEM_INTERACTION` | `disable` | `b1` | sets or clears bit 45 of the interaction's flags `+0x530` (`+0x308A8B0`) |
| `DOES_SCRIPTED_COVER_POINT_EXIST_AT_COORDS` | `requireTagA` | `p2` | also asks for the vehicle's tag 0x9D9049B2 (`+0x4C0C2E0`) |
|  | `requireTagB` | `p3` | also asks for the vehicle's tag 0x25C77B1E |
| `_EASE_PED_OUT_OF_INTIMIDATED_TASK` | `exitFlag0` | `b1` | TRUE sets bit 0 of the task's `+0x2F0`, FALSE bit 7 (`+0x44F6F20`) |
| `_EASE_PED_OUT_OF_SCENARIO_TOWARDS_COORD` | `exitReason1C` | `b1` | the exit request's reason is 0x1C with TRUE, 0x27 with FALSE (`+0x5E536B0`) |
| `_FACTION_COMPOUND_METRIC_EVENT` | `faction:Hash` | `i0` | first value of the metric event (`+0x332E600`), beside the compound |
|  | `metricValue` | `i2` | third value of the metric event (`+0x18`) |
| `_FACTION_COMPOUND_METRIC_UPDATE` | `faction:Hash` | `i0` | first value of the metric event, as in _FACTION_COMPOUND_METRIC_EVENT |
|  | `metricValue` | `i2` | third value of the metric event |
| `_FIND_CLOSEST_POINT_ON_ROAD` | `args` | `any0` | a script block |
| `_FIND_CLOSEST_VEHICLE_NODE` | `args` | `any0` | a script block (`+0x1A2E900`) |
| `FIND_SCENARIO_OF_TYPE_HASH` | `searchOption20` | `p5` | two bytes at `+0x20` and `+0x22` of the search's settings (`+0x4486D90`) |
|  | `searchOption31` | `p6` | the byte at `+0x31` of the search's settings |
| `_FIND_SCENARIO_POINTS_IN_SCRIPT_AREA` | `scenarioType:Hash` | `hash2` | turned into a scenario type's index (`+0x4A56A0`); 0 for any |
|  | `checkPointState` | `b3` | TRUE also tests each point's `+0x70` before it is taken (`+0x44869E0`) |
|  | `unused7` | `b6` | not among the arguments the worker reads (`+0x44869E0`) |
| `_FIND_SCENARIO_POINTS_IN_VOLUME` | `scenarioType:Hash` | `hash2` | turned into a scenario type's index (`+0x4A56A0`); 0 for any |
|  | `checkPointState` | `b3` | as in _FIND_SCENARIO_POINTS_IN_SCRIPT_AREA |
|  | `unused7` | `b6` | as in _FIND_SCENARIO_POINTS_IN_SCRIPT_AREA |
| `_GET_ANIM_ITEM_CLIP_DATA` | `outItem` | `ref1` | the item's hash at `+0x14` (`+0x584C1B0`) |
|  | `outClip` | `ref2` | the item's `+0x18` |
|  | `outNumberA` | `ref3` | the first of three numbers of the clip |
|  | `outNumberB` | `ref4` | the second |
|  | `outNumberC` | `ref5` | the third |
|  | `outFlag` | `ref6` | a byte widened to 32 bits |
| `_GET_ANIM_ITEM_MOTION_CLIP` | `outItem` | `ref1` | the item's hash at `+0x14` (`+0x5947240`) |
|  | `outMotionClip` | `ref2` | the item's motion clip |
| `_GET_AVAILABLE_ITEM_INTERACTION` | `filterA` | `i1` | the first of the two filters of the search (`+0x44F63C0`) |
|  | `filterB` | `i2` | the second, looked up at `+0x24AF920` |
| `_GET_IS_CARRIABLE_BLOCKED_FOR_PED` | `carriable:Entity` | `entity2` | resolved as any entity (`+0x44F6110`) |
|  | `withoutFirstTest` | `b2` | TRUE leaves out the test `+0x51D0D80` of the carriable |
| `_GET_ITEM_INTERACTION_ITEM_COUNT` | `current` | `b1` | as in GET_ITEM_INTERACTION_ITEM_ID (`+0x44F5E60`) |
| `GET_ITEM_INTERACTION_ITEM_ID` | `current` | `b1` | TRUE: the interaction running now (`+0x4F3E9A0`); FALSE: only while two overlap, the second of them (`+0x558120`) |
| `GET_ITEM_INTERACTION_PROMPT_PROGRESS` | `current` | `b1` | as in GET_ITEM_INTERACTION_ITEM_ID (`+0x44F5DC0`) |
| `_GET_PED_RIDING_VEHICLE` | `anyState3164` | `b1` | FALSE also wants the byte `+0x3164` of the ped's riding state to be 1 (`+0x44F56F0`) |
| `_GET_POSITION_ALONG_ROUTE` | `distance` | `f1` | added to the route's own position to find the point (`+0x55B0E10`) |
| `_GET_SCENARIO_POINT_PED_IS_USING` | `secondSlot` | `p1` | picks the second of the ped's two scenario point slots (`+0x5130F70`) |
| `_GIVE_PED_GETUP_OVERRIDE` | `animItem` | `i1` | the first entry of a weighted list with weight 1.0, as _CREATE_ANIM_ITEM_NODE's (`+0x1BA5CC0`) |
|  | `entryName:Hash` | `i2` | looked up in a table keyed by name hash (`+0x44F4C80`); 0 skips the lookup |
|  | `entryPart:Hash` | `i3` | goes with entryName; 0 skips the lookup |
|  | `blendDuration` | `f4` | kept beside the clip at `+0xC0`; the scripts pass 0.125 |
| `_HANDOVER_ITEM_TO_PED` | `handoverType` | `i2` | 0 does nothing; 1, 2 and 3 pick another kind of handover (`+0x36C4C40`) |
| `_IS_LOOT_TASK_INTERRUPTIBLE` | `allowUnavailableLoot` | `b1` | with the loot's flag 8 it also counts a loot that cannot be found any more (`+0x134C740`) |
| `IS_PED_EXITING_SCENARIO` | `includeEarlyExit` | `p1` | `+0x20F3280`: TRUE also counts a scenario task told to leave early (`+0x6A0 & 0x13DCC`) and its state 15; without it only states 14 and 16 to 18 count |
| `_IS_PED_RUNNING_ITEM_USE_TASK` | `onlyInteracting` | `b1` | TRUE also wants the item interaction to be in its state 11 (`+0x44F4010`) |
| `IS_PED_RUNNING_TASK_ITEM_INTERACTION` | `started` | `b1` | TRUE also wants the interaction to be in its state 2 (`+0x20F44F0`) |
| `_IS_SCENARIO_OCCUPIED` | `includeUseCount` | `b1` | TRUE also answers yes when the point's own number at `+0x1E` is not 0 (`+0x53B7C50`) |
| `_IS_WORLD_ITEM_INTERACTED_BY_PED` | `ped:Ped` | `entity` | resolved as a ped, whose item interaction is looked at (`+0x44F3930`) |
|  | `worldItem:Object` | `entity2` | resolved as any entity and tested to be an object (`+0x30` is 4) |
| `_IS_WORLD_ITEM_USED_BY_PED` | `ped:Ped` | `entity` | resolved as a ped (`+0x44F3870`) |
|  | `worldItem:Object` | `entity2` | tested to be an object |
| `_OPEN_LIST_MENU_AT_COORDS` | `menuId` | `i2` | kept at `+0x18` of the message that opens the menu (`+0x225E270`) |
| `_REQUESTED_SCENARIOS_ARE_LOADED` | `priority` | `i0` | compared with each request's own number (`+0x10`): requests below it are not waited for (`+0x44815D0`) |
| `_REQUEST_CARRIABLE_ENTITY_MOVE_TO_SOCKET` | `carriable:Entity` | `entity2` | resolved as any entity and moved (`+0x44F1D40`) |
|  | `socket:Hash` | `hash2` | compared with the names of the ped's sockets (`+0x3043640`) |
|  | `socketIndex` | `i3` | compared with the socket's own number `+0xA8` |
|  | `immediate` | `b4` | sets bits 7 and 20 of the carry flags `+0x230` and skips the wait for a running move (`+0x17B7110`) |
| `_REQUEST_TASK_INTERACTION_STATE_TRANSITION` | `state:Hash` | `i1` | looked up among the interaction's states (`+0x2F78AC0`); 0 takes the next one |
|  | `allowSameState` | `b2` | FALSE refuses a change to the state it is in (`+0x44F1BB0`) |
| `_SELECT_ANIM_ITEM` | `category:Hash` | `i0` | what the database of anim items is asked for (`+0x5B55270`) |
|  | `conditionF8` | `i2` | kept at `+0xF8` of the search's conditions (`+0x17DBF80`) |
|  | `conditionFC` | `i3` | kept at `+0xFC` of the conditions |
|  | `condition12C` | `i4` | one byte at `+0x12C` |
|  | `condition12D` | `i5` | one byte at `+0x12D` |
|  | `condition120` | `f6` | kept at `+0x120` |
|  | `conditionSet:Hash64` | `any7` | a handle: masked, checked against its table's count and used as a slot (`+0x17DBF80`); never an address |
|  | `condition110` | `i8` | 16 bits at `+0x110` |
|  | `condition114` | `i9` | one byte at `+0x114` |
|  | `condition12E` | `i10` | one byte at `+0x12E` |
|  | `condition115` | `i11` | one byte at `+0x115` |
|  | `condition112` | `i12` | 16 bits at `+0x112` |
|  | `condition118` | `i13` | kept at `+0x118` |
|  | `condition12F` | `i14` | one byte at `+0x12F` |
|  | `condition130` | `i15` | one byte at `+0x130` |
|  | `excludedItems` | `ref16` | a script array: count at 8, item size at `+0x10`, items from `+0x28`; a zeroed buffer is an empty one |
|  | `condition100` | `i17` | kept at `+0x100` |
| `SET_ANIM_RATE` | `parameter:Hash` | `i1` | compared with the names of the emitter's parameters (`+0x4ED6360`) |
|  | `rateFlag10` | `b3` | TRUE sets the byte at 16 of the parameter's entry, beside its value and time (`+0x4ED6360`) |
| `_SET_DESIRED_ITEM_INTERACTION_MODE` | `modeOption2` | `b2` | sets the request's option 2 beside the mode (`+0x580`, `+0x44EEFF0`) |
| `_SET_EFFECTS_PREVIEW_FOR_ITEMS` | `items` | `any0` | a script array of item hashes (`+0x44EEE80`) |
| `SET_ENABLE_SPEED_RESTRAIN_FOR_WAYPOINT_RECORDING_LEADER` | `waypointRecording` | `i0` | looked up in the waypoint recordings (`+0x2AA6C00`); bit 5 of the recording's `+0x21B` is the toggle |
| `_SET_ENTITY_LIST_MENU_HIGHLIGHT` | `menuEntry` | `i0` | posted as it is to the menu's queue (`+0x44EED10`) |
| `_SET_FLYING_VEHICLE_FACE_TARGET` | `vehicle:Vehicle` | `entity` | the flying vehicle whose task and flight model get the target (`+0x44EE800`) |
|  | `enable` | `b1` | the switch itself, bit 21 of the vehicle's flags and bit 0 of the task's `+0x368` |
|  | `headingOffset` | `f2` | radians, a quarter turn added, wrapped (`+0x44EE800`); below 0 none |
|  | `targetEntity:Entity` | `entity2` | resolved when it is not empty, else the coordinates are used |
|  | `turnRate` | `f5` | held to 1..10 |
|  | `headingLimit` | `f6` | radians, a quarter turn added, wrapped |
| `_SET_HELI_WAYPOINT_PLAYBACK_OVERRIDE` | `overrideValue` | `f1` | stored whole at `+0x878` of the vehicle's task component |
| `_SET_ITEM_EFFECTS_PREVIEW` | `item:Hash` | `i0` | looked up in the item data (`+0xB1ED80`) |
| `_SET_ITEM_EFFECT_METER_ACTIVE` | `meter` | `i0` | 0, 1 or 3: which of three meters (`+0x44EE250`) |
|  | `active` | `b1` | kept as the meter's state byte |
|  | `instant` | `b2` | handed to the meter's listeners beside the state |
| `_SET_ITEM_INTERACTION_STATE` | `blendTime` | `p2` | kept at `+0x424`; below 0 takes the state's own (`+0x308B470`) |
| `_SET_NEW_WAYPOINT_AT_COORD` | `waypointType` | `i3` | kept as 16 bits in the new waypoint (`+0x44EDDA0`); the scripts pass 0 |
| `_SET_PED_ITEM_INTERACTION_OVERRIDE` | `enable` | `b2` | FALSE clears the override (`+0x44EDAB0`) |
|  | `overrideFlag` | `b3` | kept beside the override at `+0x5C` |
|  | `overrideHandle` | `any1` | kept whole at `+0x50` of the ped's component (`+0x44EDAB0`) |
| `_SET_SCRIPTED_PLAYER_MOVE_SPEED_MULTIPLIER` | `enable` | `b1` | the byte beside the multiplier (`+0x6D31444`) |
| `_SET_SCRIPTED_VEHICLE_CHASE_PARAMS` | `chaseValue920` | `i1` | above 0: kept at `+0x920` of the vehicle's task component; below 0 the call does nothing |
|  | `chaseValue924` | `f2` | above 0: kept at `+0x924` |
| `SET_TEAM_CARRIABLE_ENTITY` | `flags` | `i1` | stored whole as the 16 flag bits at `+0x90E` of the carry task; bit 6 (`0x40`) cleared makes it let go of something (`+0x104B360`) |
| `_SET_TEMP_VEHICLE_MISSION_TASK_PARAMS` | `missionFlag5` | `b1` | bit 5 of the 16 flag bits at `+0x510` |
|  | `missionValue590` | `i2` | above 0: kept at `+0x590`; below 0 the call does nothing |
|  | `missionValue598` | `f3` | above 0: kept at `+0x598` |
|  | `missionValue594` | `i4` | not 0: kept at `+0x594` |
|  | `missionFlag6` | `b5` | bit 6 of the same flag bits |
|  | `missionFlag7` | `b6` | bit 7 of the same flag bits |
| `_STROLL_IN_AREA` | `flags` | `i3` | the stroll task's `+0x428`; bit 1 leaves out a check of the partner (`+0x3A61630`) |
|  | `strollStyle:Hash` | `hash4` | `+0x224`, looked up by hash and set once at the start (`+0x3A5E510`) |
| `_STROLL_WITH_PED` | `flags` | `i2` | the stroll task's `+0x428`, as in _STROLL_IN_AREA |
|  | `strollStyle:Hash` | `i3` | `+0x224`, looked up by hash (`+0x3A5E510`) |
| `_STUFF_ROBBERY_ITEM_FOR_PED` | `stuffingMode` | `i1` | 0, 1 or 2; anything else does nothing (`+0x447B930`) |
|  | `siteGroup` | `i3` | with the site's hash and itemIndex the key of the robbery item (`+0x17AC7D0`) |
|  | `itemIndex` | `i4` | the last part of the item's key; below 0 finds nothing (`+0x55A9A0`) |
|  | `lootObject:Entity` | `entity2` | an object given beside the site's key (`+0x447B930`) |
|  | `otherPed:Entity` | `entity3` | resolved as a ped and given to the task (`+0x3444220`) |
|  | `animation:Hash` | `hash7` | kept at `+0x158` of the task when not 0 (`+0x3444450`) |
|  | `taskFlag1C0` | `b9` | kept at `+0x1C0` of the task; TRUE also sets `+0x1D8` (`+0x344A4D0`) |
| `_STUFF_ROBBERY_ITEM_FROM_OBJECT` | `siteGroup` | `i2` | as in _STUFF_ROBBERY_ITEM_FOR_PED |
|  | `itemIndex` | `i3` | as in _STUFF_ROBBERY_ITEM_FOR_PED |
|  | `lootObject:Object` | `entity2` | resolved as an object (`+0x133BBD0`) |
| `_TAKE_ITEM_INTERACTION_ENTITY` | `fromFinishedInteraction` | `b1` | TRUE takes it from an interaction in its state 8 (`+0x114EB90`); FALSE from the running one |
| `TASK_ANIMAL_ALERTED` | `durationMs` | `p2` | times 0.001 into both ends of the task's random duration (`+0x6C8`, `+0x6CC`, drawn at `+0x1A90170`); the scripts pass -1 |
| `TASK_ANIMAL_UNALERTED` | `taskFlag21C` | `p3` | kept at `+0x21C` of the task; nothing but the copy of the task that reads it was found |
|  | `withoutModelSettings` | `p4` | `+0x381`: TRUE as when the animal has no settings of its own (`+0x19A6D20`) |
| `TASK_BARK` | `alternateClip` | `b2` | TRUE takes the clip 0x08322EB1, FALSE 0x2C823F84 (`+0x4A2E290`) |
| `_TASK_BOARD_VEHICLE` | `seat:Hash` | `p3` | compared with the names of the vehicle's seats (`+0x1CA78D0`); 0 for any |
|  | `moveBlendRatio` | `f4` | kept as the boarding request's walk speed (`+0x59BAB00`) |
| `_TASK_CHECK_ITEM_INTERACTION_STATE` | `conditions` | `any1` | a block: least and most time in the state at 0 and 4, least and most progress at 8 and 12 (0 or less skips each), flag bits at 16 (`+0x44F7C20`) |
| `_TASK_CLEAR_ITEM_INTERACTION` | `interactionFlag4` | `b1` | TRUE sets bit 4 of the interaction's `+0x518`, FALSE bit 0 (`+0x44F7900`) |
|  | `releaseEntity` | `b2` | runs the same release as _TAKE_ITEM_INTERACTION_ENTITY (`+0x308B920`) |
|  | `fromFinishedInteraction` | `b3` | picks the interaction by `+0x114EB90` in place of the running one |
| `_TASK_CLEAR_ITEM_INTERACTION_SECONDARY` | `keepItem` | `b1` | as in _TASK_CLEAR_ITEM_INTERACTION (`+0x44F79C0`) |
|  | `releaseEntity` | `b2` | releases the held entity first (`+0x308B9D0`) |
| `TASK_CLIMB_LADDER` | `climbValue0` | `p1` | the first number of the climb's settings (`+0x44EB3A0`) |
|  | `climbFlagC` | `b2` | the byte at 12 of the climb's settings |
|  | `climbFlagD` | `p2` | the byte at 13 of the climb's settings |
|  | `climbValue4` | `f4` | the second number of the climb's settings |
|  | `climbFlag30` | `p3` | the byte at `+0x30` of the climb's settings |
| `TASK_COMBAT_ANIMAL_WARN` | `flags` | `p2` | the task's 16 flag bits (`+0x178`): 1 a random time between warnings, 2 give up when the target is not faced or near (`+0x2E9BF40`), 4 a distance check, 8 react when health falls below its limit |
| `TASK_COMBAT_HATED_TARGETS` | `searchRadius` | `f2` | `+0x234`, the radius of the search for targets round the coordinates (`+0x192BDA0`) |
|  | `combatFlags` | `i4` | masked to 28 bits into `+0x270`, given to the combat task's `+0x348`, where TASK_COMBAT_PED's combat flags go |
|  | `flags` | `i5` | the task's option byte `+0x288`: 1 search round the ped instead of the coordinates, 4 a timed end, 8 no default threat response flag, 0x20 no search, 0x40 passed on inverted |
|  | `combatStyle:Hash` | `i6` | `+0x2A0`, given to the combat task's `+0x304`; the scripts pass 0xC91D8B07, one of the style hashes TASK_COMBAT_PED gets |
| `TASK_COMBAT_PED` | `combatFlags:int` | `hash2` | masked to 28 bits into the combat task's `+0x348` (`+0x44EAAB0`) |
|  | `threatResponseFlags` | `i3` | the threat response's flags `+0x340`: 0x10 is the default TASK_COMBAT_HATED_TARGETS sets, 4 and 8 pick the first response (`+0x1188600`) |
|  | `durationMs` | `combatFlags` | times 0.001, the task's time (`+0x44EA980`); the scripts pass -1 or 0 |
|  | `combatStyle:Hash` | `threatResponseFlags` | `+0x304`, handed to the combat task's `+0x11C`; the scripts pass hashes such as 0xC470AF78 |
| `TASK_COMBAT_PED_AT_COORDS` | `areaCenter:Vector3` | `entity2` | copied whole as a vector to `+0x110` and subtracted from positions (`+0x46CC1B0`); never looked up as an entity |
|  | `areaHeading` | `f2` | sine and cosine of it (`+0x5F40770`, `+0x5F407B0`) turn the area's extents |
| `TASK_CONFRONT` | `args` | `p2` | a block: the other ped at 0, 64-bit flags at 16, a script array at 24, a float above 0 at 32 (`+0x5E52C50`) |
| `_TASK_DISEMBARK_VEHICLE` | `seat:Hash` | `p3` | turned into a seat by name as _TASK_BOARD_VEHICLE's (`+0x1CA78D0`); 0 for none |
|  | `moveBlendRatio` | `p4` | kept where _TASK_BOARD_VEHICLE keeps its walk speed |
| `_TASK_DOG_CONFRONT` | `holdPosition` | `b2` | the task's `+0x1B4`: TRUE leaves out the distance tests that make the dog move or stop (`+0x4A2F6B0`, `+0x4A30840`) |
|  | `distance` | `f3` | the task's `+0x1B8`, compared squared with the distance to the ped; below 0 the game's own |
|  | `stoppingRange` | `f4` | the task's `+0x1BC`, 0.1 less is the distance its walk stops at (`+0x4A30060`); below 0 the game's own |
|  | `unused8` | `f5` | handed to the give-task call only |
| `_TASK_DROP_ENTITY` | `args` | `ref1` | a block of 0x3C bytes and more, with the entity at 4 and script arrays at `+0x28` and `+0x38` (`+0x44E9C40`) |
| `_TASK_ENTER_NEAREST_VEHICLE` | `pedAndVehicle` | `ref0` | two entities: the ped at 0, the vehicle at `+0x10`; empty for the nearest (`+0x4BFC2E0`) |
| `_TASK_ENTITY_INTERACTION` | `args` | `ref1` | the block _TASK_VEHICLE_STORAGE_INTERACTION takes (`+0x44D60B0`) |
| `TASK_EVASIVE_ANIM` | `flags` | `p2` | masked to 21 bits into the task's flags `+0x280` (bits 1, 2, 4, 8, 0x10, 0x20, 0x40, 0x100 tested) |
| `TASK_EVERYONE_LEAVE_VEHICLE` | `onlyPlayers` | `b1` | TRUE skips every occupant that is not a player, by IS_PED_A_PLAYER's own test (`+0x4E52850`) |
| `_TASK_FACTION_PEDS_IN_AREA_WALK_AWAY` | `radius` | `f2` | squared and compared with distances (`+0x4BDE1D0`) |
| `_TASK_FLEE_COORD_ADVANCED` | `fleeDistance` | `f4` | held to 10000; 0 or less for none (`+0x734`, `+0xD179E0`) |
|  | `fleeTime` | `i5` | milliseconds (`+0x12C`, `+0x134`); below 1 becomes -1, no end (`+0xD170D0`) |
|  | `followedEntity:Entity` | `entity2` | the 16 bytes handed to the flee task's builder beside the via point (`+0x5B4DBC0`) |
| `TASK_FLEE_COORD_VIA` | `fleeFlags` | `p11` | 64 flag bits, or'ed with 0x400 and taken apart at `+0x5B4DBC0` |
| `_TASK_FLEE_COORD_VIA_ADVANCED` | `fleeFlags:Hash64` | `any4` | 64 flag bits, each taken apart by shifts at `+0x5B4DBC0`; never an address |
|  | `fleeType` | `duration` | the cell goes where fleeType goes in _TASK_FLEE_COORD_ADVANCED (`+0x44E95E0`) |
|  | `fleeDistance` | `f5` | as in _TASK_FLEE_COORD_ADVANCED |
|  | `fleeTime` | `i6` | as in _TASK_FLEE_COORD_ADVANCED |
|  | `followedEntity:Entity` | `entity2` | as in _TASK_FLEE_COORD_ADVANCED |
| `_TASK_FLEE_PED_ADVANCED` | `fleeDistance` | `f4` | as in _TASK_FLEE_COORD_ADVANCED |
|  | `fleeTime` | `i5` | as in _TASK_FLEE_COORD_ADVANCED |
|  | `followedEntity:Entity` | `entity3` | as in _TASK_FLEE_COORD_ADVANCED (`+0x44E9250`) |
| `TASK_FLEE_PED_VIA` | `fleeFlags` | `p9` | 64 flag bits, as TASK_FLEE_COORD_VIA's (`+0x44E8EC0`) |
| `_TASK_FLEE_PED_VIA_ADVANCED` | `fleeFlags:Hash64` | `any4` | 64 flag bits, as in _TASK_FLEE_COORD_VIA_ADVANCED |
|  | `fleeDistance` | `f5` | as in _TASK_FLEE_COORD_ADVANCED |
|  | `fleeTime` | `i6` | as in _TASK_FLEE_COORD_ADVANCED |
|  | `followedEntity:Entity` | `entity3` | as in _TASK_FLEE_COORD_ADVANCED |
| `TASK_FLYING_CIRCLE` | `unused5` | `p5` | the handler passes it only to the task builder, which does not use it as a value |
|  | `radius` | `p6` | kept at `+0x2F4` of the circling task, where TASK_SHARK_CIRCLE_COORD's last goes too; the scripts pass 3 to 50 |
| `TASK_FLY_TO_COORD` | `flightFlag310` | `p5` | kept at `+0x310` of the flight's settings (`+0x44E8AC0`) |
|  | `flightFlag312` | `p6` | kept at `+0x312` of the same |
| `TASK_FOLLOW_AND_CONVERSE_WITH_PED` | `moveSpeed` | `f4` | 0 or more: the length given to the wanted movement (`+0x5CC`, `+0x4B2D160`); below 0 the task's own |
|  | `followDistance` | `f5` | 0 or more replaces the task's distance of 3.5 (`+0x5AC`, `+0x4B2ED10`) |
|  | `flags` | `any6` | the task's 64-bit flags `+0x530`; bit 1 is always added; 0x70 makes it take the offset |
|  | `offsetX` | `f7` | first part of the offset vector `+0x630`, taken with flags 0x70 |
|  | `offsetY` | `f8` | second part of the same vector |
|  | `alternateMoveSpeed` | `f9` | as moveSpeed, in the task's other movement state (`+0x60C`, `+0x4B2D160`) |
|  | `unused14` | `f10` | stored at `+0x5EC`; nothing that reads it was found |
|  | `vehicle:Vehicle` | `entity2` | resolved and only used when it is a vehicle (`+0x44D4B10`) |
| `TASK_FOLLOW_ENTITY_WHILE_AIMING_AT_ENTITY` | `shoot` | `b3` | the gun task's mode `+0x180` is 1 (aim) or 2 (fire): this plus 1 |
|  | `duration` | `i4` | -1 or above 0, else nothing happens; the task's timer (`+0x44E8340`) |
|  | `flags` | `i7` | single bits of the walk: 2, 4, 0x10, 0x20, 0x40 tested, as TASK_GOTO_ENTITY_OFFSET_XY's |
|  | `targetRadius` | `f5` | the walk's stopping distance (`+0x44E8340`), before the move blend ratio as in TASK_GOTO_ENTITY_OFFSET_XY_AIMING |
| `TASK_FOLLOW_POINT_ROUTE` | `style` | `i00` | the word at 0 of the block, given where TASK_FOLLOW_AND_CONVERSE_WITH_PED gives its style (`+0x44E8010`, `+0x4B34870`) |
| `TASK_FOLLOW_TO_OFFSET_OF_ENTITY` | `walkOption143` | `p11` | one byte of the walk's options (`+0x44E7D90`) |
|  | `walkOption137` | `p13` | another byte of the walk's options, 12 further on |
| `TASK_FOLLOW_WAYPOINT_RECORDING_ADVANCED` | `entity1CRest` | `entity20` | the rest of the entity that begins at `+0x1C` of the block: 16 bytes over three cells |
|  | `float50` | `f50` | the block's word at `+0x50` |
| `_TASK_FORCE_FIRE_AT_ENTITY_WHILE_AIMING` | `firingPattern:Hash` | `p3` | the gun task's `+0x2DC` through its setter, which then re-reads the pattern (`+0x57CA870`) |
|  | `gunTaskFlag370` | `p4` | kept in the gun task at `+0x370` |
| `_TASK_FORCE_SHOOT_AT_COORD_WHILE_AIMING` | `firingPattern:Hash` | `i3` | the gun task's `+0x2DC`, as in _TASK_FORCE_FIRE_AT_ENTITY_WHILE_AIMING |
|  | `gunTaskFlag370` | `b4` | kept in the gun task at `+0x370` |
| `TASK_GOTO_ENTITY_OFFSET_XY` | `targetRadius` | `f3` | the first float after the duration; the next two are made into the offset vector (`+0x44E5420`) |
|  | `offsetX` | `f4` | the offset vector's first part (`+0x44E5420`) |
|  | `offsetY` | `f5` | the offset vector's second part |
|  | `moveBlendRatio` | `f6` | clamped to 0..3 and sorted into walk, run and sprint by `+0x9C7A60` |
|  | `flags` | `i7` | single bits of the walk's options: 1, 2, 4, 0x10, 0x40 (`+0x44E5480`) |
| `TASK_GOTO_ENTITY_OFFSET_XY_AIMING` | `shoot` | `b2` | the gun task's mode `+0x180` is 1 (aim) or 2 (fire): this plus 1 |
|  | `duration` | `i3` | -1 or above 0, else nothing happens (`+0x44E57B0`) |
|  | `targetRadius` | `f4` | as in TASK_GOTO_ENTITY_OFFSET_XY: the float before the offset vector |
|  | `offsetX` | `f5` | the offset vector's first part (`+0x44E5740`) |
|  | `offsetY` | `f6` | the offset vector's second part |
|  | `moveBlendRatio` | `f7` | the walk's move blend ratio |
|  | `flags` | `i8` | single bits of the walk's options: 1, 2, 4, 0x10, 0x20, 0x40 |
| `TASK_GO_STRAIGHT_TO_COORD_RELATIVE_TO_ENTITY` | `duration` | `i4` | -1 or above 0, else nothing happens; the task's timer (`+0x44E7600`) |
|  | `flags` | `time` | only bit 0 is used, inverted, as an option of the walk (`+0x44E7600`) |
| `TASK_GO_TO_COORD_WHILE_AIMING_AT_ENTITY` | `navigationFlags` | `i5` | the task's `+0x268`, given to the navigation request's flags (`+0x4B5CA10`) |
|  | `walkingPed:Entity` | `entity3` | resolved as an entity; when empty another part of the call gives the ped (`+0x44E6460`) |
| `_TASK_GO_TO_ENTITY_AND_AIM_AT_HATED_ENTITIES_NEAR_COORD` | `slowDistance` | `f4` | the task's `+0x234`, where TASK_GO_TO_COORD_WHILE_AIMING_AT_ENTITY puts its slow distance |
|  | `navigationFlags` | `i5` | the task's `+0x268`, as TASK_GO_TO_COORD_WHILE_AIMING_AT_ENTITY's |
|  | `flags` | `i6` | or'ed into the task's 16 flag bits `+0x280`; 0x40 is needed for the firing pattern |
|  | `firingPattern:Hash` | `hash7` | the task's `+0x250`, handed to the gun task's `+0x5C0` (`+0x4B5C4C0`); 0 aims only |
| `_TASK_HANDOVER` | `args` | `any1` | 0x60 bytes copied whole, the interaction at `+0xC` with a default when empty (`+0x44E4A40`) |
| `_TASK_HELI_GO_TO_COORD` | `heading` | `f2` | radians, wrapped by fmodf (`+0x54F830`) |
| `TASK_HELI_MISSION` | `missionVectorA:Vector3` | `vec12` | the first of two vectors at the end of the mission's settings (`+0x5A3D7A0`) |
|  | `missionVectorB:Vector3` | `vec13` | the second |
| `_TASK_INTIMIDATED_2` | `intimidationConfig:Hash` | `p2` | looked up by hash in the table of intimidation settings (`+0x541F4D0`) |
|  | `taskFlag12` | `p3` | bit 12 of the task's flags `+0x2F0` (`+0x44E3D10`) |
|  | `asReaction` | `p4` | FALSE gives the task itself; TRUE the reaction task that carries it (`+0x343B9F0` against `+0x342AD10`) |
|  | `taskFlag3` | `p6` | bit 3 of the same flags |
|  | `withoutTaskFlag6` | `p7` | TRUE leaves bit 6 of the same flags off |
| `TASK_LEAD_AND_CONVERSE` | `leadFlag` | `b18` | compared with and kept in the task's settings (`+0x44E2BF0`) |
|  | `leadSetting0` | `f19` | as in _UPDATE_TASK_LEAD_AND_CONVERSE_SPEEDS (`+0x4B789F0`) |
|  | `leadSetting3` | `f20` | as in _UPDATE_TASK_LEAD_AND_CONVERSE_SPEEDS |
|  | `leadSetting1` | `f22` | as in _UPDATE_TASK_LEAD_AND_CONVERSE_SPEEDS |
|  | `leadSetting4` | `f23` | as in _UPDATE_TASK_LEAD_AND_CONVERSE_SPEEDS |
|  | `entity44Rest` | `entity48` | the rest of the entity that begins at `+0x44` of the block |
|  | `entity44End` | `entity50` | the last part of the same 16 bytes |
|  | `float70` | `f70` | the block's word at `+0x70` |
|  | `unused08:int` | `unused08` | read by nothing |
| `_TASK_LEAD_PED` | `entity44Rest` | `entity48` | as in TASK_LEAD_AND_CONVERSE |
|  | `entity44End` | `entity50` | as in TASK_LEAD_AND_CONVERSE |
|  | `float70` | `f70` | the block's word at `+0x70` |
| `_TASK_LEAD_PED_WITH_SPEED` | `entity44Rest` | `entity48` | as in TASK_LEAD_AND_CONVERSE |
|  | `entity44End` | `entity50` | as in TASK_LEAD_AND_CONVERSE |
|  | `float70` | `f70` | the block's word at `+0x70` |
| `TASK_LOOK_AT_ENTITY` | `lookPriority` | `i3` | 1, 11, 21, 31, 41, 51, 61, 71: each its own priority (`+0x2D719F0`) |
|  | `lookFlag2E8` | `b4` | kept at `+0x2E8` of the look task (`+0x304A040`) |
|  | `lookProfile:Hash` | `i5` | `+0x3A8`; 0 takes 0x7C71DE77, 0xE4DF46D5 is the default (`+0x44E1620`, `+0x304A710`) |
| `_TASK_PED_REMOVE_HELMET` | `withoutHelmetFlag51` | `b1` | TRUE clears bit 51 of the ped's `+0xE48`, FALSE sets it (`+0x4BFB8E0`) |
|  | `firstClip` | `b4` | picks the first or second of the helmet's two clips (`+0x384FE90`) |
| `_TASK_PERFORM_SEQUENCE_2` | `minStartDelay` | `p2` | the give-task event keeps the smaller of the two at `+0xB4` (`+0x1A5F680`) |
|  | `maxStartDelay` | `p3` | and this one at `+0xB8` |
| `TASK_PLACE_CARRIED_ENTITY_ON_MOUNT` | `flags` | `i2` | the task's flag byte `+0x2D8`: 1 skips the approach test (`+0x152F5B0`), 2 a check of the mount (`+0x152E0C0`) |
| `TASK_PLANE_MISSION` | `missionVectorA:Vector3` | `vec10` | the first of two vectors at the end of the mission's settings (`+0x44E0C00`) |
|  | `missionVectorB:Vector3` | `vec11` | the second |
| `TASK_PLANE_TAXI` | `startCoords:Vector3` | `vec2` | `+0x260`: the start of the line the plane taxis along, coords (`+0x280`) its end (`+0x49F1050`) |
| `TASK_PUT_PED_DIRECTLY_INTO_COVER` | `coverFlag4Off` | `p5` | FALSE sets bit 4 of the cover task's flags (`+0x44E01E0`) |
|  | `coverFlag3` | `p11` | TRUE sets bit 3 of the same flags |
| `_TASK_PUT_PED_DIRECTLY_INTO_COVER_FROM_COORDS` | `fromEntity:Entity` | `entity2` | given with the ped and the coordinates to the cover's from-target (`+0x44E0460`) |
|  | `coverFlag4Off` | `p10` | FALSE sets bit 4 of the cover task's flags (`+0x44E01E0`) |
|  | `coverFlag3` | `p16` | TRUE sets bit 3 of the same flags |
| `_TASK_RAPPEL_DOWN_WALL` | `rope:Entity` | `entity2` | the 16 bytes the rappel's anchor is looked up with (`+0x447F870`); nothing happens when it is not found |
| `TASK_REACT` | `reactionTime` | `p6` | seconds; -1 for no end (`+0x44DF710`) |
|  | `secondTime` | `p7` | seconds, made whole milliseconds (`+0x44DF710`); what it times was not found |
|  | `reactionType` | `p8` | 1 to 4 pick one of four kinds, anything else none (`+0x3410D20`) |
| `TASK_SEEK_CLEAR_LOS_TO_ENTITY` | `stoppingRange` | `p2` | the task keeps going while the distance is above it (`+0x144`, squared, `+0x3502A50`) |
|  | `clearLosTime` | `p3` | seconds the target must have been in sight before it ends (`+0x164` against the sum of frame times `+0x1A4`) |
|  | `moveBlendRatio` | `p4` | given to `+0x9C7A60`, which sorts it into walk, run and sprint; -1 the default |
| `TASK_SET_CROUCH_MOVEMENT` | `immediate` | `b2` | `+0xA00F00` changes the stance at once when set |
| `_TASK_SHARK_ATTACK_PED` | `taskFlag1F1Off` | `b2` | kept inverted at `+0x1F1` of the task, a switch of its first state (`+0x4698C10`) |
|  | `moveBlendRatio` | `f3` | below 0 the default; goes to `+0x9C7A60` (`+0x4699290`) |
| `TASK_SHARK_CIRCLE_COORD` | `radius` | `f3` | `+0x2F4` of the same task (`+0x3549590`) |
| `_TASK_SHARK_CIRCLE_PED` | `radius` | `f3` | `+0x2F4` of the same task (`+0x3549590`) |
| `TASK_SHOCKING_EVENT_REACT` | `eventId` | `p1` | compared with each shocking event's id `+0x10C` (`+0x44DE4F0`) |
| `TASK_START_SCENARIO_AT_POSITION` | `blendInRate` | `p10` | kept at `+0xAC8` of the scenario task, as in _TASK_START_SCENARIO_IN_PLACE_2 |
|  | `skipIntro` | `p11` | bit 40 of the scenario task's flags |
| `_TASK_START_SCENARIO_IN_PLACE_2` | `blendInRate` | `p5` | kept at `+0xAC8` of the scenario task and handed to its clip once (`+0xE24C00`); below 0 the scenario's own |
|  | `skipIntro` | `p6` | bit 40 of the scenario task's flags `+0x598`, cleared when the task starts its first clip (`+0xE1FF90`) |
|  | `duration` | `p3` | above 0 milliseconds; below 0 without an end (bit 11, `+0x44DD820`) |
|  | `playEnterAnim` | `p4` | FALSE sets bit 8 of the scenario task's flags, as TASK_USE_SCENARIO_POINT's does |
| `TASK_START_SCENARIO_IN_PLACE_HASH` | `skipIntro` | `p6` | bit 40 of the scenario task's flags, as in _TASK_START_SCENARIO_IN_PLACE_2 |
| `TASK_SWAP_FISHING_BAIT` | `callback` | `ref2` | the last argument of the swap (`+0x44DD740`) |
| `TASK_TURN_PED_TO_FACE_ENTITY` | `taskValue174` | `p4` | above 0: kept at `+0x174` of the turning task (`+0x1799710`) |
| `TASK_TURN_TO_FACE_CLOSEST_PED` | `taskValue144` | `p1` | kept at `+0x144` of the task (`+0x4B56850`) |
|  | `taskValue164` | `p2` | kept at `+0x164` of the task |
|  | `flags` | `p3` | the low byte, given to its search for the ped (`+0x180`, `+0x4B56E50`) |
| `TASK_USE_NEAREST_SCENARIO_CHAIN_TO_COORD` | `repeat` | `p6` | as in TASK_USE_NEAREST_SCENARIO_TO_COORD (`+0x1E0`) |
|  | `ignoreConditions` | `p7` | as in TASK_USE_NEAREST_SCENARIO_TO_COORD (`+0x1F8`) |
|  | `keepScenarioFlag9` | `p8` | as in TASK_USE_NEAREST_SCENARIO_TO_COORD (`+0x210`) |
| `TASK_USE_NEAREST_SCENARIO_TO_COORD` | `searchFlag26` | `p6` | kept at `+0x1B0` of the task, two options of its search (`+0x33D3F30`) |
|  | `repeat` | `p7` | kept at `+0x1E0`: when a scenario ends the task looks for the next in place of ending (`+0x33D3A30`) |
|  | `ignoreConditions` | `p8` | kept at `+0x1F8` and given inverted to the search and to the scenario's start (`+0x33D3D00`, `+0x33D3F30`) |
|  | `keepScenarioFlag9` | `p9` | kept at `+0x210`; FALSE clears bit 9 of the scenario task's flags (`+0x33D3D00`) |
| `TASK_USE_NEAREST_SCENARIO_TO_COORD_WARP` | `searchFlag26` | `p6` | as in TASK_USE_NEAREST_SCENARIO_TO_COORD |
|  | `repeat` | `p7` | as in TASK_USE_NEAREST_SCENARIO_TO_COORD |
|  | `ignoreConditions` | `p8` | as in TASK_USE_NEAREST_SCENARIO_TO_COORD |
|  | `keepScenarioFlag9` | `p9` | as in TASK_USE_NEAREST_SCENARIO_TO_COORD |
| `TASK_USE_SCENARIO_POINT` | `duration` | `p3` | above 0 milliseconds; below 0 without an end (bit 11, `+0x44DC850`) |
|  | `playEnterAnim` | `p4` | FALSE sets bit 8 of the scenario task's flags |
|  | `warp` | `p5` | bit 6 of the scenario task's flags, where TASK_START_SCENARIO_AT_POSITION puts its teleport |
|  | `scenarioFlag31` | `p7` | bit 31 of the scenario task's flags |
|  | `blendInRate` | `p8` | kept at `+0xAC8` of the scenario task |
|  | `skipIntro` | `b9` | bit 40 of the scenario task's flags |
|  | `wrapTask` | `p9` | TRUE gives the scenario task inside another task (`+0x44DC850`) |
| `_TASK_USE_SCHEDULE` | `scheduleFlag430` | `b2` | kept at `+0x430` of the schedule task; the first use sets the request's `+0x22` and clears it (`+0xE00A80`) |
| `_TASK_VEHICLE_AUTOPILOT_MISSION_COORS_TARGET` | `navigationMode` | `i4` | 0 to 9 (`+0x3F0`), as in TASK_VEHICLE_DRIVE_TO_DESTINATION |
|  | `stoppingRange` | `f5` | 0 or more, in the mission's distance field (`+0x44DBA00`) |
| `_TASK_VEHICLE_AUTOPILOT_MISSION_PED_TARGET` | `navigationMode` | `i4` | 0 to 9, as in _TASK_VEHICLE_AUTOPILOT_MISSION_COORS_TARGET (`+0x44DBA00`) |
|  | `stoppingRange` | `f5` | 0 or more, as there |
| `_TASK_VEHICLE_CRUISE` | `drivingStyle:Hash` | `i1` | the mission's `+0x40`, where the other drive natives put their style |
|  | `waypointRecording:Hash` | `i3` | looked up in the table of recordings by hash (`+0x2E0FCF0`); 0 does nothing |
| `_TASK_VEHICLE_DOOR_INTERACT` | `args` | `any1` | the same block as _TASK_VEHICLE_ENTRY_INTERACT's |
|  | `asFirstTask` | `b3` | 2 less this is the order (`+0x44DAB90`) |
| `TASK_VEHICLE_DRIVE_STRAIGHT_TO_POINT` | `stoppingRange` | `p6` | 0 or more, at least 2.5 is used; the mission's distance field (`+0x44DA3A0`) |
|  | `giveTaskFlag3` | `b6` | bit 3 of the give-task options (`+0x44DA3A0` calls `+0x1B7E490`) |
| `TASK_VEHICLE_DRIVE_TO_DESTINATION` | `asSubtask` | `b8` | TRUE hands the driving task to the drive straight away; FALSE wraps it in the task that first gets the ped into the vehicle (`+0x1B7E490`) |
|  | `navigationMode` | `p7` | 0 to 9, more does nothing; 0 takes 3 or 5 by the driver and the road (`+0x14AE980`); _TASK_VEHICLE_GO_TO_POINT passes 1, its FAST variant 2 |
|  | `giveTaskFlag3` | `p10` | bit 3 of the give-task options (`+0x1B7E490`), kept in the give-task event at `+0xB2` |
| `_TASK_VEHICLE_DRIVE_TO_DESTINATION_2` | `navigationMode` | `p6` | 0 to 9, as in TASK_VEHICLE_DRIVE_TO_DESTINATION |
| `_TASK_VEHICLE_DRIVE_TO_POINT_2` | `stoppingRange` | `p5` | 0 or more, at least 2.5 is used (`+0x44DA3A0`) |
| `TASK_VEHICLE_DRIVE_WANDER` | `giveTaskFlag3` | `b4` | bit 3 of the give-task options, as in TASK_VEHICLE_DRIVE_TO_DESTINATION |
| `_TASK_VEHICLE_ENTRY_INTERACT` | `interactionKind` | `i2` | 1 or 2 (then the event is 11); anything else does nothing (`+0x44DA000`) |
|  | `args` | `any1` | the by-value block both vehicle interactions read: 0x60 bytes from `+0x8`, an entity and a vector at `+0x10`..`+0x24` (`+0x5BEE410`) |
|  | `asFirstTask` | `b3` | 1 or 2 for the give-task's order: 2 less this (`+0x44DAB90`) |
| `TASK_VEHICLE_FOLLOW` | `giveTaskFlag3` | `b6` | bit 3 of the give-task options, as in TASK_VEHICLE_DRIVE_TO_DESTINATION |
| `TASK_VEHICLE_FOLLOW_WAYPOINT_RECORDING` | `vehicle:Vehicle` | `entity2` | resolved as a vehicle (`+0x59B17D0`) |
|  | `waypointRecording` | `i2` | the recording that is followed (`+0x1CA4790`) |
|  | `drivingFlags:Hash` | `hash3` | the mission's driving flags |
|  | `startPoint` | `i4` | the first point; must be inside the recording |
|  | `playbackFlags` | `i5` | kept at `+0x498` of the task |
|  | `targetPoint` | `i6` | the last point (`+0x4E0`) |
|  | `cruiseSpeed` | `f7` | above 0 replaces the mission's 256 |
|  | `loop` | `b8` | kept at `+0x46C`; with it the last point leads back to the first (`+0x1646410`) |
|  | `stoppingRange` | `f9` | the mission's distance field |
|  | `playbackFlag510` | `b10` | kept at `+0x510` of the task |
|  | `waitTime` | `i11` | milliseconds, kept with the time it began when a new point is reached (`+0x5B8`, `+0x1646410`) |
|  | `waitDistance` | `f12` | kept at `+0x5BC`, used at a point when waitTime is 0 (`+0x16462C0`) |
|  | `playbackValue5C8` | `i13` | kept at `+0x5C8`, handed to the vehicle with the time (`+0x648790`) |
|  | `mask3CAnd40:Hash64,values44And48:Hash64` | `entity3` | three cells hold a block by value: a bit mask, then four numbers (`+0x1CA47E0`); no entity |
|  | `value4C:Hash64` | `unused18` | the block's last number; a value, not an address |
|  | `playbackValue670` | `i16` | kept at `+0x670` of the task |
|  | `speedOffset` | `f17` | kept at `+0x550`, subtracted from the speed (`+0x648640`) |
|  | `vehicleFlag18` | `b18` | bit 18 of the vehicle's own flags (`+0x59B17D0`) |
|  | `sideOffset` | `f19` | kept at `+0x554`, added when the target position is made (`+0x49C64E0`) |
|  | `leadDistance` | `f20` | kept at `+0x54C`; below 0 none (`+0x648640`) |
| `_TASK_VEHICLE_FOLLOW_WAYPOINT_RECORDING_2` | `waypointRecording` | `i1` | the recording that is followed (`+0x59B17D0`) |
|  | `drivingFlags:Hash` | `i2` | the mission's driving flags |
|  | `startPoint` | `i3` | as in TASK_VEHICLE_FOLLOW_WAYPOINT_RECORDING |
|  | `playbackFlags` | `i4` | as there |
|  | `targetPoint` | `i5` | as there |
|  | `cruiseSpeed` | `f6` | as there |
|  | `loop` | `b7` | as there |
|  | `stoppingRange` | `f8` | as there |
|  | `playbackFlag510` | `b9` | as there |
|  | `waitTime` | `i10` | as there |
|  | `waitDistance` | `f11` | as there |
|  | `playbackValue5C8:int` | `f12` | as there; copied as 32 bits |
|  | `mask3CAnd40:Hash64,values44And48:Hash64` | `entity2` | the block by value, as there |
|  | `value4C:Hash64` | `unused16` | the block's last number, as there |
|  | `playbackValue670:int` | `f15` | as there; copied as 32 bits |
|  | `speedOffset` | `f16` | as there |
|  | `vehicleFlag18` | `b17` | as there |
|  | `sideOffset` | `f18` | as there |
|  | `leadDistance` | `f19` | as there |
|  | `playbackMode` | `i20` | 0 to 30, the mode of the route's playback, as _TASK_VEHICLE_ROUTE_TO_COORD's (`+0x5E0`) |
| `_TASK_VEHICLE_FOLLOW_WAYPOINT_RECORDING_ADVANCED` | `vehicle:Vehicle` | `entity2` | resolved as a vehicle (`+0x59B17D0`) |
| `_TASK_VEHICLE_GO_TO_ENTITY` | `vehicle:Vehicle` | `entity1` | resolved as a vehicle (`+0x44D94E0`) |
|  | `targetEntity:Entity` | `entity3` | resolved as any entity and made the mission's target |
|  | `speed` | `f3` | above 0 replaces the mission's own speed |
|  | `stoppingRange` | `f5` | the mission's distance field, 4.0 by default |
| `_TASK_VEHICLE_GO_TO_LOCATION` | `vehicle:Vehicle` | `entity2` | resolved as a vehicle (`+0x5C3A5D0`) |
| `_TASK_VEHICLE_GO_TO_POINT` | `vehicle:Vehicle` | `entity2` | resolved as a vehicle (`+0x5C3A5D0`) |
|  | `drivingFlags:Hash` | `hash3` | or'ed with 0x4000 as the driving flags; speed 60, navigation mode 1 (`+0x44D9330`) |
| `_TASK_VEHICLE_GO_TO_POINT_FAST` | `vehicle:Vehicle` | `entity1` | resolved as a vehicle (`+0x5C3A5D0`) |
|  | `coords:Vector3` | `entity3` | given where _TASK_VEHICLE_GO_TO_POINT gives its coordinates (`+0x44D93B0`); never looked up as an entity |
|  | `drivingFlags:Hash` | `i3` | or'ed with 0x4000 as the driving flags; speed 60, navigation mode 2 |
| `_TASK_VEHICLE_PICK_UP_PED` | `vehicle:Vehicle` | `entity1` | resolved as a vehicle (`+0x44D8230`) |
|  | `ped:Ped` | `entity3` | resolved as the entity to pick up (`+0x44D8230`) |
|  | `taskValue2F0` | `i6` | kept at `+0x2F0` of the driving task (`+0x44D84E0`) |
|  | `taskFlag` | `b7` | kept in the driving task beside it |
|  | `missionFlag3` | `b8` | 8 in the mission's option bits |
|  | `secondCoords:Vector3` | `vec9` | kept at `+0x280` of the driving task when it is not empty |
| `_TASK_VEHICLE_POSITION_AT_OFFSET` | `targetEntity:Entity` | `entity3` | the mission's target; empty does nothing (`+0x44D80E0`) |
|  | `positionFlags` | `i3` | 16 bits kept at `+0x26A` of the driving task |
|  | `taskValue26C` | `i5` | kept at `+0x26C` of the driving task |
|  | `offsetX` | `f6` | kept at `+0x258` of the driving task, the first of two floats |
|  | `offsetY` | `f7` | kept at `+0x260`, the second |
| `_TASK_VEHICLE_REMAIN_NEAR` | `vehicle:Vehicle` | `entity2` | resolved and tested to be a vehicle (`+0x44D7F20`) |
|  | `rightSide` | `b2` | bit 3 of the task's flags; FALSE turns the sideways offset round (`+0x3500070`) |
|  | `giveUpTime` | `f3` | seconds, compared with the time passed; below 0 none (`+0x34FA120`) |
| `_TASK_VEHICLE_ROUTE_TO_COORD` | `vehicle:Vehicle` | `entity2` | resolved as a vehicle (`+0x44D7BB0`) |
|  | `drivingFlags:Hash` | `i3` | the mission's driving flags; the scripts pass values such as 0x129034 |
|  | `playbackMode` | `i4` | 0 to 30, more does nothing; the mode of the route's playback (`+0x1A80980`) |
| `_TASK_VEHICLE_SAIL_AROUND` | `vehicle:Vehicle` | `entity2` | resolved as a vehicle and tested to be a boat (`+0x44D7830`) |
|  | `drivingFlags:Hash` | `i3` | the mission's driving flags, where the drive natives put theirs |
|  | `minDistance` | `f4` | low end of a random draw (`+0x264`, `+0x290`, `+0x57CA230`) |
|  | `maxDistance` | `f5` | high end of the draw; 0.1 less is also used as a stopping range (`+0x12D4730`) |
| `_TASK_VEHICLE_SAIL_TO_COORD` | `vehicle:Vehicle` | `entity2` | resolved as a vehicle and tested to be a boat (`+0x44D7470`) |
|  | `drivingFlags:Hash` | `i4` | the mission's driving flags |
|  | `stoppingRange` | `f5` | the mission's distance field; the scripts pass 15 |
|  | `flags` | `i6` | the boat task's `+0x260`: 1, 2 and 4 are tested (`+0x4A022A0`, `+0x4A01FE0`, `+0x4A01AA0`) |
| `_TASK_VEHICLE_SAIL_WANDER` | `vehicle:Vehicle` | `entity2` | resolved as a vehicle (`+0x44D7060`) |
|  | `targetPed:Ped` | `entity3` | resolved as a ped, used when no target vehicle is given |
|  | `targetVehicle:Vehicle` | `entity5` | resolved as a vehicle, the mission's target |
|  | `targetFlag` | `b6` | only used with a target, stored beside it (`+0x44D7060`) |
| `_TASK_VEHICLE_SEARCH_AREA` | `vehicle:Vehicle` | `entity2` | resolved as a vehicle and tested to be a boat (`+0x44D6C20`) |
|  | `drivingFlags:Hash` | `hash3` | the mission's driving flags |
|  | `areaMin:Vector3` | `vec4` | the first of the two vectors of the area (`+0x44D6C20`) |
|  | `areaMax:Vector3` | `vec5` | the second |
|  | `minOffsetA` | `f6` | low end of a random draw for each new search point (`+0x294`, `+0xBCAF20`) |
|  | `maxOffsetA` | `f7` | high end of the same draw (`+0x2B4`) |
|  | `minOffsetB` | `f8` | low end of the second draw (`+0x2D4`) |
|  | `maxOffsetB` | `f9` | high end of the second draw (`+0x2F4`) |
|  | `searchFlag` | `b10` | kept beside the area; the scripts pass 1 or 0 |
| `_TASK_VEHICLE_SEARCH_SCRIPT_AREA` | `vehicle:Vehicle` | `entity2` | resolved as a vehicle and tested to be a boat (`+0x44D65D0`) |
|  | `minOffsetA` | `f5` | as in _TASK_VEHICLE_SEARCH_AREA |
|  | `maxOffsetA` | `f6` | as in _TASK_VEHICLE_SEARCH_AREA |
|  | `minOffsetB` | `f7` | as in _TASK_VEHICLE_SEARCH_AREA |
|  | `maxOffsetB` | `f8` | as in _TASK_VEHICLE_SEARCH_AREA |
|  | `heading` | `f9` | radians, 0 or more: its sine and cosine give the search a direction; below 0 none |
|  | `searchFlag` | `b10` | as in _TASK_VEHICLE_SEARCH_AREA |
| `_TASK_VEHICLE_STORAGE_INTERACTION` | `args` | `any1` | flag bits at 0, the interaction at 4, the entity block at `+0x10`, a vector at `+0x44` (`+0x44D64C0`) |
| `_TASK_VEHICLE_TEMP_ACTION_ADVANCED` | `vehicle:Vehicle` | `entity2` | resolved as a vehicle (`+0x44D6230`) |
|  | `taskFlag0` | `b4` | bit 0 of the task's `+0x128` |
|  | `taskFlag1` | `b5` | bit 1 of the task's `+0x128` |
| `_TASK_VEHICLE_TRANSFER_INVENTORY_ITEM` | `args` | `ref1` | the block _TASK_VEHICLE_ENTRY_INTERACT takes (`+0x44D58C0`) |
|  | `secondItem` | `any4` | 16 bytes read like inData when the pointer is not null |
| `TASK_WANDER_IN_AREA` | `minWaitTime` | `p5` | low end of the random time; must not be above maxWaitTime (`+0x44D5570`) |
|  | `maxWaitTime` | `p6` | high end of the same draw |
|  | `wrapTask` | `p7` | gives the wandering task inside a task of kind 0x7B (`+0xA732D0`) |
| `_TASK_WANDER_IN_SCRIPT_AREA` | `minWaitTime` | `f2` | low end of the random time (`+0x134`), as TASK_WANDER_IN_VOLUME's |
|  | `maxWaitTime` | `f3` | high end of the same draw |
|  | `wrapTask` | `b4` | gives the wandering task inside a task of kind 0x7B (`+0xA732D0`) |
| `TASK_WANDER_IN_VOLUME` | `minWaitTime` | `p2` | low end of the random time drawn at `+0x38B0DB0` (`+0x134`, `+0x154`) |
|  | `maxWaitTime` | `p3` | high end of the same draw |
|  | `wrapTask` | `p4` | gives the wandering task inside a task of kind 0x7B (`+0xA732D0`) |
| `TASK_WANDER_SWIM` | `radius` | `p1` | how far from where it started (`+0x1C0` squared against the distance, `+0x38BDDC0`); 0 takes the model's own |
| `_TASK_WANDER_WITH_SPEED` | `speedSettings` | `any1` | the block _TASK_LEAD_PED_WITH_SPEED takes under this name (`+0x44D48B0`) |
|  | `flags` | `i3` | bits 1, 2, 4 and 8 switch options of the wandering task (`+0x44D48B0`) |
| `_TEMPORARILY_SET_VEHICLE_ACTION` | `action:Hash` | `i1` | the 32 bits beside the kind 0x26 in the action's key (`+0x44D4490`) |
|  | `state` | `b2` | kept as the action's byte |
| `_UPDATE_PED_TASK_TRAVEL_SPEED` | `speedSettings` | `any1` | the block _TASK_LEAD_PED_WITH_SPEED takes under this name |
| `_UPDATE_TASK_LEAD_AND_CONVERSE_DATA` | `entity44Rest` | `entity48` | as in TASK_LEAD_AND_CONVERSE |
|  | `entity44End` | `entity50` | as in TASK_LEAD_AND_CONVERSE |
|  | `float70` | `f70` | the block's word at `+0x70` |
|  | `leadFlag` | `b17` | where TASK_LEAD_AND_CONVERSE has its flag |
| `_UPDATE_TASK_LEAD_AND_CONVERSE_SPEEDS` | `leadSetting0` | `f1` | `+0x4F4`; below 0 the first of the five settings the ped's mood gives (`+0x4B2FB60`, `+0x4B2FCD0`) |
|  | `leadSetting3` | `f2` | 0 or more: `+0x554` and at once `+0x1A4`; else the mood's fourth setting (`+0x4B78650`) |
|  | `leadSetting1` | `f4` | 0 or more: `+0x514`; else the mood's second setting (`+0x4B745C0`) |
|  | `leadSetting4` | `f5` | 0 or more: `+0x574`; else the mood's fifth setting (`+0x4B737D0`) |
| `USE_WAYPOINT_RECORDING_AS_ASSISTED_MOVEMENT_ROUTE` | `use` | `p1` | FALSE clears the route's flags 4 and 8 and stops there |
|  | `routeValue20` | `p2` | kept at `+0x20` of the route's settings (`+0x4A98BF0`) |
|  | `halfWidth` | `p3` | kept doubled at `+0x24` of the same |
|  | `routeFlag3` | `b4` | bit 3 of the route's `+0x1C` |
|  | `recordingFlag3` | `b5` | bit 3 of the recording's `+0x20` |
|  | `resetPlayer` | `p4` | TRUE first resets the player's own movement task (`+0x1083140`) |
| `_VEHICLE_WAYPOINT_PLAYBACK_USE_ROUTE_FLAGS` | `playbackFlag3` | `b1` | bit 3 of the playback's `+0x4B0` (`+0x4A988A0`) |
|  | `playbackFlag2` | `b2` | bit 2 of the playback's `+0x4B0` |
| `WAYPOINT_PLAYBACK_OVERRIDE_SPEED` | `unused3` | `p2` | only stored at the task's `+0x70C`; nothing that reads it was found |
|  | `transitionTime` | `p3` | above 0: how long the change takes, turned into a distance with the mean speed (`+0x708`, `+0x728`) |
|  | `absoluteSpeed` | `p4` | FALSE: the speed is a move blend ratio held to 0..3; TRUE: a speed of its own kind (2), only held above 0 (`+0x4A986B0`) |
| `WAYPOINT_PLAYBACK_PAUSE` | `turnToFace` | `p1` | bit 2 of the pause's options `+0x2D0`: the turning part of the pause (`+0x4B46C00`), used when stopInPlace is off |
|  | `stopInPlace` | `p2` | sets the pause's option 1 in place of turnToFace (`+0x4A985E0`) |
|  | `aimWhilePaused` | `p3` | `+0x368`: the paused ped takes up an aiming order (`+0x4B46190`, set by the aiming natives too) |
| `WAYPOINT_PLAYBACK_RESUME` | `turnFirst` | `p1` | `+0x2E8`: TRUE goes through the task's state 4 before state 5, walking (`+0x4B46190`) |
|  | `pointIndex` | `p2` | -1 or the recording's point to go on from, held to its last (`+0x178`) |
|  | `delayMs` | `p3` | `+0x1A8`; below 1 it goes on at once |
| `WAYPOINT_PLAYBACK_START_AIMING_AT_PED` | `runAndGun` | `p2` | `+0x320`: with a weapon that allows it the ped aims while it walks, with no gun task of its own (`+0x4B4A1F0`, `+0x4B4D340`) |
|  | `duration` | `f3` | seconds, compared with the time in the state (`+0x304`, `+0x4B49FF0`); 0 or less without an end |
| `WAYPOINT_PLAYBACK_START_SHOOTING_AT_COORD` | `runAndGun` | `p4` | the same `+0x320` (`+0x4B53100`) |
|  | `duration` | `f4` | the same `+0x304` |
| `WAYPOINT_PLAYBACK_START_SHOOTING_AT_ENTITY` | `runAndGun` | `p2` | the same `+0x320` |
|  | `duration` | `p4` | the same `+0x304` |
| `WAYPOINT_PLAYBACK_START_SHOOTING_AT_PED` | `runAndGun` | `p2` | the same `+0x320` |
|  | `duration` | `f4` | the same `+0x304` |
| `WAYPOINT_RECORDING_GET_CLOSEST_WAYPOINT` | `firstPoint` | `i3` | the search starts at this point (`+0x53532E0`) |
|  | `lastPoint` | `i4` | the search ends there; -1 for the recording's end (`+0x4A98200`) |

## PED

What each handler does with the cell, read in the code; nothing here was tried in the game. A name such as `wellValue80` says where the game keeps a number whose reader was not found; `unusedN` is not read.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_ADD_LISTENER_TO_PED_BLACKBOARD_KEY` | `callback` | `ref2` | the script's callback object |
| `_ADD_PED_DRUNKNESS` | `amount` | `f1` | added to the ped's drunkness (`+0x512920`) |
|  | `duration` | `f2` | must be above 0 (`+0x4BEF7E0`) |
| `_ADD_PED_STAY_OUT_AREA` | `area` | `i1` | compared with the ped's list and kept in its first free place; 0 does nothing (`+0x4BEF7A0`) |
| `_ADD_POPULATION_BLOCKING_AREA` | `unused08:int` | `unused08` | no function reads the cell |
| `_ADJUST_PED_INTELLIGENCE_STATE` | `state` | `i1` | one byte kept at `+0x450` (`+0x451CD50`) |
| `APPLY_DAMAGE_TO_PED` | `boneId` | `p2` | looked up among the ped's bones (`+0x16A100`, `+0x10A630`); -1 for none (`+0x4BE15B0`) |
|  | `damageOption` | `p3` | picks another set of damage flags (`+0x2B836F0`) |
| `_APPLY_GROUP_FORMATION_FLAG` | `flag` | `b1` | kept at `+0x12DF` of the group (`+0x4BEF650`) |
| `APPLY_PED_BLOOD_DAMAGE_BY_ZONE` | `bloodValue1` | `p1` | handed to the blood damage of the ped (`+0x4BEF5D0`) |
|  | `bloodValue2` | `p2` | above 0 or not decides how it is applied; scales `+0x978` |
|  | `bloodValue3` | `p3` | handed to the same worker |
|  | `bloodMode` | `p4` | compared with 2.0 at `+0x4BEF5D0` |
| `_ARE_PED_MELEE_ACTION_DISABLE_FLAGS_SET` | `flags` | `ref1` | a script array of flag numbers (`+0x4BEF450`) |
| `_ARE_PED_TARGET_ACTION_DISABLE_FLAGS_SET` | `flags` | `any1` | a script array of flag numbers (`+0x4BEF3D0`) |
| `_ATTACH_VOLUME_TO_ENTITY` | `attachFlag` | `p9` | handed to the shared attach call |
| `_CAN_PERSCHAR_OWNERSHIP_BE_CLAIMED` | `priority` | `i1` | TRUE when nobody owns the character or this is below the owner's priority (`+0x2145D90`) |
| `_CHANGE_PED_DEFERRED_VALUE` | `flag` | `b2` | kept beside the value (`+0x4BEED80`) |
| `_CLEAR_ALL_PED_POPULATION` | `clearPeds` | `b0` | FALSE leaves out the first pass (`+0x2673540`) |
|  | `includeFlagED` | `b1` | FALSE keeps the peds with bit 0 of `+0xED` set |
|  | `includeComponentPeds` | `b2` | FALSE looks at one more component before a ped goes (`+0x4DE6230`) |
| `CLEAR_AREA_OF_PEDS` | `clearNow` | `b2` | FALSE leaves out the loop that removes the peds (`+0x5B84460`) |
|  | `includeFlagED` | `b3` | FALSE keeps the peds with bit 0 of `+0xED` set (`+0x5B84460`) |
|  | `unused6` | `b4` | handed over, not among the arguments the worker reads (`+0x5B84460`) |
| `CLEAR_FLOATING_HELP` | `helpId:Hash` | `i0` | looked up in the table of floating helps (`+0x19BAD0`) |
|  | `clearMode` | `i1` | given to the clearing call with the help (`+0x4BEEA00`) |
| `_CLEAR_FORCED_FACING` | `clearFlag1` | `b1` | TRUE clears bit 1 of the facing flags (`+0x4ABB950`) |
|  | `clearFlags2And3` | `b2` | TRUE clears bits 2 and 3; with both FALSE nothing happens |
| `_CLEAR_PED_COMBAT_STYLE` | `priority` | `p1` | 0, 1 or 2, turned into the style's place by a table (`+0x18DA820`) |
| `CLEAR_PED_DAMAGE_DECAL_BY_ZONE` | `decal:Hash` | `p2` | compared with each decal's hash; 0 and 0x45835226 take every one (`+0x39E1760`) |
| `_CLEAR_PED_MELEE_STYLE_DAMAGE_PACK` | `flags` | `i2` | bits 0x1B are kept, 4 is always added (`+0x4BEE580`) |
| `_CLEAR_PED_SPECIFIC_DAMAGE_PACK` | `fadeOut` | `b2` | FALSE removes the marks at once, TRUE fades them (`+0x4BEE440`) |
| `_CLEAR_PERSCHAR_OUTFIT` | `outfit` | `i1` | only cleared when it is the one set (`+0x5884700`) |
| `_CLONE_PED_ALT_ASYNC` | `cloneOption1` | `b1` | given to the shared clone call (`+0x5C4F370`) |
|  | `cloneOption2` | `b2` | given to the shared clone call; FALSE copies more of the ped (`+0x1E703F0`) |
|  | `cloneOption3` | `b4` | given to the shared clone call |
| `_CLONE_PED_ASYNC` | `cloneOption1` | `b1` | given to the shared clone call (`+0x5C4F370`) |
|  | `cloneOption2` | `b2` | as in _CLONE_PED_ALT_ASYNC |
|  | `cloneOption3` | `b4` | given to the shared clone call |
| `_COUNT_RELATIONSHIP_GROUP_MEMBERS_IN_AREA` | `includeState1` | `b3` | TRUE also counts members with bit 1 of `+0x2C` set, not only bit 2 (`+0x1B7E840`) |
| `_COUNT_RELATIONSHIP_GROUP_MEMBERS_IN_COMBAT_IN_AREA` | `checkState` | `b3` | TRUE looks at the member's state first (`+0x24D1800`) |
| `CREATE_GRAVITY_WELL` | `minDistance` | `f2` | nearer than this the well does not pull (`+0x3C4CDC0`) |
|  | `maxDistance` | `f3` | farther than this it does not pull (`+0x3C4CDC0`) |
|  | `strength` | `f4` | the pull per metre of distance (`+0x3C4CC10`); 0 or less takes strength2 |
|  | `strength2` | `f5` | taken when strength is not above 0; 0 or less takes strength3 |
|  | `strength3` | `f6` | taken when neither of the other two is above 0 |
|  | `maxPull` | `f7` | the pull is held to this; 0 or less uses another formula without it (`+0x3C4CCF0`) |
|  | `wellFlag` | `b8` | kept in the well's settings (`+0x3C37550`) |
|  | `zoneType:Hash` | `i0` | looked up in the table of zone types (`+0x50F80C0`), as _GET_ALL_ZONES_OF_TYPE_AT_COORD's zoneType |
| `_CREATE_PED_GROUP_WITH_FORMATION` | `formationAnd04:Hash64` | `ref0` | two numbers by value, kept at `+0x4B4` and `+0x4BC` of the group (`+0x127F2F0`, `+0x127F300`) |
|  | `groupFlag9AB` | `formation` | one byte kept at `+0x9AB` of the group (`+0x4BEDB60`) |
| `_CREATE_PED_OUTFIT` | `outfitRequest:Hash64` | `any6` | as in VI_CREATE_PED_ASYNC |
|  | `outfitRequestPart` | `i7` | as in VI_CREATE_PED_ASYNC |
|  | `scriptHost` | `b4` | only counts with networked, then the script's own check runs (`+0x4BED600`) |
|  | `addHeightOffset` | `b8` | as in VI_CREATE_PED_ASYNC |
|  | `networked` | `b3` | the network choice (`+0x115B2F0`, its sixth argument) |
| `_CREATE_PED_POPULATION_SET` | `tags` | `any6` | a script array of up to 16 values (`+0x115AF50`, `+0x115B2F0`) |
|  | `createValue` | `f8` | a number spread into the creation's settings |
|  | `addHeightOffset` | `b5` | as in VI_CREATE_PED_ASYNC |
|  | `createOption362` | `b7` | kept in the creation's settings, as in VI_CREATE_PED_ASYNC |
|  | `cancelToken` | `any9` | the cell before the task type's token, handed on with it (`+0x115AB20`) |
|  | `networked` | `b3` | the network choice (`+0x115AF50`, `+0x115B2F0`) |
|  | `scriptHost` | `b4` | only counts with networked, as in _CREATE_PED_OUTFIT |
| `_CREATE_PED_VARIANT` | `tags` | `any6` | as in _CREATE_PED_POPULATION_SET |
|  | `createValue` | `f8` | as in _CREATE_PED_POPULATION_SET |
|  | `addHeightOffset` | `b5` | as in VI_CREATE_PED_ASYNC |
|  | `createOption362` | `b7` | kept in the creation's settings, as in VI_CREATE_PED_ASYNC |
|  | `cancelToken` | `any9` | the cell before the task type's token, handed on with it (`+0x115AB20`) |
|  | `networked` | `b3` | the network choice (`+0x115AF50`, `+0x115B2F0`) |
|  | `scriptHost` | `b4` | only counts with networked, as in _CREATE_PED_OUTFIT |
| `_CREATE_PED_WITH_FLAGS` | `flags` | `i0` | given where _CREATE_PED_POPULATION_SET gives its set (`+0x115AB20`) |
|  | `tags` | `any6` | as in _CREATE_PED_POPULATION_SET |
|  | `createValue` | `f8` | as in _CREATE_PED_POPULATION_SET |
|  | `addHeightOffset` | `b5` | as in VI_CREATE_PED_ASYNC |
|  | `createOption362` | `b7` | kept in the creation's settings, as in VI_CREATE_PED_ASYNC |
|  | `cancelToken` | `any9` | the cell before the task type's token, handed on with it (`+0x115AB20`) |
|  | `networked` | `b3` | the network choice (`+0x115AF50`, `+0x115B2F0`) |
|  | `scriptHost` | `b4` | only counts with networked, as in _CREATE_PED_OUTFIT |
| `_DELETE_GRAVITY_WELL` | `gravityWell` | `i1` | compared with each well's own number (`+0x3C37520`), what CREATE_GRAVITY_WELL returns |
|  | `zoneType:Hash` | `i0` | looked up in the table of zone types (`+0x50F80C0`) |
| `DETACH_CARRIABLE_ENTITY` | `activatePhysics` | `p2` | bit 0 of the detach flags (`+0x4BED430`, `+0x1DFBE60`) |
| `DETECT_PLAYER_SHOT_NEAR_PED` | `durationMs` | `i1` | the shot counts when it is younger (`+0x4BED380`) |
| `_DISABLE_PED_AMBIENT_INTERACTIONS` | `flags` | `i1` | bits 0 and 1 go to two of the ped's flag words (`+0x20F4F40`) |
| `_DOES_GRAVITY_WELL_EXIST` | `gravityWell` | `i1` | compared with the well's `+0xA8` (`+0x3C50510`) |
|  | `zoneType:Hash` | `i0` | looked up in the table of zone types (`+0x50F80C0`) |
| `_FADE_PED_DAMAGE_BY_ZONE` | `fadeAmount` | `f2` | 0 or more, the decals' new limit (`+0x39E0610`) |
| `_FAKE_SET_PED_LOCO_INJURED` | `strength` | `f2` | handed to the same worker as the switch (`+0x4BECAA0`) |
| `_FIND_BEST_TARGET_FOR_PED` | `fromKnownTargets` | `b1` | TRUE leaves out the ped's own search results (`+0x4C0BE30`) |
| `_FIND_CLOSEST_NAVMESH_POINT` | `flags` | `i2` | bits 0 and 1 change the search's flags (`+0x4BEC9D0`) |
| `FORCE_PED_AI_AND_ANIMATION_UPDATE` | `secondUpdate` | `p1` | picks another of the two updates (`+0x4BEC7B0`) |
| `_FORCE_SET_PED_ARMOUR_ON_BODY_PART` | `onlyWhenEmpty` | `b3` | TRUE changes it only when the part has no armour (`+0x4BE2490`) |
| `_GET_BEST_ROUTE_TO_COORD_EXISTS` | `routeValue` | `f2` | the last value of the route search (`+0x433B2C0`) |
| `GET_CLOSEST_PED` | `includeKinds1To5` | `p4` | FALSE leaves out peds whose kind (`+0xE8`, bits 18 to 21) is 1 to 5 (`+0x4BEBA70`) |
|  | `includeKinds6And7` | `p5` | FALSE leaves out peds whose kind there is 6 or 7 |
|  | `includeKindBit1` | `p7` | FALSE leaves out the entities `+0x4E238F0` answers yes for: bit 1 of the entity's byte in a table |
|  | `includeTask38` | `p8` | TRUE also takes a ped whose running task is the one its task manager keeps at `+0x38`; dead peds are always left out |
|  | `includeScenarioUsers` | `p9` | FALSE leaves out peds using a scenario point (`+0x4FEB630`, IS_PED_USING_SCENARIO_HASH's function) and those of kind 3 or 4 |
| `_GET_DEGREE_OF_PED_FOCUS_ON_ENTITY` | `focusOption` | `b3` | the worker's last argument (`+0x4AB2AB0`) |
| `_GET_EXTENDED_PED_CUFFED_STATE` | `otherState` | `b1` | FALSE reads bit 3 of the ped's `+0x10` (`+0x4BEB610`) |
| `GET_GROUP_SIZE` | `outHasLeader` | `p1` | 1 when the group has a leader, else 0 (`+0x4BEB500`) |
| `_GET_OWNING_THREAD_OF_PERSCHAR` | `outThreadId` | `ref1` | the owning script's id, 0 for none (`+0x1310390`) |
|  | `outPriority:int*` | `ref2` | the owner's priority as a number, -1 for none (`+0x1310390`) |
| `GET_PED_ATTITUDE` | `otherGroup:Hash` | `i1` | hashed and looked up in the ped's table of attitudes (`+0x4BEA770`) |
| `_GET_PED_HAS_ANY_CARRIED_ENTITY` | `lookAtCarried` | `b1` | TRUE looks at up to six entities of the ped (`+0x522CFA0`); FALSE always answers FALSE (`+0x4BE9B30`) |
| `_GET_PED_HAS_INTERACTED_WITH_PLAYER` | `entryIndex` | `i1` | below the count of entries, else nothing (`+0x53AAEA0`) |
| `_GET_PED_KILLER` | `outWeapon` | `any1` | the weapon or cause beside the killer (`+0x37FFA10`) |
| `_GET_POINT_FOR_PED_ITEM_INTERACTION` | `secondPoint` | `b2` | picks the second of the interaction's two points, 0x80 further on (`+0x308A050`) |
| `_GET_PROSPECTIVE_ENTRY_VEHICLE` | `includeRidePoints` | `b0` | the first switch of the search (`+0x5282ED0`) |
|  | `beyondScenarioPoint` | `b1` | only with includeRidePoints: FALSE answers by the vehicle of the scenario point the ped uses alone (`+0x4BE9110`, `+0x5282ED0`) |
| `_GET_TIME_SINCE_PED_LAST_NOTICED` | `secondTimer` | `b1` | picks the second of two times, 4 bytes further on (`+0x4BE8B60`) |
| `GIVE_PED_HASH_COMMAND` | `commandOption` | `b1` | TRUE also runs `+0x2FE6860` and `+0xD30180` on the ped; the command is kept either way |
|  | `command:Hash` | `i2` | kept at `+0x78` of the ped's component; 0 takes a default |
| `GIVE_PED_PICKUP_OBJECT` | `pickupFlag4Off` | `b2` | FALSE sets bit 4 of the pickup's `+0x100` (`+0x4BE8AF0`) |
| `_HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY_RECENTLY` | `minDamage` | `f3` | 0 for any (`+0x4BE8A80`) |
| `_IS_FRIENDLY_WITH_PED` | `useRelationships` | `b2` | reads the two groups' relationship (`+0x4FE0120`) |
|  | `friendOption1` | `b3` | bit 1 of the shared test's options (`+0x4FE0660`) |
| `_IS_INCAPACITATED` | `excludeState132` | `b1` | TRUE does not count a ped with the event kind 0x132 (`+0x4BE8120`) |
|  | `includeState12F` | `b2` | TRUE counts the event kind 0x12F |
| `_IS_META_PED_VARIATION_REQUEST_VALID` | `request:Hash64` | `request` | the 8 bytes of a request id, passed on by value (`+0x3E8BFD0`) |
|  | `requestPart` | `i1` | the request's last 4 bytes |
| `IS_PED_CARRYING_SOMETHING` | `carryType` | `hash1` | looked up in the sorted table of carry kinds (`+0x3004D0`) |
| `_IS_PED_DOING_FORCED_ENTRY` | `entryState` | `i1` | 1: the forced entry's bit 5 is set; 0: it is not (`+0x5E8FD80`) |
| `IS_PED_GROUP_MEMBER` | `asCurrentGroup` | `p2` | TRUE also wants it to be the ped's current group (`+0x4BE7A90`) |
| `IS_PED_HEADING_TOWARDS_POSITION` | `maxDistance` | `p4` | the distance must be below it (`+0x4BE77F0`) |
| `IS_PED_IN_ANY_VEHICLE` | `includeExiting` | `b2` | with includeEntering off: the vehicle the ped is leaving counts (`+0xB435F0`) |
| `IS_PED_IN_GROUP` | `includeFollowers` | `b1` | TRUE also looks at the ped's follower links (`+0x4BE7780`, `+0x4F93220`) |
| `_IS_PED_IN_POINT` | `perceptionOption` | `p5` | given to the shared can-perceive test (`+0xCAD6D0`) |
| `IS_PED_IN_VEHICLE` | `includeExiting` | `b3` | as in IS_PED_IN_ANY_VEHICLE (`+0x14A1BE0`) |
| `_IS_PED_LEADING_ANY_GROUP` | `includeFollowerLinks` | `b1` | TRUE also answers by the ped's follower links when it leads no group (`+0x4BE75B0`) |
| `IS_PED_ON_VEHICLE` | `checkState928` | `p1` | TRUE also compares the ped's position with the entry at `+0x928` of its state (`+0x4C069B0`) |
| `IS_PED_PERFORMING_MELEE_ACTION` | `action` | `p2` | not 0: must be the running action's `+0x10` (`+0x4BE73C0`) |
| `_IS_PED_RIDING_ON_ENTITY` | `insideVehicleOnly` | `b1` | FALSE: any entity the ped rides on counts; TRUE: only a vehicle, and only while the ped is inside its bounding box (`+0x21449E0`) |
| `IS_PED_RUNNING_MOBILE_PHONE_TASK` | `includeState5` | `b1` | FALSE leaves out the task's state 5 (`+0x2144990`) |
| `_IS_PED_TARGETTING_ENTITY` | `excludeUnavailable` | `b2` | TRUE leaves out a target its component rules out (`+0x4BE6E70`) |
| `IS_PED_USING_ANY_SCENARIO` | `includeEntering` | `b1` | TRUE counts bit 1 of the scenario state as well as bit 0 (`+0x20F3240`) |
| `_IS_PED_USING_VEHICLE_RIDE_POINT` | `fromScenario` | `b1` | TRUE answers from the ped's scenario point, FALSE from the vehicle search (`+0x2146410`) |
| `_IS_PED_WEARING_ITEM_WITH_TAG` | `category:Hash` | `i1` | looked up by hash in the worn items' tables (`+0x3EA0270`) |
| `_IS_SPORTS_PED_ACTIVE` | `checkFlagA` | `b1` | first of the two switches of the test (`+0x44F3EF0`) |
|  | `checkFlagB` | `b2` | second of them |
| `KNOCK_OFF_PED_PROP` | `knockProp1` | `p2` | or'ed with p4: the ped's props of one kind (`+0x4BE69B0`) |
|  | `knockProp2` | `p3` | the ped's props of another kind (`+0x27ADD20`) |
|  | `knockProp3` | `p4` | the same as p2 |
| `_LOAD_PED_ITEM_INTERACTION` | `item:Hash` | `i1` | the first value of the interaction's request (`+0x44F3640`) |
|  | `interaction:Hash` | `i2` | looked up by hash; unknown gives -1 (`+0x44F3640`) |
|  | `requestValue30` | `i3` | kept at `+0x30` of the request |
| `_PED_ADD_TO_RELATIONSHIP_GROUP` | `alternateAdd` | `b2` | picks another way of adding the ped to the group (`+0x4BE6600`) |
| `_PED_CLEAR_SIMPLE_PLAYER_MEMORY` | `memory` | `i1` | 0 to 70, more does nothing (`+0x4BE6400`) |
| `_PED_SET_INTERACTED_WITH_PLAYER` | `entryIndex` | `i1` | below the count of entries, else nothing (`+0x4BE61C0`) |
|  | `flag` | `i2` | below the entry's count, else nothing; where the getter has its flag |
| `_POPULATION_PLACE_PERSCHAR_AT_COORDS_FACING` | `args` | `any0` | a block that starts with the coordinates (`+0x2865520`) |
| `_QUERY_PED_ITEM_INTERACTION` | `outData` | `ref1` | 0x48 bytes and more written, a kind (2 or 3) at `+0x44` (`+0x3C2A5C0`) |
| `_REACT_TO_PED` | `onlyWhenIdle` | `b3` | TRUE does nothing while the ped already reacts (`+0x44F2180`) |
| `REFRESH_CARRIED_PED_FOR_PED` | `entryIndex` | `i1` | below the count of entries, else nothing (`+0x3600F60`) |
|  | `flagIndex` | `i2` | below the entry's count of flags, else nothing |
|  | `value` | `b3` | the byte written |
| `REGISTER_HATED_TARGETS_AROUND_PED` | `registerFlag` | `b2` | given to the shared search (`+0x3CDF980`) |
| `REGISTER_HATED_TARGETS_IN_AREA` | `registerFlag` | `b3` | given to the shared search (`+0x3CDF980`) |
| `_REGISTER_PEDS_IN_AREA_AS_TARGETS` | `allPeds` | `b4` | TRUE goes over every ped found, by the flags (`+0x3CDF570`) |
| `REGISTER_TARGET` | `updateKnowledge` | `p2` | TRUE also runs `+0x1289CA0` for the target, the function of _UPDATE_ENTITY_KNOWLEDGE_FOR_PED |
| `_RELEASE_DEEPLINK` | `clearByte10` | `b0` | TRUE also clears the byte at 16 of the pending link (`+0x5B3CFB0`) |
| `_RELEASE_PERSCHAR_OWNERSHIP` | `threadId` | `i1` | compared with the owner's id (`+0x1310340`) |
|  | `priority` | `i2` | compared with the owner's priority |
|  | `newThreadId` | `i3` | not 0: who gets it next (`+0x54BFED0`) |
|  | `newPriority` | `i4` | -1 for nobody; the next owner's priority (`+0x2857D20`) |
| `_REMOVE_CONTENT_TAG` | `content:Hash` | `i0` | looked up in a table keyed by hash (`+0x3CDF440`) |
| `_REMOVE_FOLLOWER_FROM_PED` | `removeBothWays` | `b2` | TRUE takes the link out on both peds (`+0x39A7210`) |
|  | `removeSecondList` | `b3` | TRUE clears a second list too (`+0x39A7440`) |
| `_REMOVE_FROM_PED_BLACKBOARD_KEY_LISTENERS` | `listener:Hash64` | `any1` | what _ADD_LISTENER_TO_PED_BLACKBOARD_KEY returns: hashed whole and compared as the key of the listener table (`+0x1BED9F0`) |
| `_REMOVE_MEMBER_FROM_AI_GROUP` | `resetMember` | `b2` | TRUE also resets the member's group state (`+0x1A987A0`) |
| `_REMOVE_MEMBER_FROM_AI_GROUPS` | `resetMember` | `b1` | as in _REMOVE_MEMBER_FROM_AI_GROUP |
| `_REMOVE_PED_ACTIVE_ITEM` | `clearFlag7C` | `b1` | TRUE clears bits of the item component's `+0x7C` (`+0xD30130`) |
|  | `itemOption` | `b2` | TRUE runs `+0xD303A0`, which RESURRECT_PED runs too |
| `REMOVE_PED_FROM_MOUNT` | `exitOption` | `p1` | handed to `+0x2DB3FC0` and `+0x3855CE0`, where FALSE looks at two more components |
|  | `exitFlag2` | `p2` | bit 2 of the exit's flags (`+0x2DB3FC0`) |
| `_REPORT_EVENT_TO_PED` | `eventValueC8` | `hash4` | kept in the event at `+0xC8` when not 0 (`+0x3C29520`) |
|  | `eventSubtype:Hash` | `i5` | `+0xC4`, compared with the event kind's list of hashes (`+0x1325D0`) |
| `_REQUEST_PED_ATTACH_SLOT_PROPS_VISIBILITY` | `slots` | `any1` | a script array of slots (`+0x3C29240`) |
| `_REQUEST_PED_FLINCH_AT_ENTITY` | `reaction:Hash` | `i1` | a value of the reaction's request (`+0x4BE50F0`) |
|  | `strength` | `f3` | the reaction's last number |
| `_REQUEST_PED_TIMED_STATE` | `state:Hash64` | `state` | kept and compared by value as a key, its low half hashed (`+0x55A1D0`) |
| `_REQUEST_RAGDOLL_FOR_PED` | `args` | `any1` | a block of more than 0x80 bytes: its kind by hash at 0, two times at 4 and 8, a bone at `+0x50` (`+0x4BE4600`) |
| `_RESET_ATTACH_SLOT_PROPS_VISIBILITY` | `slots` | `any1` | a script array of slots (`+0x3C28E30`) |
| `_RESET_EFFECT_LEVEL_FOR_PED` | `secondEffect` | `b1` | picks the second of two effects, 12 or 13 (`+0x5E8EEE0`) |
| `_SET_BLOCK_EVENTS_FOR_BUDDY_PEDS` | `blockListA` | `b2` | TRUE adds the buddy to one list (`+0x39A6CD0`) |
|  | `blockListB` | `b3` | TRUE adds it to the other (`+0x39A6DE0`) |
| `_SET_EFFECT_LEVEL_FOR_PED` | `secondEffect` | `b2` | picks the second of two effects, 12 or 13 (`+0x4BE3330`) |
| `SET_ENABLE_HANDCUFFS` | `alternateCuffs` | `p2` | picks another way of cuffing (`+0x4BE31D0`) |
| `SET_IK_TARGET` | `flags` | `p7` | its bits go into the flags of the head, arm or leg target by ikIndex (`+0x4BE2D50`) |
| `_SET_INTERACTION_ITEM_FOR_PED` | `itemIndex` | `i2` | goes with the inventory into the item's id (`+0x4BE29E0`) |
| `_SET_KNOCKED_OUT_STATE` | `knockedOut` | `b1` | the state itself, bit 28 of the component's flags (`+0x4BE2880`) |
|  | `immediate` | `b2` | TRUE makes the component at once, FALSE queues it |
| `_SET_PARTNER_PED_TARGET` | `partnerFlag3` | `b2` | bit 3 of the target's `+0x12D` (`+0x4BE2610`) |
| `_SET_PED_ACTIVATE_WOUND_EFFECT` | `effect` | `p1` | kept at `+0x134` of the wound (`+0x4BBD2C0`) |
|  | `offset` | `vec3` | first of the wound's two vectors (`+0x4BBD2C0`) |
|  | `normal` | `vec4` | second of them |
|  | `strength` | `p9` | 0 to 1, else nothing (`+0x4BE3AB0`) |
| `SET_PED_BOUNDS_ORIENTATION` | `orientation` | `p2` | kept at `+0x24` of the ped's component; above 0 it starts over (`+0x4BE1FE0`) |
| `SET_PED_CAN_PLAY_GESTURE_ANIMS` | `priority` | `p2` | 1 to 6, else nothing; a lower one does not undo a higher (`+0x62FB00`) |
| `SET_PED_CAPSULE` | `movementFlag5` | `b2` | bit 5 of the movement component's `+0xB79` (`+0x4BE1990`) |
| `_SET_PED_COMBAT_STYLE` | `priority` | `p2` | 0, 1 or 2, as in _CLEAR_PED_COMBAT_STYLE |
| `_SET_PED_CYLINDER_DEFENSIVE_AREA` | `areaFlag3C` | `b4` | kept at `+0x3C` of the defensive area |
|  | `setAnimalArea` | `b6` | as in SET_PED_DEFENSIVE_AREA_VOLUME (`+0x3CDD4D0`) |
| `_SET_PED_DEFENSIVE_AREA_SHAPE` | `areaFlag3C` | `b2` | kept at `+0x3C` of the defensive area (`+0x18F8340`) |
| `SET_PED_DEFENSIVE_AREA_VOLUME` | `areaFlag3C` | `p2` | kept at `+0x3C` of the defensive area (`+0x18F83C0`) |
|  | `setAnimalArea` | `p4` | TRUE also gives the area to an animal's own component (`+0x3CDD3A0`) |
| `_SET_PED_DEFENSIVE_SPHERE_ATTACHED_TO_ENTITY` | `useSecondaryArea` | `p6` | picks the ped's area, 0 or 1 (`+0x9E4B70`) |
|  | `turnWithEntity` | `p7` | given to the attached sphere's parts (`+0x1C3C870`) |
| `_SET_PED_GAMEPLAY_FLAG` | `secondSet` | `b3` | picks the second word of flags, 4 bytes further on (`+0x21446D0`) |
| `_SET_PED_GAMEPLAY_RESPONSE_FLAG` | `secondSet` | `b3` | picks the second word of flags, 4 bytes further on (`+0x4BE11F0`) |
| `_SET_PED_JUDGEMENT_DIALOGUE_PARAMS` | `dialogue:Hash` | `i1` | kept at `+0x2E8`; 0 takes a default (`+0x4BE0DC0`) |
| `_SET_PED_MELEE_ATTACK_TIMER` | `timerName` | `hash2` | the worker's key beside the timer (`+0x4BE06F0`, `+0xD5D4B0`) |
| `_SET_PED_MELEE_MOVESET` | `flags` | `i2` | bits 0x1B are kept, 4 is always added, as _CLEAR_PED_MELEE_STYLE_DAMAGE_PACK's (`+0x4BE0680`) |
| `_SET_PED_MODE_TYPE` | `immediate` | `b2` | TRUE changes the mode at once, as TASK_SET_CROUCH_MOVEMENT's (`+0x4BE0420`) |
| `_SET_PED_ROLE` | `roleValue140` | `i2` | kept at `+0x140` of the ped's component (`+0x2144540`) |
| `SET_PED_SPHERE_DEFENSIVE_AREA` | `areaFlag3C` | `p5` | kept at `+0x3C` of the defensive area (`+0x18F83C0`) |
|  | `setAnimalArea` | `p7` | as in SET_PED_DEFENSIVE_AREA_VOLUME (`+0x1C3C6D0`) |
| `SET_PED_USING_ACTION_MODE` | `durationMs` | `p2` | -1 without an end, else times 0.001 (`+0x4BDFF80`) |
| `_SET_PERSCHAR_COORDS` | `coords:Vector3` | `entity2` | each part is compared with 100000 as a position's (`+0x4BDFC10`); never looked up as an entity |
| `_SET_PLAYER_FACIAL_MOOD` | `priority` | `i2` | 0 to 6, turned into a place by a table; more does nothing (`+0x4BDF8E0`) |
| `_SET_REMOVE_PED_NETWORKED` | `delayMs` | `p1` | below 0 takes 5000, else its low 16 bits (`+0x190E9E0`) |
| `_SHOOT_TRIGGER_AT_COORDS` | `shotFlag1` | `p4` | bit 1 of the shot's flags (`+0x4BDE9F0`) |
|  | `shotValue` | `p5` | kept in the shot beside a number fixed at -1 |
|  | `shotValue2` | `p7` | the worker's last number |
| `_SHOULD_PED_DEFER_INTERACTION` | `includeBusyFlag` | `b1` | TRUE also answers yes for the byte `+0x248` (`+0x21444B0`) |
| `_SHUN_PLAYER_FOR_TIME` | `entryIndex` | `i1` | the low byte, below the count of entries, as in _PED_SET_INTERACTED_WITH_PLAYER (`+0x4BDE970`) |
| `SPAWNPOINTS_START_SEARCH` | `height` | `p4` | the box's half height (`+0x3A925B0`) |
|  | `searchValue68` | `p6` | kept in the search beside its duration |
|  | `searchValueC0` | `f6` | kept in the search |
|  | `searchValueC4` | `p8` | kept in the search |
| `_START_PED_SCRIPTED_REACTION` | `setReactionFlag` | `b1` | TRUE sets bit 2 of the component's `+0x4C` when the reaction starts (`+0x4A9A9C0`) |
| `_TRIGGER_PED_FLINCH_AT_COORD` | `direction` | `i2` | 0 to 5; for some of them the side is drawn at random (`+0x4BDDD80`) |
| `_UNLOAD_PED_ITEM_INTERACTION` | `interactionId` | `i1` | what _LOAD_PED_ITEM_INTERACTION returns: found in the ped's table by it (`+0x44D2600`) |
| `_UPDATE_PED_POPULATION_IN_POP_CONTROL_SPHERE` | `enabled` | `b0` | one global switch (`+0x4BDD900`) |
| `VI_CREATE_PED_ASYNC` | `networked` | `b4` | the network choice every creation native has before its host choice (`+0x115B2F0`) |
|  | `scriptHost` | `b5` | TRUE is needed for the script's own check (`+0x4BED600`) |
|  | `outfitRequest:Hash64` | `any8` | the first 8 bytes of a 12-byte request, copied whole (`+0x115B2F0`) |
|  | `outfitRequestPart` | `i9` | its last 4 bytes |
|  | `createOption362` | `b3` | kept in the creation's settings (`+0x115B2F0`, its fifth argument) |
|  | `addHeightOffset` | `b10` | TRUE adds the model's own height above the ground to the position (`+0x4BED600`); at a height of -200 or less the ground is looked up |

## VEHICLE

What each handler does with the cell, read in the code; nothing here was tried in the game. A name such as `wellValue80` says where the game keeps a number whose reader was not found; `unusedN` is not read.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_ACTIVATE_VEHICLE_FLAG_OVERRIDE` | `value` | `b2` | the byte beside the override (`+0x4ABE190`) |
| `_ADD_PICK_UP_ROPE_TARGET_FOR_TOW_TRUCK` | `towTruck:Vehicle` | `entity` | resolved as a vehicle (`+0x4ABDF20`) |
|  | `target` | `entity2` | the entity its rope may pick up |
| `ADD_VEHICLE_STUCK_CHECK_WITH_WARP` | `checkValue24` | `f1` | kept at `+0x24` of the vehicle's stuck check (`+0x29E26A0`) |
|  | `checkValue28` | `i2` | kept at `+0x28` of the same |
|  | `checkFlag1` | `b3` | first of the check's three switches |
|  | `checkFlag2` | `b4` | second of them |
|  | `checkFlag3` | `b5` | third of them |
|  | `warpNodeCount` | `i6` | not 0, else nothing; one byte kept at `+0x31` (`+0x4ABDCA0`) |
| `_ADD_VEHICLE_TO_STORED_STATES` | `detailed` | `b1` | FALSE keeps less of the vehicle's state (`+0x4ABDC30`) |
| `ARE_ANY_VEHICLE_SEATS_FREE` | `excludeFlaggedSeats` | `b1` | TRUE does not count a seat with bit 3 of its `+0x31` set (`+0x575ED60`) |
| `ATTACH_ENTITY_TO_CARGOBOB` | `cargobob:Vehicle` | `entity` | resolved as a vehicle (`+0x4ABD210`) |
|  | `cargo` | `entity2` | resolved as any entity and tested for its kind |
| `_ATTACH_ENTITY_TO_TOW_TRUCK` | `target` | `entity2` | resolved as any entity (`+0x4ABD150`) |
|  | `attachOption` | `b2` | TRUE calls the attach function `+0x388D450`; FALSE first looks for the tow and hook components and answers 1 to 4 when one is missing (`+0x4ABD150`) |
|  | `hookIndex` | `i3` | below the count of hooks (`+0x388D5A0`) |
|  | `attachPart` | `i4` | 0 finds the part itself (`+0x18927B0`) |
| `ATTACH_VEHICLE_ON_TO_TRAILER` | `attachPoint` | `i2` | -1 takes the vehicle's own (`+0x1B2BCC0`) |
| `ATTACH_VEHICLE_TO_CARGOBOB` | `cargobob:Vehicle` | `entity` | resolved as a vehicle (`+0x4ABD040`) |
|  | `vehicle:Vehicle` | `entity2` | resolved as a vehicle |
| `_BAKE_VEHICLE_SETUP_FROM_DATA` | `storedState` | `i0` | looked up among the stored vehicle states (`+0x24EF650`) |
|  | `preset:Hash` | `i1` | binary search by hash in the sorted presets (`+0x4ABCD10`) |
|  | `items` | `any2` | a script array of item hashes |
| `_BAKE_VEHICLE_SETUP_FROM_STORED_STATE` | `storedState` | `i0` | looked up among the stored vehicle states (`+0x24EF650`) |
| `BRING_VEHICLE_TO_HALT` | `haltFlag4D` | `b3` | kept at `+0x4D` of the halt (`+0x3D55610`) |
|  | `haltFlag58` | `p3` | kept at `+0x58` of the halt; TRUE also looks at the vehicle's engine component |
| `_BRING_VEHICLE_TO_HALT_FOR_PED` | `ped` | `entity2` | who the halt is for (`+0x4ABCB40`) |
|  | `durationMs` | `i3` | times 0.001, where BRING_VEHICLE_TO_HALT has its duration |
|  | `haltFlag4D` | `b4` | as in BRING_VEHICLE_TO_HALT |
|  | `haltFlag58` | `b5` | as in BRING_VEHICLE_TO_HALT |
|  | `haltValue5C` | `i6` | kept at `+0x5C` of the halt |
| `_BRING_VEHICLE_TO_HALT_MS` | `haltFlag4D` | `b3` | as in BRING_VEHICLE_TO_HALT |
|  | `haltFlag58` | `b4` | as in BRING_VEHICLE_TO_HALT |
| `_CLEAR_CARGO_FROM_VEHICLE` | `clearAttached` | `b1` | TRUE also goes over what is attached (`+0x4ABBA30`) |
| `_CLEAR_NAMED_VEHICLE_CONTROL_INPUT` | `timing` | `i2` | 0 at once, 1 after a random time up to the last value, 2 after exactly it; more counts as 0 (`+0x6C4F0`, `+0x6D1B0`) |
|  | `delayMs` | `i3` | the time timing 1 and 2 use |
| `_CLEAR_VEHICLE_SMOULDERING` | `fullCleanup` | `b1` | TRUE also runs `+0xF190C0` and `+0xF96B70` on the vehicle, which STOP_ENTITY_FIRE reaches too |
| `_CREATE_TRAIN_ASYNC` | `unused1:int` | `any1` | no function reads the cell |
| `DELETE_MISSION_TRAIN` | `train:Entity*` | `train` | the train's 16 bytes, read and then emptied (`+0x4AB7140`), as DELETE_ENTITY's |
| `DETACH_ENTITY_FROM_CARGOBOB` | `cargobob:Vehicle` | `entity` | resolved as a vehicle (`+0x4AB7050`) |
|  | `cargo` | `entity2` | resolved as any entity |
| `_FLAG_VEHICLE_FOR_DELETION` | `vehicle:Entity*` | `ref0` | the vehicle's 16 bytes, read and then emptied (`+0x4AB5E20`) |
| `_FORCE_VEHICLE_THEFT_BY_PED` | `setDoorsLocked1` | `b2` | TRUE also sets the doors' lock state 1, with SET_VEHICLE_DOORS_LOCKED's function (`+0xFC5030`) |
| `_GET_ALL_STORED_VEHICLE_STATES` | `detailed` | `b1` | picks which of the states count (`+0x4AB5700`) |
| `_GET_DEPENDENT_PARTS_FOR_VEHICLE_MOD_ITEM` | `item:Hash` | `i1` | binary search by hash in the sorted items; 0 does nothing (`+0x4C08A50`) |
|  | `outSecondParts` | `ref2` | a script array that gets the second list |
|  | `outFirstParts` | `ref3` | a script array that gets the first list |
| `_GET_ENTRY_POINT_POSITION` | `vehicle` | `entity2` | resolved, its entry points looked at (`+0x4C08610`) |
|  | `seat` | `i2` | -1 for the driver's, below that nothing: 1 more is the game's own seat number |
| `_GET_IS_VEHICLE_ELIGIBLE_FOR_TRACKED_TYPE` | `trackedType:Hash` | `i1` | binary search by hash in the tracked types (`+0xD35AF0`) |
| `_GET_MOD_ITEMS_FOR_SLOT` | `excludedItems` | `any2` | a script array of item hashes (`+0x4AB0790`) |
| `_GET_NUMBER_OF_VEHICLES_BETWEEN_LINKED_VEHICLES` | `otherVehicle` | `entity2` | resolved as a vehicle (`+0x4AAEA40`) |
|  | `maxCount` | `i2` | above 0, how many links are followed |
| `_GET_NUM_AVAILABLE_VEHICLE_SEATS` | `ignoreOccupants` | `b1` | TRUE counts the seats themselves, FALSE only the empty ones (`+0x1B99FF0`) |
| `_GET_PHYSICAL_HOOK_OF_TOW_TRUCK` | `hookIndex` | `i1` | -1 for the first (`+0x20611A0`) |
| `_GET_POSSIBLE_PRESETS_FOR_VEHICLE_ITEM` | `filters` | `any1` | a script array, empty for no filter (`+0x4AAE220`) |
| `_GET_PREDEFINED_VEHICLE_HASH` | `ignoreCustomFlag` | `b1` | FALSE answers 0 for a vehicle whose data has bit 1 of `+0x4E9` (`+0x4AAE1A0`) |
| `_GET_PURCHASABLE_PAINT_RGB` | `outRed:int*` | `outRed` | one 32-bit number written, 0 to 255 (`+0x4AADA80`) |
|  | `outGreen:int*` | `outGreen` | one 32-bit number written, 0 to 255 |
|  | `outBlue:int*` | `outBlue` | one 32-bit number written, 0 to 255 |
| `_GET_RANDOM_VEHICLE_IN_XY_AREA` | `x1` | `f0` | the first corner (`+0x4AAD180`) |
|  | `y1` | `f1` | the first corner |
|  | `x2` | `f2` | the other corner |
|  | `y2` | `f3` | the other corner |
|  | `modelKey:Hash64` | `any4` | handed to the model lookup (`+0x4AAD180`, `+0xBF810`); 0 for any model |
| `_GET_RESULT_OF_VEHICLE_QUERY_ASYNC` | `query` | `i1` | kept at `+0x4` of the request (`+0x582FD40`) |
|  | `queryFlag0` | `b2` | bit 0 of the request's flags |
|  | `queryFlag1` | `b3` | bit 1 of the request's flags |
| `_GET_SEGMENT_SPEED_LIMIT_FOR_VEHICLE` | `inMilesPerHour` | `b1` | TRUE multiplies the limit by 2.237, metres a second to miles an hour (`+0x127B340`) |
| `_GET_VEHICLE_DOORWAY_POSITION` | `option` | `b1` | given to the vehicle's own position call (`+0x4AABEF0`) |
| `_GET_VEHICLE_MAKE_TEXT_INFO_FROM_MODEL` | `outMakeText` | `ref1` | gets 8 bytes, the make's text ids (`+0x4AAB580`) |
|  | `outModelText:int*` | `ref2` | one 32-bit number written (`+0x4AAB580`) |
| `_GET_VEHICLE_MODEL_SLOT_ITEMS` | `vehicleKit:Hash` | `i0` | binary search by hash (`+0x4AAAB00`) |
|  | `slot` | `i1` | compared with the kit's slots (`+0x32EBC70`) |
| `_GET_VEHICLE_PED_WOULD_STEAL` | `vehicle:Vehicle` | `entity` | resolved as a vehicle (`+0x213C4B0`) |
|  | `ped:Ped` | `entity2` | resolved as a ped |
| `_GET_VEHICLE_PERCENT_HEALTH` | `includeAllParts` | `b1` | FALSE leaves parts out of the sum (`+0x5B94DF0`) |
| `_GET_VEHICLE_PRESET_MAKE_ITEM` | `preset:Hash` | `i0` | binary search by hash in the sorted presets (`+0x4AAA790`) |
| `_GET_VEHICLE_TOWING_VEHICLE` | `outVehicle:Entity*` | `outVehicle` | an entity's 16 bytes written (`+0x2A6520`) |
| `GET_VEHICLE_TRAILER_VEHICLE` | `trailer:Entity*` | `trailer` | an entity's 16 bytes written (`+0x2A6520`) |
| `_HAS_SEAT_FREE_IN_VEHICLE` | `includeFlaggedSeats` | `b1` | FALSE does not count a seat with bit 7 of its `+0x34` set (`+0x13F8170`) |
| `_IS_BOAT_GROUNDED` | `minSpeed` | `f1` | compared at the end; below 0 it counts as none (`+0x4AA8A30`) |
|  | `depth` | `f2` | 0 or more, the distance given to the boat's own test |
| `IS_HELI_PART_BROKEN` | `firstRotor` | `p1` | looks at the first rotor (`+0x3DDA50`) |
|  | `secondRotor` | `p2` | looks at the second rotor (`+0x3DDA80`) |
|  | `tailPart` | `p3` | looks at a part of the body found by its bone (`+0x3DDAB0`) |
| `_IS_ROUTE_VEHICLE_GOING_WRONG_WAY` | `outMoving` | `any1` | TRUE when the answer is and the vehicle goes faster than 0.5 (`+0x4AA7DC0`) |
|  | `outBackwards` | `any2` | TRUE when it faces against the route but goes backwards, by _IS_VEHICLE_GOING_BACKWARDS's test (`+0x4FE3840`); then the answer is FALSE |
| `IS_VEHICLE_A_CONVERTIBLE` | `includeOtherRoofs` | `p1` | TRUE goes on with the vehicle's other roof settings (`+0x213BB30`) |
| `IS_VEHICLE_DRIVEABLE` | `checkEngineState` | `p2` | TRUE with isOnFireCheck's answer also runs `+0x1095B20` |
| `_IS_VEHICLE_IN_SIREN_STATE` | `secondState` | `b1` | asks for the state 0xE91D4563 in place of 0xF9C8D7FC (`+0x4AA7640`) |
| `IS_VEHICLE_WHEEL_DESTROYED` | `outWheel` | `ref1` | gets the wheel's number, 0 for none (`+0x11CF470`) |
| `_OVERRIDE_VEHICLE_SEAT_RESERVATION` | `reservationIndex` | `i1` | below the count of the model's reservations (`+0x4C05B50`) |
| `_PICK_VEHICLE_MODEL_FROM_POPULATION_SET` | `outModelKey` | `ref1` | 8 bytes, all ones for none (`+0x213B970`) |
|  | `outVariation` | `ref2` | -1 for none |
| `_PROCESS_VEHICLE_DUMMY_CONVERSION` | `allow` | `b1` | FALSE clears bit 8 of the component's flags (`+0x213B910`) |
| `_RACE_SET_GLOBAL_RUBBER_BANDING` | `rubberBandingA` | `f0` | one of the two numbers every racing playback gets (`+0x2E507F0`) |
|  | `rubberBandingB` | `f1` | the other |
| `_RECORD_VEHICLE_DAMAGE_EVENT` | `damageInfo` | `ref1` | a script block (`+0x2B7A160`) |
|  | `eventValue` | `i2` | put beside it in the event |
| `_SELECT_WORLD_EVENT_ASYNC` | `selection` | `i0` | one byte kept in the request (`+0x2B2FDF0`) |
| `_SET_ACTIVE_FISHING_LINE_TARGET` | `target` | `entity2` | resolved as any entity (`+0x4AA46F0`) |
|  | `lineValue90` | `f2` | kept at `+0x90` of the line |
|  | `lineValue94` | `f3` | kept at `+0x94` of the line |
| `_SET_ALL_VEHICLE_GENERATORS_ACTIVE_IN_VOLUME` | `generatorOption` | `b3` | the worker's last argument (`+0x4AA4570`) |
| `_SET_ALL_VEHICLE_GENERATORS_DISABLED_FOR_VOLUME` | `generatorOption` | `b1` | kept beside the toggle (`+0x4AA4530`) |
| `SET_BOAT_REMAINS_ANCHORED_WHILE_PLAYER_IS_DRIVER` | `remainAnchored` | `p1` | bit 2 of the anchor's flags (`+0x4AA37E0`) |
|  | `anchorFlag5` | `p2` | bit 5 of the anchor's flags |
| `_SET_CARGO_COMPARTMENT_LOCKED` | `compartment` | `i2` | 0 for all, 1 for the first; others by number (`+0x4AA3480`) |
| `_SET_CARGO_COMPARTMENT_OPEN` | `open` | `b1` | the state the doors get (`+0x4AA3270`) |
|  | `atOnce` | `b2` | TRUE runs the same call as SET_VEHICLE_DOOR_LATCHED's kind (`+0x5D2E20`) |
|  | `compartment` | `i3` | 0 for all, 1 for the first; others by number |
| `_SET_CUSTOM_VEHICLE_SPEED_MULTIPLIERS` | `speedMultiplier1` | `f1` | kept at `+0xCD0` (`+0x4AA2DC0`) |
|  | `speedMultiplier2` | `f2` | kept at `+0xCD4` |
|  | `speedMultiplier3` | `f3` | kept at `+0xCD8` |
| `_SET_DETAILED_STORED_VEHICLE_STATE` | `detailed` | `b1` | FALSE drops the detailed state (`+0x4AA2C60`) |
| `_SET_EMERGENCY_VEHICLE_SIREN_STATE` | `sirenState` | `i1` | 0 to 5, more does nothing (`+0x4AA26A0`) |
|  | `timing` | `i2` | as in _CLEAR_NAMED_VEHICLE_CONTROL_INPUT |
|  | `delayMs` | `i3` | as in _CLEAR_NAMED_VEHICLE_CONTROL_INPUT |
| `_SET_ENTITY_ACCESS_TO_VEHICLE` | `access` | `i2` | the number kept beside the entity in the vehicle's list (`+0x4DC42F0`) |
| `_SET_FORCED_FACING_ANGLE` | `facingFlag3` | `b2` | bit 3 of the ped's facing flags (`+0x2DB04D0`), what _CLEAR_FORCED_FACING clears |
| `_SET_HEADLIGHT_STATE_OF_VEHICLE` | `headlightState` | `i1` | 0 to 3, more does nothing (`+0x5E8B870`) |
|  | `timing` | `i2` | as in _CLEAR_NAMED_VEHICLE_CONTROL_INPUT |
|  | `delayMs` | `i3` | as in _CLEAR_NAMED_VEHICLE_CONTROL_INPUT |
| `_SET_LIGHTS_STATE` | `on` | `b2` | the state the lights get (`+0x4AA1570`) |
|  | `timing` | `i3` | as in _CLEAR_NAMED_VEHICLE_CONTROL_INPUT |
|  | `delayMs` | `i4` | as in _CLEAR_NAMED_VEHICLE_CONTROL_INPUT |
| `_SET_LIGHTS_TO_CONTROL_INPUT_STATE` | `flag:Hash` | `i1` | looked up by hash, as _SET_LIGHTS_STATE's (`+0x6BEE0`) |
|  | `on` | `b2` | the state the lights get |
|  | `timing` | `i3` | as in _CLEAR_NAMED_VEHICLE_CONTROL_INPUT |
|  | `delayMs` | `i4` | as in _CLEAR_NAMED_VEHICLE_CONTROL_INPUT |
| `_SET_LOCATION_CONTENT_RESTRICTED_UNTIL` | `content` | `i1` | goes with the location into the restriction's key (`+0x1224220`) |
|  | `untilTime` | `i2` | 0 takes the restriction away |
| `_SET_LOCATION_POPULATION_RESTRICTED_UNTIL` | `population` | `i1` | goes with the location into the restriction's key (`+0x1224220`) |
|  | `untilTime` | `i2` | 0 takes the restriction away |
| `_SET_LONGARM_CARRY_LIMIT` | `limit` | `i1` | kept at `+0x234`; not below the count at `+0x24C` (`+0x1AAC8D0`) |
| `SET_MISSION_TRAIN_AS_NO_LONGER_NEEDED` | `train:Entity*` | `train` | the train's 16 bytes, read and then emptied (`+0x4AA1290`) |
| `SET_MISSION_TRAIN_COORDS` | `heading` | `f2` | radians: its sine and cosine turn the train (`+0x4AA10A0`) |
| `SET_PICKUP_ROPE_LENGTH_FOR_CARGOBOB` | `ropeFlag6` | `b3` | bit 6 of the rope's `+0x130` (`+0x388D960`) |
| `_SET_PICKUP_ROPE_LENGTH_FOR_VEHICLE` | `ropeFlag6` | `b3` | bit 6 of the rope's `+0x130` (`+0x4AA05F0`) |
|  | `ropeIndex` | `i4` | below 0 for every rope of the vehicle, else below their count |
| `SET_PLANE_TURBULENCE_MULTIPLIER` | `applyNow` | `b2` | TRUE also changes the plane's running value (`+0x4AA0550`) |
| `_SET_RESPAWN_TIME_FOR_VEHICLE_GENERATOR` | `respawnTime:int` | `hash1` | written as it is into the generator (`+0x4AA0430`) |
| `_SET_SCRIPT_HASH_PAIR_FLAG` | `firstHash:Hash` | `i0` | the high half of the pair the table is keyed by (`+0x4AA0260`) |
|  | `secondHash:Hash` | `i1` | the low half |
| `_SET_SCRIPT_HASH_STATE` | `hash:Hash` | `i0` | the key of the table (`+0x2B30300`) |
| `_SET_SPORTS_PED_CONTROL_SCALE` | `enable` | `b1` | bit 20 of the component's flags; the scale is only kept when TRUE (`+0x4AA0020`) |
| `_SET_VEHICLE_ACTION_CALLBACKS` | `actionA` | `any1` | 0 clears the vehicle's first list (`+0x5A82370`) |
|  | `actionB` | `any2` | 0 clears its second list |
|  | `actionC` | `any3` | 0 clears its third list |
| `_SET_VEHICLE_ACTION_STATE` | `state` | `i1` | kept in the action's place (`+0x3826C00`) |
|  | `delayMs` | `i2` | added to the time |
|  | `actionSlot` | `i3` | 1 or more, which action |
| `_SET_VEHICLE_ACTIVITY_RESTRICTED_UNTIL` | `untilTime` | `i1` | 0 takes the restriction away (`+0x1224220`) |
| `SET_VEHICLE_AUTOMATICALLY_ATTACHES` | `automaticallyAttaches` | `p1` | kept at `+0x70` of the attach component (`+0x4A9EE70`) |
|  | `vehicleFlag1` | `p2` | bit 1 of another component's flags |
| `_SET_VEHICLE_CONTROL_INPUT_FLOAT` | `flags` | `i3` | or'ed with 0x1000 (`+0x5D96B10`) |
| `_SET_VEHICLE_CONTROL_INPUT_INT` | `flags` | `i3` | or'ed with 0x1000 (`+0x5D96A80`) |
| `SET_VEHICLE_DAMAGE_SCALES` | `damageScale1` | `b1` | first of four bytes put together (`+0x4A9E430`) |
|  | `damageScale2` | `b2` | second of them |
|  | `damageScale3` | `b3` | third of them |
|  | `damageScale4` | `b4` | fourth of them |
| `SET_VEHICLE_DOOR_LATCHED` | `latched` | `p2` | TRUE latches the door, FALSE lets it go (`+0x4A9DD60`) |
|  | `doorFlag1` | `p3` | bit 1 of the door's flags `+0x58` |
|  | `doorFlag3` | `p4` | TRUE sets bit 3 of the door's `+0x5C` and runs `+0x5D4FA0`, which SET_VEHICLE_DOORS_SHUT reaches too |
| `SET_VEHICLE_FORWARD_SPEED` | `withoutPhysicsJolt` | `b2` | FALSE lets the change count as a jolt above 3 and gives the brake no limit (`+0x1E38C0`) |
| `SET_VEHICLE_LIGHT_MULTIPLIER` | `lightFlag1` | `b1` | bit 1 of the light component's `+0x63` (`+0x4A9CEF0`); a switch, no number |
| `_SET_VEHICLE_MAXIMUM_AND_MINIMUM_GEAR` | `maxGear` | `i1` | -1 for the vehicle's own, held below its count (`+0x4A9CD60`) |
|  | `minGear` | `i2` | held to 0 or more, the running gear raised to it |
| `SET_VEHICLE_ON_GROUND_PROPERLY` | `groundOption1` | `b1` | inverted into the placing's options, only for vehicle kinds of 7 and above (`+0xF26720`) |
|  | `unused3` | `i2` | handed over, not found among what the worker reads (`+0xF26720`) |
|  | `groundOption2` | `p1` | sets another of the placing's options |
| `_SET_VEHICLE_PART_DAMAGE` | `includeChildren` | `b3` | TRUE also goes over the part's own parts (`+0x205BBE0`) |
|  | `damageOption` | `b4` | given to the same call |
|  | `culprit` | `entity2` | resolved as any entity (`+0x2B79A20`) |
|  | `cause:Hash` | `i6` | the high half of the damage's cause |
| `_SET_VEHICLE_PART_DAMAGE_STATE` | `damageOption` | `b3` | given where _SET_VEHICLE_PART_DAMAGE gives its own (`+0x37FD400`) |
|  | `culprit` | `entity2` | resolved as any entity (`+0x2B79BA0`) |
|  | `cause:Hash` | `i5` | the high half of the damage's cause |
| `_SET_VEHICLE_PART_GROUP_DAMAGE` | `includeChildren` | `b3` | as in _SET_VEHICLE_PART_DAMAGE (`+0x1D64C00`) |
|  | `damageOption` | `b4` | as in _SET_VEHICLE_PART_DAMAGE |
|  | `culprit` | `entity2` | resolved as any entity (`+0x5B3B140`) |
|  | `cause:Hash` | `i6` | the high half of the damage's cause |
| `_SET_VEHICLE_PART_GROUP_DAMAGE_STATE` | `damageOption` | `b3` | as in _SET_VEHICLE_PART_DAMAGE_STATE (`+0x37FD500`) |
|  | `cause:Hash` | `i5` | the high half of the damage's cause |
| `SET_VEHICLE_PROVIDES_COVER` | `coverFlag0` | `b1` | bit 0 beside toggle's bit 1 in the component's `+0x160` (`+0x5E8B3B0`) |
| `SET_VEHICLE_SEARCHLIGHT` | `searchlightOn` | `b1` | the light's own state (`+0xB26D30`) |
|  | `lightFlagE5` | `b2` | kept at `+0xE5` of the searchlight (`+0x43C0670`) |
|  | `lightFlagE6` | `b3` | kept at `+0xE6` of the searchlight |
| `_SET_VEHICLE_SECONDARY_PREFETCH_COORDS` | `prefetchValue` | `i1` | the worker's last argument (`+0x18B4C30`) |
| `SET_VEHICLE_SHOOT_AT_TARGET` | `targetEntity` | `p2` | resolved as any entity; empty takes the coordinates (`+0x4A9C5A0`) |
|  | `targetCoords:Vector3` | `p3` | handed on as the position to fire at, never looked up as an entity (`+0x4A9C5A0`) |
|  | `shootOption1` | `p4` | first switch of the weapon's fire call |
|  | `shootOption2` | `p5` | second switch of the weapon's fire call |
| `_SET_VEHICLE_STUCK_TIMER_LIMITS` | `stuckLimit1` | `i1` | 16 bits kept at `+0x20` of the stuck check (`+0x4119F10`) |
|  | `stuckLimit2` | `i2` | 16 bits kept at `+0x22` |
|  | `stuckLimit3` | `i3` | 16 bits kept at `+0x24` |
|  | `stuckLimit4` | `i4` | 16 bits kept at `+0x26` |
| `_SET_VEHICLE_WEAPON_AIM_AT_COORD` | `seat` | `i1` | 1 more is the game's own seat number (`+0x4A9B810`) |
|  | `weapon` | `hash2` | compared with the seat's weapons (`+0x2510270`) |
|  | `fire` | `b4` | FALSE only aims (`+0x4A9B810`) |
|  | `turnAtOnce` | `b5` | TRUE sets the weapon's direction without its movement (`+0x12E7380`) |
|  | `shootOption1` | `b6` | as SET_VEHICLE_SHOOT_AT_TARGET's first switch |
| `_START_FOLLOW_VEHICLE_OFFSET` | `targetVehicle:Vehicle` | `entity2` | resolved as a vehicle, not the follower itself (`+0x4A9AA20`) |
|  | `followValue4` | `f2` | the follow's settings, `+0x4` (`+0x49FEAD0`) |
|  | `followValue8` | `f3` | `+0x8` of the settings |
|  | `followValueC` | `f4` | `+0xC` of the settings |
|  | `followValue10` | `f5` | `+0x10` of the settings |
|  | `followValue14` | `f6` | `+0x14` of the settings |
|  | `followValue18` | `f7` | `+0x18` of the settings |
|  | `followValue1C` | `f8` | `+0x1C` of the settings |
|  | `followValue20` | `f9` | `+0x20` of the settings |
|  | `followValue24` | `f10` | `+0x24` of the settings |
|  | `followFlag28` | `b11` | `+0x28` of the settings |
|  | `followFlag29` | `b12` | `+0x29` of the settings |
|  | `followFlag2A` | `b13` | `+0x2A` of the settings |
| `_TRIGGER_LOCALIZED_DIRT_AT_COORD` | `radius` | `f2` | kept beside the position (`+0x3D3B440`) |
|  | `dirtOption` | `b3` | picks another of the vehicle's dirt places |
| `_TRIGGER_PED_VEHICLE_LOCK_ACTION` | `lock` | `b2` | picks the lock or the unlock bit (`+0x4A99690`) |
| `_TRIGGER_TRAIN_WHISTLE` | `onlyWhenAllowed` | `p2` | TRUE asks first whether the train may whistle now (`+0x5B11E20`) |
|  | `force` | `p3` | TRUE leaves that question out |
| `_UPDATE_KEPT_VEHICLE_STATE` | `detailed` | `b2` | FALSE drops the detailed state first (`+0x4A98D00`) |
| `VI_CREATE_VEHICLE_ASYNC` | `float50` | `f50` | the block's word at `+0x50` |
|  | `unused58:int` | `unused58` | no function reads the cell |

## WEAPON

What each handler does with the cell, read in the code; nothing here was tried in the game. A name such as `wellValue80` says where the game keeps a number whose reader was not found; `unusedN` is not read.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_CAN_ENABLE_PED_WEAPON_GUID` | `outAlreadyEnabled` | `ref2` | the second answer (`+0x255ABD0`) |
| `_DISABLE_WEAPON_SELECTION_FOR_PED` | `reason` | `i2` | handed to the shared worker (`+0x4AB6100`) |
| `_GET_AMMO_IN_CLIP_BY_INVENTORY_UID` | `inventoryUid:InventoryGuid*` | `inventoryUid` | 16 bytes read as four numbers (`+0x10FF7B0`) |
| `GET_BEST_PED_SHORTARM_GUID` | `weaponOption1` | `p2` | handed over with the ped (`+0x4AB4300`) |
|  | `weaponOption2` | `p3` | handed over with the ped (`+0x4AB4300`) |
|  | `outGUID:InventoryGuid*` | `outGUID` | 16 bytes written as four numbers (`+0x1079700`) |
| `GET_BEST_PED_WEAPON` | `weaponOption1` | `p1` | handed over with the ped (`+0x5E8C190`) |
|  | `weaponOption2` | `p2` | handed over with the ped (`+0x5E8C190`) |
| `_GET_BEST_PED_WEAPON_IN_GROUP` | `searchOption` | `p2` | one byte of the search's settings (`+0x2563AB0`) |
|  | `firstKind` | `p3` | the search's kind is 2, or 1 with TRUE (`+0x4AB4270`) |
| `_GET_BEST_PED_WEAPON_IN_INVENTORY` | `weaponOption1` | `p1` | handed over with the ped (`+0x4AB40F0`) |
|  | `weaponOption2` | `b3` | handed over with the ped (`+0x4AB40F0`) |
|  | `guidPrimary:InventoryGuid*` | `guidPrimary` | 16 bytes written as four numbers (`+0x1079700`) |
| `_GET_BEST_PED_WEAPON_IN_INVENTORY_BY_GROUP` | `searchOption` | `b3` | as in _GET_BEST_PED_WEAPON_IN_GROUP |
|  | `firstKind` | `b4` | as in _GET_BEST_PED_WEAPON_IN_GROUP |
|  | `outGuid:InventoryGuid*` | `outGuid` | 16 bytes written as four numbers (`+0x4AB41D0`) |
| `_GET_CURRENT_PED_WEAPON_GUID` | `outGuid:InventoryGuid*` | `outGuid` | 16 bytes written as four numbers (`+0x1079700`) |
| `_GET_DEFAULT_AMMO_LIST_FOR_INVENTORY_ITEM` | `outAmmo` | `any2` | a script array, made anew when it is too small (`+0x4AB3340`) |
| `_GET_DEFAULT_AMMO_LIST_FOR_WEAPON_OBJECT` | `outAmmo` | `any1` | a script array, made anew when it is too small (`+0x4AB32D0`) |
| `GET_MAX_AMMO_BY_TYPE` | `ammoType:Hash` | `i2` | binary search by hash in the sorted ammo types (`+0x4AB12B0`) |
| `_GET_PREDEFINED_WEAPON_AMMO_ITEMS` | `ammoType:Hash` | `i0` | compared with the ammo type of each item (`+0x4AADF40`) |
|  | `outItems` | `any1` | a script array |
| `_GET_PREFERRED_PED_WEAPON_GUID_IN_GROUP` | `searchOption` | `b3` | the search's last switch (`+0x4AADE80`) |
|  | `outGuid:InventoryGuid*` | `outGuid` | 16 bytes written as four numbers (`+0x1079700`) |
| `_GET_WEAPON_GUID_EQUIPPED_IN_INVENTORY` | `outGuid:InventoryGuid*` | `outGuid` | 16 bytes written as four numbers |
| `_GET_WEAPON_OBJECT_GUID` | `outGuid:InventoryGuid*` | `outGuid` | 16 bytes written as four numbers (`+0x3EAF2D0`) |
| `_GET_WIELDED_PED_WEAPON` | `searchOption` | `b1` | one byte of the search's settings (`+0x4AA9850`) |
| `HAS_PED_GOT_WEAPON` | `where` | `p2` | 0 or below the ped's weapons, 1 a wider search, 3 another place (`+0x1AEE780`); the scripts pass -1 |
| `_HAS_WEAPON_ASSETS_LOADED_FOR_PED` | `interactionId` | `i1` | found in the table _UNLOAD_PED_ITEM_INTERACTION looks in (`+0x504440`) |
| `_MAKE_PED_DROP_ALL_WEAPONS` | `unused2` | `b1` | not among what is handed on (`+0x4AA64F0`) |
|  | `viaEvent` | `b2` | TRUE drops them through the ped's event 0xF2F70B03 (`+0x2556890`) |
| `MAKE_PED_DROP_WEAPON` | `dropFlag4` | `p1` | bit 4 of the drop's flags (`+0x4AA6320`) |
|  | `keepPosition` | `p3` | only counts for attach point 0 (`+0x4AA61C0`) |
|  | `asMissionEntity` | `p4` | TRUE makes the dropped weapon a mission entity of the calling script (`+0x4AA6320`, `+0xCB5900`), as SET_ENTITY_AS_MISSION_ENTITY does |
| `_MAKE_PED_DROP_WEAPON_BY_GUID` | `dropFlag4` | `b2` | as in MAKE_PED_DROP_WEAPON |
|  | `asMissionEntity` | `b3` | as in MAKE_PED_DROP_WEAPON |
| `_REMOVE_PED_WEAPONS_OF_TYPE` | `weaponType:Hash` | `i1` | compared with each weapon's type (`+0x2EE6AD0`) |
| `_SET_AMMO_TYPE_FOR_PED_WEAPON_OBJECT` | `weaponObject:Object` | `entity2` | resolved as an object (`+0x133BBD0`) |
| `SET_CURRENT_PED_WEAPON` | `equipFlag1` | `b4` | bit 1 of the request's flags (`+0x255D6A0`) |
|  | `equipFlag2` | `b5` | bit 2 of them; TRUE leaves out the test that the ped can take it now (`+0x4AA2E50`) |
|  | `mode` | `i6` | 1 runs one more check before (`+0x94F250`) |
| `SET_CURRENT_PED_WEAPON_BY_GUID` | `equipFlag1` | `p3` | as in SET_CURRENT_PED_WEAPON (`+0x4AA2F10`) |
|  | `equipFlag2` | `p4` | as in SET_CURRENT_PED_WEAPON |
|  | `mode` | `p5` | as in SET_CURRENT_PED_WEAPON |
| `_SET_ENTITY_WEAPON_STORAGE` | `storageOwner` | `entity2` | resolved as any entity (`+0x44EF440`) |
| `SET_PED_CURRENT_WEAPON_VISIBLE` | `evenWhenEmpty` | `p3` | with the weapon hidden: goes on without looking at what is held (`+0x4AA0AC0`) |
|  | `includeAttached` | `p4` | TRUE also changes what is attached (`+0xBA2F00`) |
| `SET_PED_DROPS_WEAPONS_WHEN_DEAD` | `weaponKinds` | `i1` | bits set or cleared in the ped's `+0x3B1` (`+0x4AA0710`); the scripts pass 1, 2, 4 and 8 |
| `VI_GIVE_ITEM_TO_PED_ASYNC` | `unused2:int` | `requestPrefixLo` | the first 16 bytes of the request are not read (`+0x192CE10`) |
|  | `unused3:int` | `requestPrefixHi` | the first 16 bytes of the request are not read (`+0x192CE10`) |
|  | `packedItemKeys:Hash64` | `packedItemKeys` | two 32-bit numbers by value: the item's key and the preset key |
|  | `packedCountAndOption:Hash64` | `packedCountAndOption` | two 32-bit numbers by value: the mode and the amount |
|  | `packedReasonAndOption:Hash64` | `packedReasonAndOption` | two 32-bit numbers by value: an option and the reason |
|  | `packedRequestFlags:Hash64` | `packedRequestFlags` | two 32-bit numbers by value: two more options |

## Events, population, transport, collectables and what was left

What each handler does with the cell, read in the code; nothing here was tried in the game. A name such as `wellValue80` says where the game keeps a number whose reader was not found; `unusedN` is not read. Several event fields carry the name the game's own code writes them under.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_ADD_AMBIENT_AVOIDANCE_RESTRICTION` | `zoneType` | `p3` | looked up in the table of zone types (`+0x50F80C0`) |
|  | `restrictionValue` | `p6` | the worker's last argument (`+0x5C038F0`) |
| `ADD_AMBIENT_SPAWN_RESTRICTION` | `includeFlags` | `hash1` | 29 bits, as _ADD_AMBIENT_AVOIDANCE_RESTRICTION's (`+0x1C29100`) |
|  | `excludeFlags` | `i2` | 29 bits, as there |
|  | `zoneType:Hash` | `i3` | looked up in the table of zone types (`+0x50F80C0`) |
|  | `restrictionValue` | `i6` | the worker's last argument |
| `_ADD_MODEL_TO_EVENT_MONITOR` | `monitorFlag10` | `p1` | the byte at `+0x10` of the model's entry (`+0x1BBA720`) |
|  | `monitorFlag11` | `p2` | the byte at `+0x11` of the model's entry |
| `ADD_SHOCKING_EVENT_AT_POSITION` | `lifeTime` | `f2` | seconds until the event is over (`+0xFC`, `+0x522F810`); below 0 the event's own, 0 never |
|  | `rangeA` | `f3` | the first of the event's two ranges, at most 50 (`+0x4C`, `+0x60D540`); the event reaches as far as the larger (`+0x872780`); below 0 its own |
|  | `rangeB` | `f4` | the second of the two ranges, at most 50 (`+0x50`, `+0x60D320`); below 0 its own |
|  | `eventSetting3` | `f5` | fourth of them |
|  | `eventSetting4` | `f6` | fifth of them |
|  | `eventSetting5` | `f7` | sixth of them |
|  | `eventSetting6` | `f8` | seventh of them |
|  | `offset` | `vec9` | added to the coordinates |
|  | `eventSetting7` | `f10` | eighth of them |
|  | `eventValue74` | `i11` | kept in the event at `+0x74` |
|  | `eventValue78` | `i12` | kept in the event at `+0x78` |
| `ADD_SHOCKING_EVENT_FOR_ENTITY` | `lifeTime` | `f2` | as in ADD_SHOCKING_EVENT_AT_POSITION |
|  | `rangeA` | `f3` | as in ADD_SHOCKING_EVENT_AT_POSITION |
|  | `rangeB` | `f4` | as in ADD_SHOCKING_EVENT_AT_POSITION |
|  | `eventSetting3` | `f5` | as in ADD_SHOCKING_EVENT_AT_POSITION |
|  | `eventSetting4` | `f6` | as in ADD_SHOCKING_EVENT_AT_POSITION |
|  | `eventSetting5` | `f7` | as in ADD_SHOCKING_EVENT_AT_POSITION |
|  | `eventSetting6` | `f8` | as in ADD_SHOCKING_EVENT_AT_POSITION |
|  | `offset` | `vec9` | added to the entity's position |
|  | `eventSetting7` | `f10` | as in ADD_SHOCKING_EVENT_AT_POSITION |
|  | `eventNumber` | `f11` | given to the event's own setter (its virtual `+0x4E8`) |
|  | `eventFlag6` | `b12` | bit 6 of the event's `+0x112` (`+0x5EB97B0`) |
|  | `eventValue74` | `i13` | kept in the event at `+0x74` |
|  | `eventValue78` | `i14` | kept in the event at `+0x78` |
| `_ANIMSCRIPT_APPLY_ENTITY_ANIM_PARAM` | `target` | `any1` | a script object, its id at 8 (`+0x4F950D0`) |
|  | `values` | `any3` | one to four numbers, by the parameter's kind |
|  | `context` | `ref6` | a script object, its first pointer used |
| `_COLLECTABLE_CATEGORY_GET_COLLECTABLES` | `field` | `hash2` | given to the category's own list call (`+0x208DF20`) |
| `_COLLECTABLE_INCREMENT_NUM_FOUND_WITH_FLAG` | `amount` | `i1` | given to the collectable's own count call (its virtual `+0x78`, `+0x3CE9D40`) |
|  | `flag` | `b2` | given beside it to the same call |
| `COLLECTABLE_INCREMENT_NUM_TURNED_IN` | `setGlobalByte` | `b0` | TRUE sets one global byte (`+0x875E549`) before the count |
| `_CREATE_PROPERTY_LISTENER` | `property` | `any0` | the property's own object (`+0x976E30`) |
| `_DECLARE_BLACKBOARD_KEY` | `name:Hash` | `i1` | the key's 32 bits at 0 of its entry (`+0x5B58A30`) |
|  | `kind` | `i2` | one byte kept at 8 of the entry |
|  | `unused3` | `i3` | handed over and not kept |
|  | `entryValueC` | `i4` | one byte kept at `+0xC` of the entry |
|  | `firstMode` | `b5` | the entry's mode is 2, or 1 with TRUE |
| `_DELETE_PROP_SET` | `entityCleanup` | `p1` | TRUE first runs `+0xF96B70` on every entity of the set; STOP_ENTITY_FIRE and RESURRECT_PED reach it too |
| `_DELETE_SCENARIO_POINT` | `scenarioPoint:Entity*` | `scenarioPoint` | the scenario point's 16 bytes, read (`+0x44872C0`) |
| `DISABLE_AMBIENT_ROAD_POPULATION` | `roadOption` | `unk` | kept beside the calling script's id (`+0x451A520`) |
| `_EMIT_FISHING_EVENT` | `itemName:Hash` | `i0` | the event writes it under the game's own field name ItemName (`+0x1CB3B90`) |
|  | `contents` | `any1` | a script array of up to 10 numbers (`+0x44F6EA0`, `+0x1F93100`) |
|  | `groupNumber` | `i2` | the event's field GroupNb |
|  | `groupLast` | `b3` | the event's field GroupLast |
| `_EMIT_GAME_FLOW_EVENT` | `actionSubtype:Hash` | `i0` | the event's own field name is AxnSubType (`+0x4E3090`) |
|  | `actionState` | `i1` | AxnSt: -1 for none, else above 0 or not (`+0x44F6D10`) |
|  | `data1` | `i2` | the event's field Data1; -1 for none |
|  | `data2` | `i3` | the event's field Data2; -1 for none |
| `_EMIT_INVENTORY_FLOW_EVENT` | `actionSubtype:Hash` | `i0` | as in _EMIT_GAME_FLOW_EVENT |
|  | `actionState` | `i1` | as in _EMIT_GAME_FLOW_EVENT |
|  | `data1` | `i2` | as in _EMIT_GAME_FLOW_EVENT |
|  | `data2` | `i3` | as in _EMIT_GAME_FLOW_EVENT |
| `_EMIT_MISSION_FLOW_EVENT` | `actionSubtype:Hash` | `i0` | as in _EMIT_GAME_FLOW_EVENT |
|  | `actionState` | `i1` | as in _EMIT_GAME_FLOW_EVENT |
|  | `data1` | `i2` | as in _EMIT_GAME_FLOW_EVENT |
|  | `data2` | `i3` | as in _EMIT_GAME_FLOW_EVENT |
| `_EMIT_PROGRESS_FLOW_EVENT` | `actionSubtype:Hash` | `i0` | as in _EMIT_GAME_FLOW_EVENT |
|  | `actionState` | `i1` | as in _EMIT_GAME_FLOW_EVENT |
|  | `data1` | `i2` | as in _EMIT_GAME_FLOW_EVENT |
|  | `data2` | `i3` | as in _EMIT_GAME_FLOW_EVENT |
| `_EMIT_WORLD_FLOW_EVENT` | `actionSubtype:Hash` | `i0` | as in _EMIT_GAME_FLOW_EVENT |
|  | `actionState` | `i1` | as in _EMIT_GAME_FLOW_EVENT |
|  | `data1` | `i2` | as in _EMIT_GAME_FLOW_EVENT |
|  | `data2` | `i3` | as in _EMIT_GAME_FLOW_EVENT |
| `_EVALUATE_NODE_TRANSFORMS` | `nodes` | `any0` | a script array of 0x1C and more bytes an item (`+0x3ED6FF0`) |
|  | `outTransforms` | `any1` | a script array indexed by each node's own number |
|  | `context` | `any2` | a script object with the skeleton at `+0x50` |
|  | `weight` | `f3` | 1.0 for the whole pose, less for a share of it |
| `_EVENT_CHECK_PED_TRACKED_EVENTS_FROM_PED` | `eventTypes:Hash64` | `any2` | a 64-bit mask, each bit tested against the event types (`+0x3C32D00`) |
|  | `outEventTypes` | `ref3` | gets the bits that matched, 8 bytes |
|  | `checkOption` | `b4` | given to the shared check (`+0x1517720`) |
| `_EVENT_CHECK_PED_TRACKED_EVENT_FROM_PED` | `checkOption` | `b3` | given to the shared check (`+0x1517720`) |
| `_EVENT_GET_SOURCE_ENTITY_FROM_EVENT` | `half` | `p2` | picks one of the tracker's two halves (`+0x271A280`) |
| `_EVENT_GET_TIME_SINCE_EVENT` | `half` | `p2` | picks one of the tracker's two halves (`+0x271A260`) |
| `_EVENT_HAS_PED_TRACKED_EVENT_WITHIN_TIME` | `half` | `i3` | picks one of the tracker's two halves (`+0x271A260`) |
| `_EVENT_SET_PED_BLOCKED_RESPONSES` | `responses:Hash64` | `responses` | 51 bits by value, kept inverted (`+0x3C32A00`); the scripts pass masks such as 0x82001001 |
| `_FIND_AMBIENT_SPAWN_GROUP_AT_COORDS` | `ignoreHeight` | `b1` | TRUE takes the group's own height for the position's (`+0x5206B00`) |
| `_FIND_CLOSEST_AMBIENT_SPAWN_GROUP` | `onlyFlagged` | `b2` | TRUE wants bit 8 of the group's `+0xBC` (`+0x1DE9010`) |
| `_FIRE_GAME_EVENT_WITH_PARAMS` | `progressType:Hash` | `i0` | the event writes it as GameProgType (`+0x1CB3B90`) |
|  | `itemName:Hash` | `i4` | the event's field ItemName |
|  | `contents` | `any5` | a script array of up to 10 numbers |
|  | `groupNumber` | `i6` | the event's field GroupNb (`+0x44F6650`) |
|  | `groupLast` | `b8` | the event's field GroupLast |
|  | `collectableTotal` | `i10` | the event's field CollNbTot |
| `_FORCE_POPULATION_REFRESH` | `flags` | `i0` | bit 0 is tested (`+0x1DB7310`) |
| `_FORCE_POPULATION_REFRESH_AT_COORDS` | `flags` | `i1` | as in _FORCE_POPULATION_REFRESH |
| `_FORCE_POPULATION_REFRESH_AT_COORDS_TASK` | `flags` | `i1` | only the lowest two bits are kept (`+0x4AB5D70`) |
| `_FORCE_POPULATION_REFRESH_TASK` | `flags` | `i0` | as in _FORCE_POPULATION_REFRESH_AT_COORDS_TASK |
| `_GET_ENTITIES_FROM_PROP_SET` | `includeSubsets` | `p3` | TRUE also takes the entities of the sets inside it (`+0x2C06FC0`) |
|  | `onlySubsets` | `p4` | only counts without p3's TRUE (`+0x4518940`) |
| `_GET_IS_ROOM_IN_PED_POOLS` | `pedCount` | `i0` | taken from what is free in the pool (`+0x8AC850`) |
|  | `extraCount` | `i1` | not 0: a second number of places wanted |
| `_GET_TRANSPORT_ACCESS_FOR_SEAT` | `outSeatFlag15` | `any2` | bit 15 of the seat's flags (`+0x1FDAEF0`) |
|  | `outSeatFlag16` | `any3` | bit 16 of the seat's flags |
| `IS_PED_ENTERING_TRANSPORT` | `checkEntryState` | `p2` | TRUE answers FALSE unless one of the states at `+0x4E0` and `+0x4E4` passes `+0x4E2E850` |
| `_MARK_TEXTURE_DICTS_AS_NO_LONGER_NEEDED` | `textureDict:Hash64` | `textureDict` | hashed whole and compared as the key of a table (`+0x44F3010`) |
| `REMOVE_ALL_SHOCKING_EVENTS` | `onlyOneKind` | `p0` | TRUE keeps the events for which `+0x4FC30B0` is false (`+0x26B8670`) |
| `REMOVE_ALL_SHOCKING_EVENTS_OF_TYPE` | `onlyOneKind` | `p1` | as in REMOVE_ALL_SHOCKING_EVENTS (`+0x3C29FF0`) |
| `_SET_PED_SHOULD_IGNORE_AVOIDANCE_VOLUMES` | `mode` | `p1` | 0, 1 or 2, more does nothing (`+0x4511A80`) |
| `_SET_PED_USE_TRANSPORT_SEAT_PREFERENCE` | `flags` | `p3` | 0 for none; bit 2 is set by the native itself (`+0x5E8FA00`) |
| `TASK_ENTER_COVER` | `float48` | `f48` | the block's word at `+0x48` |
| `TASK_FOLLOW_WAYPOINT_RECORDING_ADVANCED` | `unused58:int` | `unused58` | no function reads the cell |
| `TASK_LEAD_AND_CONVERSE` | `unused58:int` | `unused58` | no function reads the cell |
|  | `unused78:int` | `unused78` | no function reads the cell |
| `_TASK_LEAD_PED` | `unused08:int` | `unused08` | no function reads the cell |
|  | `unused58:int` | `unused58` | no function reads the cell |
|  | `unused78:int` | `unused78` | no function reads the cell |
| `_TASK_LEAD_PED_WITH_SPEED` | `unused08:int` | `unused08` | no function reads the cell |
|  | `unused58:int` | `unused58` | no function reads the cell |
|  | `unused78:int` | `unused78` | no function reads the cell |
| `TASK_SWAP_FISHING_BAIT` | `baitKey:Hash64` | `callback` | compared with the key of the bait on the line (`+0x2555040`) |
| `_UPDATE_TASK_LEAD_AND_CONVERSE_DATA` | `unused08:int` | `unused08` | no function reads the cell |
|  | `unused58:int` | `unused58` | no function reads the cell |
|  | `unused78:int` | `unused78` | no function reads the cell |

## Parameters that stay `Any` or `Any*`

The parameters whose type stays general, and what they hold.

**Refused natives.** They take a script's own array, a list the game fills or a callback object, and a resource has none; the parameter is named, and no layout was worked out for a native nobody can call.

`_ANIMSCRIPT_APPLY_ENTITY_ANIM_PARAM.target`, `_ANIMSCRIPT_APPLY_ENTITY_ANIM_PARAM.context`, `_ANIMSCRIPT_SET_HEADING_LIMITS.context`, `_ANIMSCRIPT_SET_PITCH_LIMITS.context`, `_ANIMSCRIPT_SET_ROLL_LIMITS.context`, `_ANIMSCRIPT_SET_TWIST_LIMITS.context`, `_ANIMSCRIPT_SET_VECTOR2_PARAMS.context`, `_ANIMSCRIPT_SET_VECTOR2_PARAMS.params`, `_ANIMSCRIPT_SET_VECTOR_PARAMS.context`, `_ANIMSCRIPT_SET_VECTOR_PARAMS.params`, `_EVALUATE_NODE_TRANSFORMS.nodes`, `_EVALUATE_NODE_TRANSFORMS.outTransforms`, `_EVALUATE_NODE_TRANSFORMS.context`, `_TALLY_GET_COLLECTABLES_IN_GROUP.outCollectables`, `_ADD_LISTENER_TO_PED_BLACKBOARD_KEY.callback`, `_ARE_PED_MELEE_ACTION_DISABLE_FLAGS_SET.flags`, `_ARE_PED_TARGET_ACTION_DISABLE_FLAGS_SET.flags`, `_CLEAR_PED_MELEE_ACTION_DISABLE_FLAGS.flags`, `_CLEAR_PED_TARGET_ACTION_DISABLE_MULTIPLE_FLAGS.flags`, `_REGISTER_ON_ANY_DOOR_EVENT.callback`, `_REGISTER_ON_DOOR_ENTITY_CHANGED.callback`, `_REGISTER_ON_DOOR_EVENT.callback`, `_REGISTER_ON_DOOR_FLAG_CHANGED.callback`, `_REGISTER_ON_DOOR_OPEN_RATIO_CHANGED.callback`, `_REQUEST_PED_ATTACH_SLOT_PROPS_VISIBILITY.slots`, `_RESET_ATTACH_SLOT_PROPS_VISIBILITY.slots`, `_SET_PED_MELEE_ACTION_DISABLE_MASK.mask`, `_SET_PED_TARGET_ACTION_DISABLE_MASK.mask`, `_ENABLE_PED_CONVERSE_ALLOWED_AREAS.areas`, `_ENABLE_PED_CONVERSE_ALLOWED_VOLUMES.volumes`, `_ENABLE_PED_CONVERSE_BLOCKED_AREAS.areas`, `_ENABLE_PED_CONVERSE_BLOCKED_VOLUMES.volumes`, `_GET_RADAR_BLIPS_BY_CATEGORY.outCategory0`, `_GET_RADAR_BLIPS_BY_CATEGORY.outCategory1`, `_GET_RADAR_BLIPS_BY_CATEGORY.outCategory2`, `_GET_RADAR_BLIPS_BY_CATEGORY.outCategory3`, `_GET_RADAR_BLIPS_BY_CATEGORY.outCategory4`, `_GET_RADAR_BLIPS_BY_CATEGORY.outCategory5`, `_GET_RADAR_BLIPS_BY_CATEGORY.outCategory6`, `_GET_RADAR_BLIPS_BY_CATEGORY.outCategory12`, `_SET_EFFECTS_PREVIEW_FOR_ITEMS.items`, `_BAKE_VEHICLE_SETUP_FROM_DATA.items`, `_DOES_VEHICLE_HAVE_ALL_TAGS.tags`, `_DOES_VEHICLE_HAVE_ANY_TAG.tags`, `_DOES_VEHICLE_MODEL_HAVE_ALL_TAGS.tags`, `_DOES_VEHICLE_MODEL_HAVE_ANY_TAG.tags`, `_GET_ALL_STORED_VEHICLE_STATES.outStates`, `_GET_ALL_VEHICLE_MODEL_TAGS.outTags`, `_GET_ALL_VEHICLE_PARTS_IN_GROUP.outParts`, `_GET_ALL_VEHICLE_TAGS.outTags`, `_GET_INVENTORY_ITEMS_OF_VEHICLE.outItems`, `_GET_MOD_ITEMS_FOR_SLOT.excludedItems`, `_GET_MOD_ITEMS_FOR_SLOT.outItems`, `_GET_MOD_ITEMS_IN_SLOT_ON_VEHICLE.outItems`, `_GET_MOD_ITEMS_ON_VEHICLE.outItems`, `_GET_MOD_KIT_ITEMS.outItems`, `_GET_MOD_SLOTS_FOR_VEHICLE.outSlots`, `_GET_POSSIBLE_PRESETS_FOR_VEHICLE.outPresets`, `_GET_POSSIBLE_PRESETS_FOR_VEHICLE_ITEM.filters`, `_GET_POSSIBLE_PRESETS_FOR_VEHICLE_ITEM.outPresets`, `_GET_SHOP_TYPES_FOR_MOD_ITEM.outShopTypes`, `_GET_SHOP_TYPES_FOR_VEHICLE_ITEM.outShopTypes`, `_GET_SHOP_VEHICLE_PRESETS.outPresets`, `_GET_VEHICLE_CHILD_MOD_ITEMS.outItems`, `_GET_VEHICLE_MODEL_SLOT_ITEMS.outItems`, `_SET_ACTIVITY_CALLBACK.callback`, `_SET_INSTANCE_CALLBACK.callback`, `_GET_AMMO_TYPES_FOR_WEAPON_ITEM.outAmmoTypes`, `_GET_AMMO_TYPES_FOR_WEAPON_TYPE.outAmmoTypes`, `_GET_AVAILABLE_VEHICLE_WEAPONS_FOR_PED.outWeapons`, `_GET_MAX_AMMO_IN_CLIP_FOR_ITEM.outAmmo`, `_GET_MAX_AMMO_IN_CLIP_WITH_COMPONENTS.components`, `_GET_MODIFICATIONS_OF_WEAPON_ITEM.outModifications`, `_GET_MODIFIER_KEYS_OF_OBJECT.outKeys`, `_GET_PREDEFINED_WEAPON_AMMO_ITEMS.outItems`, `_REMOVE_WEAPON_OBJECT_COMPONENTS.components`, `_SET_ENTITY_WEAPON_STORAGE.storage`.

**Script arrays.** The items are behind the first 8 bytes and their count at 8 (the filling natives make the items anew). `Any*` says a buffer; there is no list type in the table.

`_EMIT_FISHING_EVENT.contents`, `_FIRE_GAME_EVENT_WITH_PARAMS.contents`, `GET_PED_NEARBY_PEDS.sizeAndPeds`, `GET_PED_NEARBY_VEHICLES.sizeAndVehs`, `_CREATE_PED_POPULATION_SET.tags`, `_CREATE_PED_VARIANT.tags`, `_CREATE_PED_WITH_FLAGS.tags`, `_DOES_VARIATION_FILTER_MATCH_PED.filter`, `_GET_CHARACTER_BUDDIES.outBuddies`, `_SET_ATTENTION_TARGETS_FOR_PED.targets`, `GET_SCENARIO_POINTS_IN_AREA.scenariosInRadius`, `_FIND_SCENARIO_POINTS_IN_SCRIPT_AREA.outPoints`, `_FIND_SCENARIO_POINTS_IN_VOLUME.outPoints`, `_GET_SCENARIO_POINT_ARRAY_FROM_ENTITY.outScenarioPoints`, `_SELECT_ANIM_ITEM.excludedItems`, `_SYNC_TAKE_PED_SCENARIO_SEARCH_RESULTS.outResults`, `VI_CREATE_VEHICLE_ASYNC.hashList`, `_GET_DEPENDENT_PARTS_FOR_VEHICLE_MOD_ITEM.outSecondParts`, `_GET_DEPENDENT_PARTS_FOR_VEHICLE_MOD_ITEM.outFirstParts`, `_GET_MOD_ITEM_LINKED_ITEMS.outItems`, `_GET_VEHICLE_ACTIONS.outActions`, `_ADD_WEAPON_OBJECT_COMPONENTS.components`, `_GET_DEFAULT_AMMO_LIST_FOR_INVENTORY_ITEM.outAmmo`, `_GET_DEFAULT_AMMO_LIST_FOR_WEAPON_OBJECT.outAmmo`, `_GET_WEAPON_LINKED_ITEMS.outItems`.

**Listeners.** The game's script blackboard and a callback object of the game's own scripts; what they hold was not read further than their first fields.

`_CREATE_BLACKBOARD_BOOL_LISTENER.blackboard`, `_CREATE_BLACKBOARD_BOOL_LISTENER.callback`, `_CREATE_BLACKBOARD_FLOAT_LISTENER.blackboard`, `_CREATE_BLACKBOARD_FLOAT_LISTENER.callback`, `_CREATE_BLACKBOARD_QUATERNION_LISTENER.blackboard`, `_CREATE_BLACKBOARD_QUATERNION_LISTENER.callback`, `_CREATE_BLACKBOARD_VECTOR2_LISTENER.blackboard`, `_CREATE_BLACKBOARD_VECTOR2_LISTENER.callback`, `_CREATE_BLACKBOARD_VECTOR_LISTENER.blackboard`, `_CREATE_BLACKBOARD_VECTOR_LISTENER.callback`, `_CREATE_PROPERTY_LISTENER.callback`, `_REGISTER_PED_EVENT_CALLBACK.callback`.

**Animation script context.** The game hands its animation scripts this object; the handlers follow its first 8 bytes to the entity.

`_ANIMSCRIPT_GET_PED_BREATH_PHASE.context`, `_ANIMSCRIPT_GET_SUSPENSION_COMPRESSION.context`, `_ANIMSCRIPT_GET_TARGET_MOVE_BLEND_RATIO.context`, `_ANIMSCRIPT_GET_VEHICLE_WHEEL_RADIUS.context`, `_ANIMSCRIPT_IS_PED_IN_ANY_VEHICLE.context`, `_ANIMSCRIPT_IS_PED_MALE.context`.

**Tokens.** Cancel tokens, a task's context, action callbacks and an override handle: 64 bits handed on or kept whole. 0 is none; what a value other than 0 belongs to was not found, so they stay `Any`.

`VI_CREATE_PED_ASYNC.cancelToken`, `_CLONE_PED_ALT_ASYNC.cancelToken`, `_CLONE_PED_ASYNC.cancelToken`, `_CREATE_PED_OUTFIT.cancelToken`, `_CREATE_PED_POPULATION_SET.cancelToken`, `_CREATE_PED_VARIANT.cancelToken`, `_CREATE_PED_WITH_FLAGS.cancelToken`, `_FORCE_POPULATION_REFRESH_AT_COORDS_TASK.cancelToken`, `_FORCE_POPULATION_REFRESH_TASK.cancelToken`, `_SET_PED_ITEM_INTERACTION_OVERRIDE.overrideHandle`, `VI_CREATE_VEHICLE_ASYNC.cancelToken`, `_CREATE_TRAIN_ASYNC.cancelToken`, `_GET_RESULT_OF_VEHICLE_QUERY_ASYNC.cancelToken`, `_SELECT_WORLD_EVENT_ASYNC.cancelToken`, `_SET_VEHICLE_ACTION_CALLBACKS.actionA`, `_SET_VEHICLE_ACTION_CALLBACKS.actionB`, `_SET_VEHICLE_ACTION_CALLBACKS.actionC`, `GIVE_LOADOUT_TO_PED.cancelToken`, `VI_CREATE_WORLD_ITEM_ASYNC.cancelToken`, `VI_GIVE_ITEM_TO_PED_ASYNC.taskContext`.

**Blocks.** A struct of the native's own, passed as a buffer. The extent is what the handler and the functions it calls were seen to touch; the meaning of the fields is known only where `structs.toml` names them.

| Native | Parameter | Extent |
|---|---|---|
| `TASK_ENTER_TRANSPORT` | `args` | 0x98 bytes seen read |
| `TASK_EXIT_TRANSPORT` | `args` | 0xB0 bytes seen read |
| `_COLLECTABLE_CATEGORY_GET_DATA_ANY` | `outData` | 0x8 bytes seen written |
| `_COLLECTABLE_GET_DATA_ANY` | `outData` | 0x8 bytes seen written |
| `_CREATE_SHOCKING_EVENT` | `args` | `in98` in `layouts.tsv` |
| `_EVENT_CHECK_PED_TRACKED_EVENTS_FROM_PED` | `outEventTypes` | 0x8 bytes seen read and written |
| `_ADD_BUDDY_AREA` | `area` | 0x30 bytes seen read |
| `_GET_COMBAT_GROUP_DEFINITION` | `outDefinition` | 0x7E bytes seen read and written |
| `_GET_SPORTS_PED_DATA` | `outData` | `at8` in `layouts.tsv` |
| `_POPULATION_PLACE_PERSCHAR_AT_COORDS_FACING` | `args` | `in20` in `layouts.tsv` |
| `_QUERY_PED_ATTACHED_IN_LEFT_HAND` | `outInfo` | 0x28 bytes seen written |
| `_QUERY_PED_ATTACHED_IN_RIGHT_HAND` | `outInfo` | 0x28 bytes seen written |
| `_QUERY_PED_ITEM_INTERACTION` | `outData` | 0x48 bytes seen written |
| `_REQUEST_RAGDOLL_FOR_PED` | `args` | 0xC bytes seen read |
| `CAN_START_ITEM_INTERACTION` | `args` | `in48` in `layouts.tsv` |
| `PLAY_ENTITY_SCRIPTED_ANIM` | `args` | `in90` in `layouts.tsv` |
| `TASK_CONFRONT` | `args` | `in28,ptr18` in `layouts.tsv` |
| `TASK_ENTER_ANIM_SCENE` | `animScene` | 0x3C bytes seen read |
| `TASK_FOLLOW_NAV_MESH_TO_COORD` | `args` | `at8,in78,ptr70` in `layouts.tsv` |
| `TASK_GRAPPLE` | `settings` | `in48` in `layouts.tsv` |
| `TASK_MELEE` | `settings` | `in48` in `layouts.tsv` |
| `TASK_PUT_PED_DIRECTLY_INTO_GRAPPLE` | `settings` | `in48` in `layouts.tsv` |
| `TASK_PUT_PED_DIRECTLY_INTO_MELEE` | `args` | `in48` in `layouts.tsv` |
| `TASK_SHOOT_WITH_WEAPON` | `args` | `in68` in `layouts.tsv` |
| `_FIND_CLOSEST_POINT_ON_ROAD` | `args` | `in58` in `layouts.tsv` |
| `_FIND_CLOSEST_VEHICLE_NODE` | `args` | `in50,ptr40` in `layouts.tsv` |
| `_GET_ITEM_INTERACTION_TARGET_DATA` | `outData` | 0x40 bytes seen written |
| `_START_ITEM_INTERACTION` | `args` | `in60,ptr48` in `layouts.tsv` |
| `_TASK_CHECK_ITEM_INTERACTION_STATE` | `conditions` | `in14` in `layouts.tsv` |
| `_TASK_DROP_ENTITY` | `args` | `in80,ptr28,ptr30,ptr38` in `layouts.tsv` |
| `_TASK_ENTER_NEAREST_VEHICLE` | `pedAndVehicle` | `in20` in `layouts.tsv` |
| `_TASK_ENTITY_INTERACTION` | `args` | `in60` in `layouts.tsv` |
| `_TASK_HANDOVER` | `args` | `in60` in `layouts.tsv` |
| `_TASK_LEAD_PED_WITH_SPEED` | `speedSettings` | `in14` in `layouts.tsv` |
| `_TASK_VEHICLE_DOOR_INTERACT` | `args` | `in60` in `layouts.tsv` |
| `_TASK_VEHICLE_ENTRY_INTERACT` | `args` | `in60` in `layouts.tsv` |
| `_TASK_VEHICLE_STORAGE_INTERACTION` | `args` | `in60` in `layouts.tsv` |
| `_TASK_VEHICLE_TRANSFER_INVENTORY_ITEM` | `args` | `in60` in `layouts.tsv` |
| `_TASK_WANDER_WITH_SPEED` | `speedSettings` | `in14` in `layouts.tsv` |
| `_UPDATE_PED_TASK_TRAVEL_SPEED` | `speedSettings` | `in14` in `layouts.tsv` |
| `_GET_VEHICLE_MAKE_TEXT_INFO_FROM_MODEL` | `outMakeText` | 0x8 bytes seen written |
| `_PICK_VEHICLE_MODEL_FROM_POPULATION_SET` | `outModelKey` | 0x8 bytes seen written |
| `_RECORD_VEHICLE_DAMAGE_EVENT` | `damageInfo` | 0x58 bytes seen read |
| `_SET_SPORTS_PED_DATA` | `data` | `at8,in68` in `layouts.tsv` |
| `_SET_VEHICLE_PART_PARAMETER` | `value` | 0xC bytes seen read |

## Second pass: what the kept values are for

Parameters whose name only said where a value is kept (`Was`), named by the functions that read the field. Read in the code; nothing here was tried in the game.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `ADD_VEHICLE_STUCK_CHECK_WITH_WARP` | `minDistance` | `checkValue24` | each check, moving less than this since the last one marks the vehicle as stuck (`+0x535BDB0`); the scripts pass 0.2 to 5 |
|  | `checkInterval` | `checkValue28` | milliseconds between two checks (`+0x535BDB0`); the scripts pass 10 to 10000 |
|  | `warpWhenStuck` | `checkFlag1` | TRUE warps a vehicle that is stuck and off the screen (`+0x535BDB0`) |
|  | `warpWhenOnRoof` | `checkFlag2` | TRUE also warps one whose upward axis fails the roof test (`+0x3FFE90`) |
|  | `warpWhenInWater` | `checkFlag3` | TRUE also warps one whose buoyancy says it is in water (`+0x4DD1230`) |
| `_DISABLE_WEAPON_SELECTION_FOR_PED` | `allowedKinds` | `reason` | ten bits, each a kind of weapon that can still be selected (`+0x4AB6250`, `+0x5777F0`); 0 allows none |
|  | `equipNow` | `toggle` | the same switch as SET_CURRENT_PED_WEAPON's (0 or 2 in the request, `+0x4AB6100`); it disables with either |
| `_ENABLE_WEAPON_SELECTION_FOR_PED` | `equipNow` | `toggle` | the same switch as SET_CURRENT_PED_WEAPON's; it enables with either (`+0x4AB6100`) |
| `GET_BEST_PED_SHORTARM_GUID` | `includeEmpty` | `weaponOption1` | the same byte of the search as in _GET_BEST_PED_WEAPON_IN_GROUP (`+0x4AB4300`) |
| `GET_BEST_PED_WEAPON` | `includeEmpty` | `weaponOption1` | the same byte of the search as in _GET_BEST_PED_WEAPON_IN_GROUP (`+0x5E8C190`, `+0xA48530`) |
| `_GET_BEST_PED_WEAPON_IN_GROUP` | `includeEmpty` | `searchOption` | TRUE also takes a weapon that has no ammunition left (`+0xA48530`, `+0x531750`) |
| `_GET_BEST_PED_WEAPON_IN_INVENTORY` | `includeEmpty` | `weaponOption1` | the same byte of the search as in _GET_BEST_PED_WEAPON_IN_GROUP (`+0x4AB40F0`) |
| `_GET_BEST_PED_WEAPON_IN_INVENTORY_BY_GROUP` | `includeEmpty` | `searchOption` | as in _GET_BEST_PED_WEAPON_IN_GROUP |
| `_GET_BEST_ROUTE_TO_COORD_EXISTS` | `heading` | `routeValue` | radians: its sine and cosine give the search a direction (`+0x2C736C0`) |
| `_GET_PREFERRED_PED_WEAPON_GUID_IN_GROUP` | `includeEmpty` | `searchOption` | as in _GET_BEST_PED_WEAPON_IN_GROUP (`+0x4AADE80`) |
| `_GET_WIELDED_PED_WEAPON` | `includeEmpty` | `searchOption` | as in _GET_BEST_PED_WEAPON_IN_GROUP (`+0x4AA9850`) |
| `REGISTER_HATED_TARGETS_AROUND_PED` | `updateKnowledge` | `registerFlag` | TRUE also gives the ped's memory of others each target, as _UPDATE_ENTITY_KNOWLEDGE_FOR_PED does (`+0x1289CA0`) |
| `REGISTER_HATED_TARGETS_IN_AREA` | `updateKnowledge` | `registerFlag` | as in REGISTER_HATED_TARGETS_AROUND_PED |
| `SET_CURRENT_PED_WEAPON` | `selectOnly` | `equipFlag1` | TRUE only makes it the weapon selected for the attach point, FALSE equips it (`+0x4AA2E50`, `+0x1A41F10`) |
|  | `force` | `equipFlag2` | TRUE leaves out the test that the ped can take it now (`+0x1F89460`) |
| `SET_CURRENT_PED_WEAPON_BY_GUID` | `selectOnly` | `equipFlag1` | as in SET_CURRENT_PED_WEAPON (`+0x4AA2F10`) |
|  | `force` | `equipFlag2` | as in SET_CURRENT_PED_WEAPON |
| `_START_FOLLOW_VEHICLE_OFFSET` | `forwardOffset` | `followValue4` | along the target's forward axis (`+0x49FD260`, `+0x25C` of the task) |
|  | `sideOffset` | `followValue8` | along its other level axis; the scripts pass 7.5 or -7.5 by the side |
|  | `farDistance` | `followValueC` | distance from the place to keep at which the two far strengths hold in full (`+0x264`) |
|  | `nearDistance` | `followValue10` | distance at which the two near strengths hold; between them it blends (`+0x268`) |
|  | `positionStrengthFar` | `followValue14` | first blended pair, at farDistance (`+0x26C`) |
|  | `positionStrengthNear` | `followValue18` | first blended pair, at nearDistance (`+0x270`) |
|  | `headingStrengthFar` | `followValue1C` | second blended pair, at farDistance (`+0x274`); used for the turn to 20 m ahead of the target |
|  | `headingStrengthNear` | `followValue20` | second blended pair, at nearDistance (`+0x278`) |
|  | `applyBrake` | `followFlag2A` | TRUE lets the task set the brake, with SET_VEHICLE_BRAKE's function (`+0x49FD260`, `+0x5299B70`) |
| `TASK_LEAD_AND_CONVERSE` | `maxDistance` | `leadSetting0` | as in _UPDATE_TASK_LEAD_AND_CONVERSE_SPEEDS |
|  | `angleDistance` | `leadSetting1` | as in _UPDATE_TASK_LEAD_AND_CONVERSE_SPEEDS |
|  | `moveBlendRatio` | `leadSetting4` | as in _UPDATE_TASK_LEAD_AND_CONVERSE_SPEEDS |
| `TASK_TURN_PED_TO_FACE_ENTITY` | `angleTolerance` | `taskValue174` | radians, wrapped and held to a half turn (`+0x14E6520`); the other turn tasks set 0.52 there (`+0x1799430`), the scripts pass 0.01 to 0.63, below 0 leaves it out |
| `TASK_VEHICLE_DRIVE_STRAIGHT_TO_POINT` | `ordinaryPriority` | `giveTaskFlag3` | TRUE gives the event that hands the ped its task the priority 0x194 whatever the task is; FALSE a higher one for some tasks (`+0x1391AA0`, `+0x1391B60`) |
| `TASK_VEHICLE_DRIVE_TO_DESTINATION` | `ordinaryPriority` | `giveTaskFlag3` | as in TASK_VEHICLE_DRIVE_STRAIGHT_TO_POINT |
| `TASK_VEHICLE_DRIVE_WANDER` | `ordinaryPriority` | `giveTaskFlag3` | as in TASK_VEHICLE_DRIVE_STRAIGHT_TO_POINT |
| `TASK_VEHICLE_FOLLOW` | `ordinaryPriority` | `giveTaskFlag3` | as in TASK_VEHICLE_DRIVE_STRAIGHT_TO_POINT |
| `TASK_VEHICLE_FOLLOW_WAYPOINT_RECORDING` | `reverse` | `playbackFlag510` | TRUE runs from the last point to the first: the next index goes down and the end is point 0 (`+0x647330`) |
|  | `pointsAhead` | `playbackValue670` | so many points past the present one are looked over for things near them (`+0x648920`); the scripts pass 30 |
| `_TASK_VEHICLE_FOLLOW_WAYPOINT_RECORDING_2` | `reverse` | `playbackFlag510` | as in TASK_VEHICLE_FOLLOW_WAYPOINT_RECORDING |
|  | `pointsAhead` | `playbackValue670` | as in TASK_VEHICLE_FOLLOW_WAYPOINT_RECORDING |
| `_TASK_VEHICLE_POSITION_AT_OFFSET` | `direction` | `taskValue26C` | 0 takes the nearer way, 2 always the one, another the other (`+0x57F0540`) |
| `_UPDATE_TASK_LEAD_AND_CONVERSE_SPEEDS` | `maxDistance` | `leadSetting0` | up to this far apart the two still count as together (`+0x4B74170`, `+0x4B73100`); below 0 takes the mode's own |
|  | `angleDistance` | `leadSetting1` | below this distance a direction within `angle` counts as together too (`+0x4B74170`); below 0 takes the mode's own |
|  | `moveBlendRatio` | `leadSetting4` | how fast the leader goes; 2 and more as running (`+0x4B73200`); the scripts pass 0.7 to 3 |

## Names taken back or corrected

Every name that rested on a called function was read again: what that function does, and which other natives call it. The corrected rows stand in their sections above; this one had its name from before.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `GET_CLOSEST_PED` | `anyTask` | `pedType` | TRUE takes a ped whatever task it runs, FALSE one with its default task (`+0x4BEBA70`) |

## Streaming, map, paths, physics and volumes

Six namespaces taken over from the world lane. What each handler does with the cell, read in the code; nothing here was tried in the game.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_ADD_NAVMESH_BLOCKING_AREA` | `flags` | `i1` | bits 0, 1, 2, 4, 11 and 13 and more are taken apart; without any of 0x20017 the lowest three are set (`+0x4BEF8A0`) |
| `ADD_NAVMESH_BLOCKING_OBJECT` | `size` | `vec1` | kept beside the position (`+0x5B50A80`); the scripts pass a volume's scale |
|  | `heading` | `p6` | kept beside them; the scripts pass GET_ENTITY_HEADING's answer |
| `_ADD_PROP_TO_MINIMAP` | `propValue18` | `i3` | kept at `+0x18` of the prop and handed on with its sign turned (`+0x1B628E0`) |
|  | `propValue` | `p4` | handed to the same worker |
| `_ATTACH_BLIP_TO_LOCATION` | `location:Hash` | `i0` | the key the location is found by (`+0x2823AC0`) |
|  | `blip` | `i1` | put into the location's list of blips once; 0 does nothing (`+0x451BEB0`) |
| `BLIP_ADD_FOR_ENTITY` | `blipKey:Hash` | `hash2` | the blip's key among the entity's own blips (`+0xC1B710`) |
|  | `blipValue10` | `i3` | kept at `+0x10` of the entity's blip entry (`+0x29E97C0`) |
|  | `blipVector20` | `vec4` | kept at `+0x20` of the same (`+0x29E97C0`) |
|  | `flashing` | `b5` | the field _BLIP_OVERRIDE_FLASHING writes (`+0xA8` of the entry) |
| `_BLIP_ADD_FOR_MAP_AREA` | `areaFlag28` | `b2` | kept at `+0x28` of the blip's area (`+0x5BB8EF0`) |
|  | `blipFlag18` | `b3` | kept at `+0x18` of the request (`+0x5BB8B70`) |
| `_BLIP_ADD_FOR_MAP_AREA_AT_COORDS` | `areaFlag28` | `b3` | as in _BLIP_ADD_FOR_MAP_AREA |
|  | `blipFlag18` | `b4` | as in _BLIP_ADD_FOR_MAP_AREA |
| `BLIP_ADD_FOR_RADIUS` | `blipFlag18` | `b3` | kept at `+0x18` of the request (`+0x44F8C50`) |
| `_BLIP_ADD_FOR_VOLUME` | `blipFlag18` | `b2` | kept at `+0x18` of the request (`+0x1D54B90`) |
| `_BLIP_OVERRIDE_FLASHING` | `override` | `b1` | FALSE takes the override away (`+0x44F8A30`) |
|  | `flashing` | `b2` | the value it gets instead (`+0xA8` of the blip's entry) |
| `_BLIP_OVERRIDE_POSITION` | `override` | `b1` | FALSE takes the override away (`+0x29E9BF0`) |
| `_BLIP_SET_ATTACHED_ENTITY` | `blipKey:Hash` | `i2` | the blip's key among the entity's own blips, as BLIP_ADD_FOR_ENTITY's (`+0x29E99E0`, `+0xC1B710`) |
|  | `blipValue10` | `i3` | kept at `+0x10` of the entity's blip entry, as in BLIP_ADD_FOR_ENTITY |
|  | `flashing` | `b4` | the field _BLIP_OVERRIDE_FLASHING writes (`+0xA8` of the entry) |
| `BREAK_ENTITY_GLASS` | `breakValue` | `p1` | handed to `+0x390D650` beside the position; the scripts pass 30 |
|  | `direction` | `vec3` | the scripts pass the entity's forward vector; handed on as a vector (`+0x4BAC770`) |
|  | `breakType` | `p9` | below a count the game loaded, else nothing (`+0x4BAC770`) |
|  | `onlySetGlobal` | `p10` | TRUE sets one global number and breaks nothing (`+0x451A100`) |
| `_CLAIM_FORCED_EVENT_PROP` | `forcedEvent` | `i1` | the key the forced event is looked up by (`+0x2DFB680`) |
|  | `secondEntity` | `entity2` | 16 bytes handed on with the first entity (`+0x4487E60`); what they are for was not found |
|  | `claimValue30` | `i3` | kept at `+0x30` of the claim (`+0x4487E60`) |
| `_CLEAR_ACTIVE_WAYPOINTS` | `waypointList` | `i0` | 0 or 1: which of the two lists of waypoints is emptied (`+0x451BC10`) |
| `_CLEAR_GENERATED_POPULATION_IN_SCRIPT_AREA` | `entryFlagA9` | `b1` | kept at `+0xA9` of the clearing request; one with the same area and the same flag is used again (`+0x4487DF0`) |
| `_CLEAR_GENERATED_POPULATION_IN_VOLUME` | `entryFlagA9` | `b1` | as in _CLEAR_GENERATED_POPULATION_IN_SCRIPT_AREA (`+0x58A7B50`) |
| `_CLEAR_GENERATED_POPULATION_LINK_AREA` | `linkedArea` | `i1` | put into the first area's own list once (`+0x4487D10`) |
| `_CLEAR_GENERATED_SCENARIOS_IN_SCRIPT_AREA` | `flags` | `i1` | its low 10 bits are kept for the area; 0 of them takes the area out (`+0x1B0BF10`) |
| `_CLEAR_GROUP_POI_INFO` | `groupKey:Hash64` | `any0` | 64 bits hashed and compared as the key of the table of groups (`+0x4487D00`) |
|  | `info` | `any1` | 16 bytes copied into the group's entry (`+0x4487D00`) |
| `_CLEAR_GROUP_POI_STATE` | `group` | `i0` | the key of the table of group states (`+0x4487CF0`) |
|  | `state` | `any1` | goes with the group's entry (`+0x4487CF0`) |
| `_CLEAR_HANDOFF_OBJECT_FOR_POINT` | `handoffIndex` | `i3` | compared with the handoff's own number at `+0xC`, beside its point (`+0x33EE5B0`) |
|  | `handoffOption` | `b4` | handed to the search for the handoff (`+0x18EC060`) |
| `_CLEAR_HANDOFF_PARKED_VEHICLE` | `handoffOption` | `b2` | handed to `+0x2B21D30` and the search for the vehicle (`+0x2B22760`) |
|  | `outResult:BOOL*` | `any3` | one byte is written, 0 or 1 (`+0x4487A90`) |
| `_COMPLETE_POI_VISIT` | `poi:Hash64` | `any0` | 64 bits hashed and compared as the key of the table of points; 0 does nothing (`+0x44879F0`) |
| `_CONFIGURE_PREFETCH_FRUSTUM` | `frustum:Hash64` | `any0` | the frustum's 64-bit id, compared whole with each one's (`+0x1AB1580`) |
|  | `frustumValue` | `i1` | written into the frustum (`+0x3C35F10`); the scripts pass 1, 3 and 4 |
| `_CONSTRAIN_ENTITY_TO_ENTITY` | `constraint` | `any1` | the block that describes it (`+0x3C35CF0`) |
| `_CREATE_ROAD_SPAWN_SEARCH` | `args` | `any0` | a script block (`+0x15A8D30`) |
| `_DELETE_FOCUS_FRUSTUM` | `frustum` | `any0` | the frustum's handle, read and then emptied (`+0x3C35320`) |
| `_DELETE_FOCUS_FRUSTUM_AFTER_TIME` | `frustum` | `ref0` | the frustum's handle, read and then emptied (`+0x3C35330`) |
| `_DOES_ANY_VOLUME_CONTAIN_COORDS` | `volumeOption` | `b1` | handed to the search (`+0x5E8C260`) |
|  | `volumeKind:Hash` | `hash2` | what the search is narrowed to; 0 takes volumeKind2 (`+0x5E8C260`) |
|  | `volumeKind2` | `i3` | taken when volumeKind is 0, with the search's bit 14 set; 0 for any (`+0x5E8C260`) |
| `_DOES_VOLUME_EXIST_IN_AREA` | `volumeKinds` | `any2` | a script array of 32-bit numbers (`+0x1A20F20`) |
| `_DOES_VOLUME_WITH_ARGS_EXIST` | `volumeOption` | `b1` | handed to the search with the block (`+0x4AB6670`) |
| `_FACTION_COMPOUND_METRIC_COMPLETED` | `faction:Hash` | `i0` | first value of the metric, as in _FACTION_COMPOUND_METRIC_EVENT (`+0x332E850`) |
| `_FACTION_COMPOUND_METRIC_PROGRESS` | `faction:Hash` | `i0` | first value of the metric, as in _FACTION_COMPOUND_METRIC_EVENT (`+0x332E820`) |
| `_FACTION_COMPOUND_METRIC_TARGET` | `faction:Hash` | `i0` | first value of the metric, as in _FACTION_COMPOUND_METRIC_EVENT (`+0x332E880`) |
|  | `target` | `i2` | the metric's own number (`+0x332E880`) |
| `_GET_ALL_ESTATES` | `estateFlags` | `i0` | its low 5 bits are compared with each estate's own; 0 for all (`+0x14D9D80`) |
|  | `exact` | `b1` | TRUE wants the same bits, FALSE any of them (`+0x14D9D80`) |
| `_GET_ALL_MATCHING_VOLUMES` | `args` | `any0` | the block _DOES_VOLUME_WITH_ARGS_EXIST takes (`+0x1D5B2D0`) |
|  | `outVolumes` | `any1` | a script array, made anew (`+0x5B224C0`) |
| `GET_CLOSEST_ROAD` | `outEnd` | `p6` | the position of the road's second node (`+0x4485E80`) |
|  | `outStart` | `p7` | the position of its first node |
|  | `outLink1A` | `p8` | the byte `+0x1A` of the link between the two nodes |
|  | `outLink1B` | `p9` | the byte `+0x1B` of the link |
|  | `outLinkC` | `p10` | the float at `+0xC` of the link |
| `_GET_OWNED_ESTATE_HASHES_FOR_CHARACTER` | `estateFlags` | `i0` | as in _GET_ALL_ESTATES |
|  | `characterHash:Hash` | `i1` | binary search by it in the sorted owners (`+0x2B21960`); the scripts pass VI_GET_PLAYER_CHARACTER_HASH's answer |
|  | `exact` | `b2` | as in _GET_ALL_ESTATES |
| `_GET_OWNED_ESTATE_LOTS_FOR_CHARACTER` | `estateFlags` | `i0` | as in _GET_ALL_ESTATES |
|  | `characterHash:Hash` | `i1` | as in _GET_OWNED_ESTATE_HASHES_FOR_CHARACTER |
|  | `exact` | `b2` | as in _GET_ALL_ESTATES |
| `_GET_POINT_OF_ROUTE_IN_GPS_SLOT` | `pointIndex:int*` | `ref1` | read as a whole number, held between 0 and the route's points (`+0x2A778F0`) |
|  | `outCoords` | `any2` | 16 bytes of the point (`+0x2A77910`) |
| `GET_POSITION_BY_SIDE_OF_ROAD` | `side` | `p3` | 0 one side, 1 the other, anything else picks by itself (`+0x1A95C70`); the scripts pass 0, 1 and -1 |
| `GET_PROP_FOR_SCENARIO_POINT` | `propKey:Hash64` | `any1` | 64 bits, compared whole with the keys of the point's props (`+0x1DC3540`) |
| `GET_RANDOM_VEHICLE_NODE` | `nodeOption` | `p5` | a node found before is used again when this is the same (`+0x1B6F800`) |
| `_GET_RANDOM_WATER_NODE` | `nodeOption` | `b3` | as in GET_RANDOM_VEHICLE_NODE |
|  | `outNode:int*` | `outCoords` | gets the node's 32-bit id (`+0x20F3660`) |
| `_GET_ROAD_NODE_SPEED_LIMIT` | `inMilesPerHour` | `b1` | TRUE multiplies the limit by 2.237, metres a second to miles an hour (`+0x4483670`) |
| `_HAS_PED_ROBBERY_SITE_ROLE_FLAG` | `site:Hash` | `i1` | binary search by it in the sorted table of robbery sites (`+0x20F2EA0`), where _SET_FIXTURE_ROBBERY_INFO looks its own up |
|  | `roleFlags` | `i2` | the bits asked for in the ped's role, as in _HAS_PED_ROBBERY_SITE_ROLE_FLAG_ANY_SITE |
| `_HAS_PED_ROBBERY_SITE_ROLE_FLAG_ANY_SITE` | `roleFlags` | `i1` | any of these bits in `+0x18` of the ped's role is enough (`+0x2E00840`) |
| `_IS_GAMEMODE_CONTENT_ACTIVE` | `gamemode` | `i0` | compared with the content's `+0x28`; 0 finds it by its content alone (`+0x1580B20`) |
|  | `content` | `i1` | compared with the content's `+0x40` (`+0x1580B20`) |
|  | `activeOption` | `b2` | FALSE takes another way to the answer (`+0x3C1E3A0`) |
| `_IS_LOCATION_REVEALED_IN_FOW_AREA` | `area:Hash` | `hash1` | the key the fog of war's area is found by (`+0x1701E60`) |
| `_IS_MEMBER_OF_ROBBERY_SITE` | `site:Hash` | `i1` | binary search by it in the sorted table of robbery sites (`+0x446C880`) |
|  | `checkGroup184` | `b2` | TRUE also asks the object behind the site's `+0x184` about the ped (`+0x2DFE0C0`) |
| `_IS_POINT_NEAR_ROAD` | `roadOption` | `b1` | handed to `+0x3FC0D0`; FALSE also sets bit 3 of the search's flags (`+0x4482C00`) |
| `_IS_PREFETCH_FRUSTUM_VALID` | `frustum:Hash64` | `any0` | the frustum's 64-bit id, compared whole with each one's (`+0x1AB1580`) |
| `_IS_ROAD_NODE_REGION_LOADED` | `coords:Vector3` | `f0, unused1` | x and y are read from the two halves of the first cell (`+0x445FF80`), each turned into the number of a road region (`+0x5E523F0`) |
| `_LOAD_GAMEMODE_CONTENT` | `gamemode` | `i0` | as in _IS_GAMEMODE_CONTENT_ACTIVE (`+0x1580B20`) |
|  | `content` | `i1` | as in _IS_GAMEMODE_CONTENT_ACTIVE |
|  | `loadKey` | `i2` | kept with the two others as one entry; _UNLOAD_GAMEMODE_CONTENT finds the entry by all three; 0 does nothing (`+0x3C1E150`) |
| `MAP_ENABLE_REGION_BLIP` | `region:Hash` | `hash0` | hashed and compared as the key of the table of regions (`+0x44F8520`) |
| `_NAVMESH_SWAP_IS_LOADED_AT_COORDS` | `name:Hash64` | `any0` | compared with each swap's name (`+0x19F1620`), as _NAVMESH_ACTIVATE_SWAP's name |
| `_PREFETCH_STREAMING_ASSETS` | `assets` | `any0` | a script array: count at 8, item size at `+0x10`, items from `+0x28` (`+0x4481F90`) |
| `_REFRESH_PREFETCH_FRUSTUM` | `frustum:Hash64` | `any0` | the frustum's 64-bit id, compared whole with each one's (`+0x1AB1580`) |
| `_REGISTER_MODELS_LOADED_CALLBACK` | `callback` | `any0` | kept as what is called when they are loaded (`+0x16F5CF0`) |
|  | `models` | `any1` | a script array of 64-bit model keys, copied (`+0x16F5CF0`) |
|  | `callbackValue18` | `i2` | kept at `+0x18` of the callback's entry |
| `_RELEASE_LOCK_VOLUMES_FOR_INSTANCE` | `instance` | `i0` | compared with the instance each lock was asked for by (`+0x159FE20`) |
|  | `releaseFlags` | `i1` | only bit 0 is tested (`+0x186A110`), where _RELEASE_LOCK_VOLUME's worker has it |
| `_REMOVE_BLIP_AND_LINKED_HANDLE` | `linkedHandle:int*` | `ref1` | a 32-bit handle, read (`+0x44F1FF0`) |
| `_REMOVE_PREFETCH_AREA` | `x` | `f0` | made into a position with the next (`+0x3C29680`) |
|  | `y` | `f1` | the position's second part |
|  | `radius` | `f2` | compared with each prefetch area beside the position (`+0x2FEB500`); the scripts pass 30 |
| `_REQUEST_SCENARIO_TYPE_FOR_PED` | `requestValueC` | `i2` | a request with the same type, value and value is used again (`+0x33F4370`, `+0xC` of it) |
|  | `requestValue8` | `i3` | `+0x8` of the same request |
| `_RESET_VOLUME_RESTRICTION_FLAG` | `restrictionFlag` | `b3` | kept with the restriction (`+0x446BA00`) |
| `_RESET_VOLUME_RESTRICTION_TYPE` | `restrictionFlag` | `b3` | kept with the restriction (`+0x446B950`) |
| `_ROPE_BREAK` | `position` | `ref1` | a block that says where on the rope (`+0x4480E10`) |
| `_ROPE_CREATE` | `args` | `any0` | a script block (`+0x44801F0`) |
| `_ROPE_ENABLE_ENTITY_ROPE` | `ropeKey:Hash` | `i1` | hashed and compared as the key of the entity's ropes (`+0x2E7CC60`) |
| `_ROPE_GET_ENTITY_ROPES` | `ropeKey:Hash` | `i1` | as in _ROPE_ENABLE_ENTITY_ROPE (`+0x2E7CC60`) |
| `_ROPE_GET_ENTITY_ROPE_AT_INDEX` | `ropeKey:Hash` | `i2` | as in _ROPE_ENABLE_ENTITY_ROPE (`+0x2E7CC60`) |
| `_ROPE_GET_WORLD_ROPES` | `ropeKey:Hash` | `i0` | the key of the world's ropes (`+0x2E7CC60`) |
| `_ROPE_GET_WORLD_ROPE_AT_INDEX` | `index` | `i0` | the same place as in _ROPE_GET_ENTITY_ROPE_AT_INDEX (`+0x2E7CD60`) |
|  | `ropeKey:Hash` | `i1` | as in _ROPE_ENABLE_ENTITY_ROPE (`+0x2E7CC60`) |
| `_ROPE_RELEASE_FROM_END` | `end` | `i1` | 0 for one end; the scripts pass 1 (`+0x447F8F0`) |
| `_ROPE_SET_LENGTH` | `length` | `any1` | a block that says how the length is given (`+0x447F6F0`) |
|  | `end` | `i2` | 0 or 1: which end the rope is let out or taken in at (`+0x696050`) |
| `_SETUP_STREAMING_FOCUS` | `focusValue` | `i1` | kept beside the focus's position (`+0x27601D0`); the scripts pass -1 |
| `_SET_ENTITY_ROBBERY_INFO` | `info` | `ref1` | the block _GET_ENTITY_ROBBERY_INFO fills |
| `_SET_FIXTURE_ROBBERY_INFO` | `site:Hash` | `hash0` | binary search by it in the sorted table of robbery sites (`+0x446B550`) |
|  | `fixtureIndex` | `i1` | below the count of the site's fixtures, else nothing (`+0x55D640`) |
|  | `info` | `ref2` | a script object, its class told apart by its hash (`+0x446B550`) |
| `_SET_MINIMAP_FOW_SHOULD_UPDATE` | `area:Hash` | `p1` | the key of the fog of war's area; 0 for every one (`+0x44EDEB0`) |
| `_SET_PAUSEMAP_COORDS_WITH_RADIUS` | `mapFlag485` | `b2` | kept at `+0x485` of the pause map (`+0x22C9D80`) |
| `SET_PLAYER_SWITCH_ESTABLISHING_SHOT` | `shot:Hash` | `i0` | compared with the first number of each establishing shot in the game's table (`+0x265ACE0`) |
| `_SET_VOLUME_OWNER_PED` | `ownerOption` | `b2` | TRUE runs one more step before (`+0x266D4B0`) |
| `_SET_VOLUME_RESTRICTION_FLAG` | `restrictionFlag` | `b3` | kept with the restriction (`+0x446B150`) |
| `_SET_VOLUME_RESTRICTION_TYPE` | `restrictionFlag` | `b3` | kept at `+0x3D` of the restriction (`+0x5E51850`) |
| `_SIMULATED_ROUTE_GET_COORD_AND_DIRECTION` | `routePosition` | `f1` | handed with the route to the search for the point (`+0x447E450`) |
| `_START_SCRIPTED_GPS_ROUTE` | `args` | `ref0` | a script block (`+0x3C22860`) |
| `_START_SHORT_SWITCH` | `args` | `ref0` | a block: two entities at 0 and `+0x10`, one more number at `+0x20` (`+0x447D230`) |
| `_STREAMING_PRESET_RENDER_CHARACTER` | `renderValue` | `i2` | its low byte goes with the preset and the entity (`+0x3C224B0`) |
| `_SUB_VOLUME_SET_ENABLED` | `enabled` | `b1` | FALSE writes the reason, TRUE takes it away (`+0x447B570`) |
|  | `disabledValue` | `b2` | 1 or 2 is written while it is off (`+0x447B570`) |
| `_UNLOAD_GAMEMODE_CONTENT` | `gamemode` | `i0` | as in _IS_GAMEMODE_CONTENT_ACTIVE (`+0x1580B20`) |
|  | `content` | `i1` | as in _IS_GAMEMODE_CONTENT_ACTIVE |
|  | `loadKey` | `i2` | what _LOAD_GAMEMODE_CONTENT got; the entry is found by all three (`+0x3C1C340`) |
| `UPDATE_NAVMESH_BLOCKING_OBJECT` | `size` | `vec2` | as in ADD_NAVMESH_BLOCKING_OBJECT (`+0x17872D0`) |
|  | `heading` | `p7` | as in ADD_NAVMESH_BLOCKING_OBJECT |
| `_UPDATE_SCRIPTED_STREAMING_FRUSTUM` | `updateFirst` | `b0` | TRUE gives the three vectors to `+0x3108CC0` |
|  | `updateSecond` | `b1` | TRUE gives them to `+0x3B6C4F0` |
|  | `coords` | `vec2` | the position the map's grid cell is taken from (`+0x3CDB250`, `+0x4DECE80`) |
|  | `vectorB` | `vec3` | the second vector handed on |
|  | `vectorC` | `vec4` | the third |
|  | `frustumValue` | `f5` | -1 takes the running camera's own (`+0x4EE7630`); the scripts pass 50 |

## Cameras, doors and messages

CAM and CAMERA, taken over from the world lane. What each handler does with the cell, read in the code; nothing here was tried in the game.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_ASSOCIATE_DOOR_FLAGS_REQUEST_WITH_SCRIPT` | `highPriority` | `b1` | TRUE changes bit 5, the owner of _REQUEST_SET_DOOR_FLAGS's high priority layer, FALSE bit 6, the owner of the other (`+0x3CEAFA0`) |
|  | `associate` | `b2` | the state the bits get; FALSE also forgets the script (`+0x3CEAFA0`) |
| `_CAM_SET_GAMEPLAY_HEADING_AND_PITCH` | `turnValue` | `f2` | kept beside the heading and the pitch (`+0x1B43E50`, `+0x1B43DB0`); the scripts pass 0 to 4000 |
|  | `turnFlag` | `b3` | kept beside it |
| `_CAM_SET_GAMEPLAY_RELATIVE_HEADING_AND_PITCH` | `turnValue` | `f2` | as in _CAM_SET_GAMEPLAY_HEADING_AND_PITCH (`+0x422CE20`) |
| `_CAM_SET_GAMEPLAY_WORLD_HEADING` | `turnValue` | `f1` | as in _CAM_SET_GAMEPLAY_HEADING_AND_PITCH (`+0x422CD30`) |
|  | `turnFlag2` | `b2` | the second byte kept beside it (`+0x1B43E50`) |
| `_CREATE_COMBAT_GROUP` | `definition` | `any0` | the block _GET_COMBAT_GROUP_DEFINITION fills (`+0x2E89200`) |
| `_DEFER_SET_VEHICLE_ON_GROUND_PROPERLY` | `groundFlag10` | `b1` | kept at `+0x10` of the deferred entry (`+0x3CE3C50`) |
|  | `groundFlag18` | `b3` | kept at `+0x18` of the same |
| `_DISPATCH_CAMERA_RESET` | `resetOption` | `b0` | handed to every camera director's own reset (`+0x3CDA8C0`) |
| `_FORCE_CINEMATIC_CAM_RENDERING` | `force` | `b0` | bit 0 of the director's `+0x3F7` (`+0x3CE3370`) |
|  | `directorFlag3F9` | `b1` | bit 1 of the director's `+0x3F9` |
| `_FORCE_GAMEPLAY_CAM_HEADING_LIMITS` | `heading` | `f1` | radians, wrapped (`+0x3CE3250`); 2 pi leaves it out; the scripts pass GET_ENTITY_HEADING's answer |
|  | `limitAngle` | `f2` | radians; only below pi (`+0x3CE3250`) |
| `_GET_GAMEPLAY_CAM_STATE_FOR_HASH` | `camera:Hash` | `i0` | compared with the hash at `+0x8` of each camera's metadata (`+0x358990`) |
|  | `cameraKey` | `i1` | 0 for the first, else compared with what the camera's own function `+0xD0` gives (`+0x358990`) |
| `_GET_MESSAGE_FOR_CHARACTER` | `character:Hash` | `i0` | binary search by it in the sorted characters (`+0x2F74850`) |
|  | `list` | `i2` | 0, 1 or 2: which of the character's three lists (`+0x3CE1A00`) |
| `_GET_SOCIAL_MEDIA_ACCOUNT_DATA` | `account` | `i0` | binary search by it in the sorted accounts (`+0x2F74AF0`) |
| `_GET_SOCIAL_MEDIA_POST_DATA` | `post` | `i0` | the key of the table of posts (`+0x2F74B60`) |
| `_GET_TEXT_MESSAGE_DATA` | `message` | `i0` | the key of the table of messages (`+0x1027E50`) |
| `_HAS_CAM_SCRIPT_RESOURCE` | `cam` | `i0` | the id looked for among the script's resources of the kind 0x12 (`+0x3CE1770`) |
| `_INITIATE_SCREEN_FADE_OUT` | `fadeValue1C` | `i2` | kept at `+0xC` of the fade's settings (`+0x3CDEF00`); the scripts pass three globals for this and the next two |
|  | `fadeValue20` | `i3` | kept at `+0x10` of the same |
|  | `fadeValue24` | `i4` | kept at `+0x14` of the same |
|  | `fadeFlag28` | `b5` | kept at `+0x18` of the same |
|  | `fadeValue2C` | `i6` | kept at `+0x1C` of the same |
| `IS_FIRST_PERSON_CAMERA_ACTIVE` | `unused0` | `p0` | the function it is handed to reads nothing of it (`+0x3CE1230`) |
|  | `checkCamera1F13C983` | `p1` | TRUE also asks the running camera whether it is of the kind 0x1F13C983 (`+0x3CE1230`) |
|  | `checkState117F370` | `p2` | TRUE also answers yes when `+0x117F370` does |
| `POINT_CAM_AT_PED_BONE` | `camFlag1` | `p6` | bit 1 of the camera's `+0x6B` numbers (`+0x3CE00D0`) |
| `_REACTIVATE_PED_HEADSHOT_EXECUTE_SLOWCAM` | `slowcamFlag0` | `b1` | the low byte of the entry's two (`+0x3CDF8F0`) |
|  | `slowcamFlag1` | `p1` | the high byte of them |
| `RENDER_SCRIPT_CAMS` | `renderOption` | `p3` | handed on with the easing time (`+0x5B7EB50`) |
|  | `stopOption` | `p4` | only with render FALSE: TRUE runs `+0x322ACB0` first, which STOP_RENDERING_SCRIPT_CAMS_USING_CATCH_UP runs too |
| `_REQUEST_SET_DOOR_FLAGS` | `highPriority` | `b1` | TRUE writes layer 8 of the door's requested flags, FALSE layer 7 and clears the same bits elsewhere (`+0x1360120`); the door takes the highest layer that has a bit (`+0x5504C00`) |
|  | `flags` | `i2` | which of the 27 door flags are asked for (`+0x1360120`) |
|  | `values` | `i3` | the same bits: what each of them gets |
|  | `flagsToRelease` | `i4` | bits taken out of the layer; they win over flags |
| `SET_CAM_COORD` | `keepAboveGround` | `b2` | TRUE sets bit 2 of the camera's `+0xC4`; with it the camera is raised to stay above the ground (`+0x5DAD4B0`, `+0x322BC10`) |
| `SET_CAM_PARAMS` | `camFlags2And3` | `p12` | bit 2 as SET_CAM_COORD's keepAboveGround and bit 3 as SET_CAM_ROT's switch (`+0x322AE00`) |
|  | `camOption` | `p13` | handed to the camera's own function `+0x48` (`+0x322AE00`) |
| `SET_CAM_ROT` | `camFlag3` | `b3` | TRUE sets bit 3 of the camera's `+0xC4` (`+0x5BD74D0`) |
| `_SET_DIRECTOR_HINT_PED` | `hintValue` | `i0` | 16 bits kept at `+0xBFC` of the director; 0 takes the hint away (`+0x3CDE4A0`) |
| `_SET_GAMEPLAY_DIRECTOR_SHAKE_AMPLITUDE` | `shake:Hash` | `i0` | compared with the hash at `+0x8` of each running shake's metadata (`+0x6C4A30`) |
| `_SET_LENS_MODEL_OF_CAM` | `cam` | `i0` | the id the script camera is found by (`+0x1DD2290`) |
|  | `bodyModel` | `i1` | 0 takes the camera's own from `+0x20` of its settings (`+0x3CDD840`) |
|  | `lensModel` | `i2` | looked up in the table of lenses (`+0x15AE800`); 0 takes the camera's own from `+0x24` |
| `_START_DOOR_SWING_AWAY_FROM_PLAYER` | `swingValue` | `f1` | kept at `+0x3C` of the door's swing after a factor of its own, its sign the way it turns (`+0x3AE7C20`) |
|  | `swingFlag` | `b2` | bit 0 of the door's `+0x96` (`+0x3CDC4F0`) |
| `_START_DOOR_SWING_AWAY_FROM_POSITION` | `swingValue` | `f1` | as in _START_DOOR_SWING_AWAY_FROM_PLAYER (`+0x3AE7C20`) |
|  | `swingFlag` | `b2` | as in _START_DOOR_SWING_AWAY_FROM_PLAYER |
| `_START_DOOR_SWING_CLOCKWISE` | `swingValue` | `f1` | as in _START_DOOR_SWING_AWAY_FROM_PLAYER (`+0x3CDC440`) |
|  | `swingFlag` | `b2` | as in _START_DOOR_SWING_AWAY_FROM_PLAYER |
| `_START_DOOR_SWING_COUNTERCLOCKWISE` | `swingValue` | `f1` | as in _START_DOOR_SWING_AWAY_FROM_PLAYER (`+0x3CDC3F0`) |
|  | `swingFlag` | `b2` | as in _START_DOOR_SWING_AWAY_FROM_PLAYER |
| `_START_DOOR_SWING_TOWARDS_POSITION` | `swingValue` | `f1` | as in _START_DOOR_SWING_AWAY_FROM_PLAYER (`+0x3AE7FF0`) |
|  | `swingFlag` | `b2` | as in _START_DOOR_SWING_AWAY_FROM_PLAYER |
| `STOP_CAM_SHAKING` | `immediate` | `p1` | TRUE takes the shake out at once (`+0x57F3760`), FALSE lets it run out (`+0x14EB7C0`) |
| `STOP_CINEMATIC_CAM_SHAKING` | `shakeOption` | `b0` | handed to the camera's own stop function (virtual `+0x60`, `+0x3CDC0F0`) |
| `STOP_CODE_GAMEPLAY_HINT` | `hintOption` | `b0` | FALSE only clears bit 1 of `+0x3F7` (`+0x3CDC0D0`) |
| `STOP_GAMEPLAY_CAM_SHAKING` | `immediate` | `p0` | FALSE lets it run out, as in STOP_CAM_SHAKING (`+0x5DAD0F0`, `+0x14EB7C0`) |
| `_STOP_RENDERING_SCRIPT_CAMS_USING_BLEND` | `catchUpValue` | `f1` | goes where STOP_RENDERING_SCRIPT_CAMS_USING_CATCH_UP has its own (`+0x3CDC0A0`, `+0x3CDBFD0`) |
|  | `catchUpFlags` | `i2` | as there; the scripts pass 31 and 5 |
|  | `blendValue1` | `i3` | 0 to 2 in the scripts; not used when both this and the next are 0 (`+0x3CDC0A0`) |
|  | `blendValue2` | `i4` | 0 or 1 in the scripts |
| `STOP_RENDERING_SCRIPT_CAMS_USING_CATCH_UP` | `catchUpValue` | `p1` | handed on (`+0x3CDBFD0`); the scripts pass 0, 0.35, 3, 4 and 5 |
|  | `catchUpFlags` | `p2` | handed on; the scripts pass 31, 19, 5 and 3 |
|  | `catchUpOption` | `p3` | handed on as one byte (`+0x3CDBFB0`) |
| `STOP_SCRIPT_GLOBAL_SHAKING` | `immediate` | `b0` | FALSE lets it run out, as in STOP_CAM_SHAKING (`+0x3CDBF90`, `+0x14EB7C0`) |

## Graphics, textures, clock and the small namespaces

GRAPHICS, SHAPETEST, FIRE, WATER, INTERIOR, CLOCK, TXD, DECORATOR and BUILTIN, taken over from the world lane. What each handler does with the cell, read in the code; nothing here was tried in the game.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `ACTIVATE_INTERIOR_ENTITY_SET` | `setFlags` | `p2` | one byte kept with the set; bit 6 leaves out what comes after (`+0x3EB97B0`) |
|  | `refreshOption` | `b3` | TRUE goes over the interior's loaded entities at once, when a global switch allows it (`+0x3EB97B0`) |
| `_ADD_BLOOD_POOLS_FOR_PED_WITH_PARAMS` | `poolValueA` | `p1` | the number before the size in the pool's request (`+0x3C393B0`) |
|  | `poolValueB` | `p3` | the number after the size |
|  | `poolType:Hash` | `i4` | 0 takes 0x6686685C (`+0x3C393B0`) |
| `_ADD_BLOOD_POOL_2` | `poolValueA` | `p3` | as in _ADD_BLOOD_POOLS_FOR_PED_WITH_PARAMS (`+0x3C394E0`) |
|  | `poolValueB` | `p5` | as in _ADD_BLOOD_POOLS_FOR_PED_WITH_PARAMS |
|  | `poolFlag` | `p8` | one byte of the pool's request (`+0x3C394E0`) |
| `ADD_DECAL` | `decalValue` | `f11` | handed on with the decal's size (`+0xB6E2C0`) |
|  | `decalOption1` | `b12` | with the next three picks which kind of place the decal goes to (`+0x3C38E20`) |
|  | `decalOption2` | `b13` | as there |
|  | `decalOption3` | `b14` | as there |
|  | `decalOption4` | `b15` | as there |
| `_ADD_FISHING_HOTSPOT` | `hotspotValue0` | `i0` | the first 32 bits of the hotspot's block (`+0x4ABE050`) |
|  | `hotspotBlock08` | `any1` | 8 bytes of the block, copied as they are |
|  | `hotspotBlock10` | `any2` | 8 bytes of the block, copied as they are |
|  | `hotspotBlock18` | `any3` | 8 bytes of the block, copied as they are |
|  | `hotspotBlock20` | `any4` | 8 bytes of the block, copied as they are |
| `_ADD_OBJECT_MONITOR` | `monitorFlag8` | `b1` | kept at `+0x8` of the monitored entry (`+0x29E6D40`) |
|  | `monitorFlag9` | `b2` | kept at `+0x9` of the same |
| `_ADD_OBJECT_VOLUME_MONITOR` | `monitorFlag8` | `b1` | as in _ADD_OBJECT_MONITOR (`+0x29E6190`) |
|  | `monitorFlag9` | `b2` | as in _ADD_OBJECT_MONITOR |
| `ADD_PETROL_TRAIL_DECAL_INFO` | `alphaScale` | `p3` | multiplies the trail's alpha for this point (`+0x39D2580`) |
| `_ADD_PREFETCH_AREA` | `x` | `f0` | made into a position with the next (`+0x3C38510`) |
|  | `y` | `f1` | the position's second part |
|  | `radius` | `f2` | kept with its square (`+0x2FEB480`) |
| `_ADD_PREFETCH_FRUSTUM` | `coords` | `vec0` | where the frustum starts (`+0x3C381C0`) |
|  | `direction` | `vec1` | made one long before it is used (`+0x3C381C0`) |
|  | `fieldOfView` | `f2` | degrees: half of it is made radians (`+0x51D15D0`); the scripts pass 30 to 50 |
|  | `nearClip` | `f3` | the smaller of the two distances beside the field of view (`+0x51D15D0`); the scripts pass 0.1 |
| `_ADD_PREFETCH_FRUSTUM_TIMED` | `coords` | `vec0` | as in _ADD_PREFETCH_FRUSTUM |
|  | `direction` | `vec1` | as in _ADD_PREFETCH_FRUSTUM |
|  | `fieldOfView` | `f2` | as in _ADD_PREFETCH_FRUSTUM (`+0x3C38390`) |
|  | `nearClip` | `f3` | as in _ADD_PREFETCH_FRUSTUM |
|  | `time` | `f5` | held to 60 at most (`+0x3C38390`); the scripts pass 2 to 15 |
| `_ADD_TURF_TASK_PROGRESS` | `amount` | `i2` | added to the task's progress (`+0x3C37C20`) |
| `_ADD_UNIQUE_HASH_OVERRIDE` | `hash:Hash` | `i0` | the first of the pair; an entry with the same one is used again (`+0x3C37C00`) |
|  | `override:Hash` | `i1` | the second of the pair |
| `_ADD_VALUE_TO_TRACKED_ACTIVITY` | `activity:Hash` | `i0` | looked up by hash in the tracked activities (`+0x2B35620`) |
| `_ALLOCATE_RENDER_TARGET` | `width` | `i0` | the first of the pair (`+0x2615F50`); the scripts pass 512 |
|  | `height` | `i1` | the second of the pair; the scripts pass 512 |
|  | `format` | `i2` | kept beside the size (`+0x2615F50`); the scripts pass 28 |
|  | `targetOption` | `b3` | picks another of the two ways the target is made (`+0x2615F50`) |
| `_ANIMPOSTFX_SET_POTENCY` | `potencyIndex` | `p1` | one byte kept beside the potency (`+0x2911250`); the scripts pass 0, 1 and 2 |
| `_CREATE_DYNAMIC_TRACKING_TRAIL` | `trailVector0` | `vec0` | kept in the trail's settings (`+0x3C35B10`) |
|  | `trailVector1` | `vec1` | kept in the trail's settings |
|  | `trailValue2` | `f2` | kept in the trail's settings |
|  | `trailValue3` | `f3` | kept in the trail's settings |
|  | `trailFlag4` | `b4` | kept in the trail's settings |
|  | `trailValue5` | `f5` | kept in the trail's settings |
|  | `trailValue6` | `f6` | kept in the trail's settings |
|  | `trailValue7` | `f7` | kept in the trail's settings |
|  | `needsEntity` | `b8` | TRUE makes nothing without an entity (`+0x35A16D0`) |
|  | `trailValue10` | `f10` | kept in the trail's settings; the scripts pass 1000 |
|  | `trailValue11` | `f11` | kept in the trail's settings; the scripts pass 1 |
|  | `trailValue12` | `f12` | kept in the trail's settings; the scripts pass 0.25 |
|  | `trailValue13` | `f13` | kept in the trail's settings; the scripts pass 2.5 |
| `_CREATE_MARKER` | `params` | `any0` | a script object, its class told apart by its hash (`+0x29EB250`) |
| `DEACTIVATE_INTERIOR_ENTITY_SET` | `immediate` | `p2` | FALSE only marks the set to go, TRUE goes on to take it out (`+0x3E94020`) |
| `DECOR_SET_PLAYER_INDEX` | `propertyName:Hash` | `i1` | the decorator's name, as in DECOR_SET_INT (`+0x267ED90`) |
| `DRAW_BINK_MOVIE` | `blue` | `b` | held to 0..255, the third part of the colour (`+0x3C34710`) |
| `_DRAW_SCRIPT_SPRITE_WITH_UV` | `blue` | `b` | held to 0..255, the third part of the colour (`+0x3C34710`) |
|  | `u1` | `f11` | as in _DRAW_SPRITE_WITH_UV (`+0x3C34A60`) |
|  | `v1` | `f12` | as there |
|  | `u2` | `f13` | as there |
|  | `v2` | `f14` | as there |
| `DRAW_SPRITE_ARX_WITH_UV` | `textureName:Hash64` | `any0` | a 64-bit key looked up whole in the dictionary (`+0x3C34910`) |
|  | `blue` | `b` | held to 0..255, the third part of the colour (`+0x3C34710`) |
|  | `spriteValue` | `i11` | handed on after the alpha (`+0x3C34910`) |
|  | `u1` | `f12` | the first corner of the texture that is drawn (`+0x3C34710`) |
|  | `v1` | `f13` | as there |
|  | `u2` | `f14` | the other corner |
|  | `v2` | `f15` | as there |
| `_DRAW_SPRITE_WITH_UV` | `textureName:Hash64` | `any0` | a 64-bit key looked up whole in the dictionary (`+0x2E7220`) |
|  | `blue` | `b` | held to 0..255, the third part of the colour (`+0x3C34710`) |
|  | `u1` | `f11` | the first corner of the texture that is drawn (`+0x3C34710`); the scripts pass 0, 0, 1, 1 |
|  | `v1` | `f12` | as there |
|  | `u2` | `f13` | the other corner |
|  | `v2` | `f14` | as there |
| `FORCE_PARTICLE_FX_IN_VEHICLE_INTERIOR` | `incidentFlag1AC4` | `b1` | kept at `+0x1AC4` of the incident (`+0x3EB38F0`) |
| `_GET_CURRENT_NUMBER_OF_TYPED_DECALS_ON_ENTITY` | `decalValue` | `f2` | handed to the count (`+0x3C312C0`); the scripts pass 0 |
| `GET_POSIX_TIME` | `outPart5` | `ref4` | the fifth of six numbers one call of the system's clock fills (`+0x3CE1B70`) |
|  | `outPart6` | `ref5` | the sixth of them; the order of the six was not proven |
| `_GET_SCRIPT_RENDER_ID_OF_MAP_ENTITY` | `renderTarget:Hash` | `i1` | compared with the names of the entity's render targets (`+0x2610C70`); the scripts pass _GET_RENDERTARGET_HASH_OF_MAP_ENTITY's answer |
| `_GET_TYPE_HANDLE` | `object` | `ref0` | the script object whose class is asked for (`+0x3DDF140`, `+0x3DDFC30`) |
| `_IS_FIRE_IN_SCRIPT_AREA` | `onlySecondList` | `b1` | FALSE looks through the first list of fires before the second one (`+0x3C2BC50`) |
| `_OVERRIDE_OCEAN_BEAUFORT_SCALE` | `oceanFlag` | `b1` | kept in a global beside the scale (`+0x4AA5B40`) |
| `_OVERRIDE_PROP_VISIBILITY_GROUP` | `visible` | `b1` | the state the group and all under it get (`+0x18E30F0`) |
| `_OVERRIDE_PROP_VISIBILITY_GROUP_ITEM` | `visible` | `b2` | the state the item gets, bit 0 of its `+0x14` (`+0x3C2AD90`) |
| `_QUEUE_BINK_MOVIE_DISPLAY_MEDIA` | `displaySlot` | `i0` | which of the entries of media is filled (`+0x3A1AD40`) |
|  | `mediaValue8` | `i2` | kept at `+0x8` of the entry (`+0x3A15DB0`) |
|  | `mediaValue0` | `f3` | kept at the start of the entry; the scripts pass 0 |
|  | `mediaValue4` | `f4` | kept at `+0x4` of the entry |
|  | `mediaFlag54` | `b5` | kept at `+0x54` of the entry |
| `REMOVE_VEG_MODIFIER_SPHERE` | `removeOption` | `p1` | FALSE looks at the modifier's flags before it goes, TRUE takes another way (`+0x12FFF20`) |
| `_REQUEST_LOAD_GALLERY_PHOTO_TEXTURE` | `secondTexture` | `b1` | picks the texture 0x400 further on (`+0x28C0D90`) |
| `_REQUEST_SCRIPTED_DECAL_TEXTURES` | `decalType` | `i0` | the key of the table of decals; 0 does nothing (`+0x39D5FA0`) |
| `REQUEST_STREAMED_TEXTURE_DICT` | `requestOption` | `p1` | kept with each request of the array (`+0x3C29170`) |
| `_REQUEST_TEXTURE_DICTS_ASYNC` | `textureDicts` | `any0` | a script array: count at 8, item size at `+0x10`, items from `+0x28` (`+0x44F14C0`) |
| `_REQUEST_UNLOAD_GALLERY_PHOTO_TEXTURE` | `secondTexture` | `b1` | as in _REQUEST_LOAD_GALLERY_PHOTO_TEXTURE (`+0x28C0D90`) |
| `_RESET_RADAR_GPS_SETTING` | `setting` | `i0` | 0 or 1: which of two settings is reset (`+0x3C28A90`) |
| `SET_CLOCK_TIME` | `convertTime` | `b3` | TRUE runs `+0x263A630` over the three numbers before the clock is set (`+0x3CDE5E0`) |
| `_SET_CLOCK_TIME_FROM_DAY_FRACTION` | `nextDayIfEarlier` | `b1` | TRUE moves the date on by one day when the new time is earlier than the present one (`+0x3CDE620`) |
| `_SET_DECAL_LEVEL` | `decal` | `i0` | compared with each decal's own number (`+0x39DD500`) |
| `_SET_ENCODED_DATE_TIME` | `outTimestamp` | `ref0` | gets the six numbers as one (`+0x208D9F0`) |
| `_SET_HIGHLIGHT_FOR_ENTITY` | `highlightVector` | `vec2` | handed on with the entity and the switch (`+0x3C25010`) |
| `SET_PARTICLE_FX_LOOPED_COLOUR` | `blue` | `b` | the third part of the colour (`+0x3C21A40`) |
| `SET_PARTICLE_FX_LOOPED_EMITTER_SIZE` | `override` | `b1` | FALSE puts the effect's own size back (`+0x2985690`) |
|  | `size:Vector3` | `entity` | 16 bytes copied as numbers to `+0x3A0` of the effect; never looked up as an entity (`+0x2985690`) |
| `_SET_PARTICLE_FX_LOOPED_INSTANCE_DATA` | `instanceFlag19` | `b1` | TRUE sets bit 19 of the effect's `+0x3BC`, FALSE clears it and the next (`+0x2985710`) |
|  | `instanceFlag20` | `b2` | only with the one before: bit 20 in place of bit 19 |
|  | `instanceVector:Vector3` | `entity` | four numbers kept as half floats at `+0xC48` of the effect; never looked up as an entity (`+0x2985710`) |
|  | `useInstanceVector` | `i4` | only bit 0: without it a fixed number takes the vector's place (`+0x3C219D0`) |
| `SET_PARTICLE_FX_NON_LOOPED_COLOUR` | `blue` | `b` | the third part of the colour (`+0x3C23480`) |
| `_SET_PINNED_MAP_ENTITY_RENDER_TARGETS` | `targetsA` | `any1` | a script array of 32-bit numbers, one of three that go together (`+0x3C246E0`) |
|  | `targetsB` | `any3` | the second of the three |
|  | `targetsC` | `any4` | the third of the three |
|  | `count` | `i5` | how many of each array are taken (`+0x3C246E0`) |
|  | `targetOption1` | `b6` | handed on (`+0x260E570`) |
|  | `targetOption2` | `b7` | handed on |
| `_SET_PORTABLE_ENTITY_CARRY_OFFSET` | `carryOption` | `b2` | handed to the carry component (`+0x3BE6680`, `+0x3BE64B0`) |
|  | `carryValue11C` | `f3` | 0 or more: kept at `+0x11C` of the carry component (`+0x3C242A0`) |
|  | `carryFlag5` | `b4` | bit 5 of the carry component's flags (`+0x3C242A0`) |
| `_SET_SIGN_TEXT_DIGITS` | `textSlot` | `i1` | which of the sign's texts, as in _SET_SIGN_TEXT_LABEL (`+0x3C237D0`) |
|  | `digitOption` | `b2` | changes how each digit is written (`+0x3C237D0`) |
|  | `digit1` | `i3` | 0 or more a digit; -1 and -2 have a meaning of their own (`+0x3C237D0`) |
|  | `digit2` | `i4` | as there |
|  | `digit3` | `i5` | as there |
|  | `digit4` | `i6` | as there |
|  | `digit5` | `i7` | as there |
|  | `digit6` | `i8` | as there |
|  | `digit7` | `i9` | as there |
|  | `digit8` | `i10` | as there |
| `_SET_SIGN_TEXT_LABEL` | `textSlot` | `i1` | below the count of the sign's texts, else nothing (`+0x3C23750`) |
| `_SET_STATE_FLAG_OF_COMPOUND` | `eventValueAC` | `i3` | kept at `+0xAC` of the event that tells of the change (`+0x270B100`) |
| `_SET_TOTAL_OF_TERRITORY_STAT` | `stat` | `i1` | 6, 8, 9 or 10: which of the compound's four totals (`+0x2AFA8B0`) |
|  | `total` | `i2` | the number it gets (`+0x2AFA8B0`) |
| `_SET_TRIGGERED_PARTICLE_FX_NON_LOOPED_EVOLUTION` | `evolution:Hash` | `i0` | kept beside its value for the effects that are started (`+0x2984FB0`) |
| `_SET_VOLUME_RENDER_SETTINGS` | `renderValue48` | `i1` | kept at `+0x48` of the renderer; 0 turns it off (`+0x25D4260`) |
|  | `renderVector2` | `vec2` | handed to `+0x25D45F0` |
|  | `renderVector3` | `vec3` | handed to `+0x25D45F0` |
|  | `renderVector4` | `vec4` | handed to `+0x25D45F0` |
|  | `renderValue5` | `f5` | handed to `+0x25D45F0`; the scripts pass -0.2 |
|  | `renderValue6` | `f6` | handed to `+0x25D45F0`; the scripts pass 1 |
|  | `renderValue7` | `f7` | handed to `+0x25D45F0`; the scripts pass 0.1 |
|  | `renderFlag8` | `b8` | handed to `+0x25D45F0` |
| `_START_BLOOD_DECALS` | `bloodValue` | `f0` | handed to `+0x338BFA0` |
| `_START_PARTICLE_FX_NON_LOOPED_ON_ENTITY` | `ptfxValue` | `i9` | the last number of the shared start call (`+0x3C22040`); the scripts pass 0 and 50 |
| `_START_PARTICLE_FX_NON_LOOPED_ON_ENTITY_BONE` | `ptfxValue` | `i10` | the last number of the shared start call (`+0x29849E0`) |
| `START_PETROL_TRAIL_DECALS` | `decal:Hash` | `p0` | looked up by hash in the decals (`+0x39D2510`, `+0xF9DC0`) |
|  | `trailValue` | `p1` | kept for the trail (`+0x39D2510`), where _START_SCRIPT_TRAIL_DECALS has its own |
| `_START_PLAYER_HANDOFF_SWITCH` | `args` | `ref0` | a block: an entity at 0, more 16 bytes at `+0x10`, numbers at `+0x20` (`+0x447E070`) |
| `_START_PLAYER_MULTI_SWITCH` | `args` | `any0` | a block: 16 bytes at 0 and at `+0x10`, numbers from `+0x20` (`+0x447E010`) |
| `_START_PLAYER_SWITCH_LONG` | `args` | `any0` | a block: 16 bytes at 0 and at `+0x10`, flags at `+0x38` (`+0x447DFA0`) |
| `_START_PTFX_LOOPED_AT_COORD` | `ptfxValue` | `i8` | the last number of the shared start call (`+0x2985040`) |
| `_START_PTFX_LOOPED_ON_ENTITY` | `ptfxValue` | `i9` | the last number of the shared start call (`+0x3C22E40`) |
| `_START_PTFX_LOOPED_ON_ENTITY_BONE` | `ptfxValue` | `i10` | the last number of the shared start call (`+0x2985040`) |
| `START_SCRIPT_FIRE` | `fireValueA` | `p4` | handed on with the position (`+0x3C22D80`); the scripts pass 60 and 1000 |
|  | `fireValueB` | `p7` | handed on; the scripts pass 5 and 10 |
|  | `fireValueC` | `p8` | handed on; the scripts pass 0 and 4 |
| `_START_SCRIPT_TRAIL_DECALS` | `trailValue` | `f0` | kept for the trail (`+0x39D2510`); the scripts pass 3 |
| `_START_SHAPE_TEST_BOX_EXCLUDING_ENTITIES` | `coords` | `startCoords` | where the box is (`+0x5E51960`) |
|  | `size` | `endCoords` | the box's extents, each at least 0.01; not a second position (`+0x5E51960`) |
|  | `rotation` | `vec2` | turned into the box's axes with the rotation order (`+0x1B3AEA0`) |
| `_STATUS_OF_LOAD_GALLERY_PHOTO_TEXTURE` | `secondTexture` | `b1` | as in _REQUEST_LOAD_GALLERY_PHOTO_TEXTURE (`+0x28C0D90`) |
| `STOP_ENTITY_FIRE` | `fullCleanup` | `p0` | TRUE also runs `+0xF96B70` on the entity (`+0x3C226A0`) |
|  | `fireFlag17Off` | `p1` | FALSE sets bit 17 of each fire's flags (`+0xF190C0`) |
| `_TEXTURE_REQUEST_ASYNC` | `requestValue14C` | `i0` | kept at `+0x14C` of the request (`+0x4C189F0`) |
|  | `requestValue154` | `i1` | kept at `+0x154` of the request |
| `_TEXTURE_REQUEST_HAS_FAILED` | `requestPart` | `i1` | goes with the request to find its state (`+0x4C188F0`) |
| `_TEXTURE_REQUEST_HAS_LOADED` | `requestPart` | `i1` | goes with the request to find its state (`+0x4C188E0`) |
| `_TRIGGER_PARTICLE_FX_NON_LOOPED_AT_COORD` | `ptfxValue` | `i8` | the last number of the shared start call (`+0x29849E0`) |
| `_UPDATE_RENDER_TARGET_ON_ENTITY` | `renderTargetId` | `i2` | -1 for none (`+0x1A01960`) |
| `_UPDATE_SCRIPTED_PREFETCH_FRUSTUM` | `coords` | `vec1` | as in _ADD_PREFETCH_FRUSTUM (`+0x3C217C0`) |
|  | `direction` | `vec2` | as in _ADD_PREFETCH_FRUSTUM |
|  | `fieldOfView` | `f3` | as in _ADD_PREFETCH_FRUSTUM |
|  | `nearClip` | `f4` | as in _ADD_PREFETCH_FRUSTUM |
| `_UPDATE_VISUAL_STATE_ON_ENTITY` | `visualOption` | `b2` | TRUE leaves out the first look at the entity's present state (`+0x16553B0`) |
| `VI_ADD_PETROL_TRAIL_DECAL_INFO_ALIAS` | `alphaScale` | `f1` | as in ADD_PETROL_TRAIL_DECAL_INFO (`+0x39D2580`) |
| `WASH_DECALS_IN_RANGE` | `washAmount` | `p4` | taken from each decal's level, not below 0 (`+0x39DF400`) |
| `_WEAPON_GET_OBJECT_FROM_INVENTORY_ITEM` | `guid:InventoryGuid*` | `any1` | the item's 16-byte id (`+0x3E940C0`) |

## Layouts, handles taken by address, and texture keys

What a resource may fill in the blocks that had only an extent (`layouts.tsv`, the fields in `structs.toml`). A native that takes the address of a handle or a number (`DELETE_ENTITY`, `REMOVE_BLIP`, the timestamps) reads it before it writes it. Twelve parameters typed as a vector get one float.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_ANIMSCRIPT_GET_SUSPENSION_COMPRESSION` | `outCompression:float*` | `outVector` | one float is written, not a vector (`+0x1FFFB16`) |
| `_ANIMSCRIPT_GET_VEHICLE_WHEEL_RADIUS` | `outRadius:float*` | `outVector` | one float is written, not a vector (`+0x1FFFA84`) |
| `_COLLECTABLE_CATEGORY_GET_DATA_FLOAT` | `outData:float*` | `outVector` | one float is written, not a vector (`+0x3CEA3FF`) |
| `_COLLECTABLE_GET_DATA_FLOAT` | `outData:float*` | `outVector` | one float is written, not a vector (`+0x3CEA05F`) |
| `_COLLECTABLE_GET_DATA_GUID` | `outGuid:InventoryGuid*` | `outData` | gets 16 bytes, the field's id (`+0x3CEA000`) |
| `_CONVERT_DAY_FRACTION_TO_TIME` | `outHours:int*` | `outHours` | gets the hour as a whole number (`+0x3CDE680`) |
| `_DOES_TEXTURE_DICT_EXIST` | `textureDict:Hash64` | `textureDict` | the 64-bit key itself: compared whole with the sorted keys of the dictionaries (`+0x4F66960`) |
| `_DRAW_SCRIPT_SPRITE_WITH_UV` | `textureDict:Hash64` | `textureName` | the dictionary's 64-bit key, looked up whole (`+0x3C2B660`); the two names stood the wrong way round |
|  | `textureName:Hash` | `dict` | the texture's hash, searched in the dictionary's sorted hashes (`+0x3C2B660`) |
| `DRAW_SPRITE_ARX_WITH_UV` | `textureDict:Hash64` | `textureDict` | a 64-bit key looked up whole |
| `_DRAW_SPRITE_WITH_UV` | `textureDict:Hash64` | `textureDict` | a 64-bit key looked up whole (`+0x44F19A0`) |
|  | `red` | `r` | 0 to 255, packed with the other three (`+0x3C34710`) |
| `_GET_FISHING_REEL_INPUT` | `outInput:float*` | `outInput` | one float is written, not a vector (`+0x4AB2669`) |
| `_GET_INTERIOR_BY_NAME_HASH` | `nameHash:Hash64` | `nameHash` | the 64-bit hash itself: compared with each interior's `+0x110` (`+0x3EB1550`) |
| `GET_NAVMESH_ROUTE_DISTANCE_REMAINING` | `distanceRemaining:float*` | `distanceRemaining` | one float is written, not a vector (`+0x44F5A38`) |
| `GET_PED_CURRENT_MOVE_BLEND_RATIO` | `speedX:float*` | `speedX` | one float is written, not a vector (`+0x4BEA037`) |
|  | `speedY:float*` | `speedY` | one float is written, not a vector (`+0x4BEA05C`) |
| `_GET_SPAWNED_ENTITY_OF_COMPOUND_AT_INDEX` | `outEntity:Entity*` | `outEntity` | gets the entity's 16-byte handle, zeros without one (`+0x3C2DCF0`) |
| `_GET_VEHICLE_PETROL_CAPACITY_AND_LEVEL` | `outCapacity:float*` | `outCapacity` | one float is written, not a vector (`+0x213C48F`) |
|  | `outLevel:float*` | `outLevel` | one float is written, not a vector (`+0x213C493`) |
| `_HAS_TEXTURE_DICT_LOADED` | `textureDict:Hash64` | `textureDict` | the 64-bit key, looked up whole in the store of dictionaries (`+0x44F19A0`) |
| `_IS_TEXTURE_IN_DICT` | `textureDict:Hash64` | `textureName` | the dictionary's 64-bit key, looked up whole (`+0x3C2B660`); the two names stood the wrong way round |
|  | `textureName:Hash` | `dict` | the texture's hash, searched in the dictionary's sorted hashes (`+0x3C2B660`) |
| `REMOVE_NAVMESH_BLOCKING_OBJECT` | `inOutBlockingObject:int*` | `blockingObject` | the blocking object's 32-bit id, read, then set to -1 (`+0x4BE5890`) |
| `_REMOVE_PARTICLE_FX_FROM_OBJECT` | `inOutObject:Entity*` | `object` | an entity handle, read and cleared (`+0x3C29890`) |
| `REQUEST_STREAMED_TEXTURE_DICT` | `entities` | `textureDict` | a script array of entity handles, 16 bytes an item from `+0x28`, `+8` of them (`+0x3C29170`) |
| `_ROPE_DELETE` | `inOutRope:Entity*` | `rope` | an entity handle, read and cleared (`+0x44801B0`) |
| `_SET_DAY_OF_MONTH_IN_SECONDS` | `inOutSeconds:int*` | `seconds` | a 32-bit number of seconds, read and written (`+0x5DAD380`) |
| `_SET_HOURS_IN_SECONDS` | `inOutSeconds:int*` | `seconds` | a 32-bit number of seconds, read and written |
| `_SET_MINUTES_OF_SECONDS_SINCE_BASE_YEAR` | `inOutTimestamp:int*` | `timestamp` | a 32-bit number of seconds, read and written |
| `_SET_MONTH_OF_SECONDS_SINCE_BASE_YEAR` | `inOutTimestamp:int*` | `timestamp` | a 32-bit number of seconds, read and written |
| `_SET_SECONDS_OF_SECONDS_SINCE_BASE_YEAR` | `inOutTimestamp:int*` | `timestamp` | a 32-bit number of seconds, read and written |
| `_SET_YEAR_OF_SECONDS_SINCE_BASE_YEAR` | `inOutTimestamp:int*` | `timestamp` | a 32-bit number of seconds, read and written (`+0x5DAD110`) |
| `START_PETROL_TRAIL_DECALS` | `decal:Hash` | `decalType` | looked up by hash in the decals (`+0x39D2510`, `+0xF9DC0`) |
| `_SUBTRACT_SECONDS_FROM_SECONDS_SINCE_BASE_YEAR` | `inOutTimestamp:int*` | `timestamp` | a 32-bit number of seconds, made less by the other (`+0x3CDBDE0`) |
| `_TASK_INVESTIGATION_ADVANCED` | `args:Any*` | `outCoords` | a block of 0x50 bytes the task is made from: a target entity or a place, two more entities, flags and times; nothing is written to it (`+0x44E3710`) |
| `TEST_VERTICAL_PROBE_AGAINST_ALL_WATER` | `waterHeight:float*` | `waterHeight` | one float is written, not a vector (`+0x4A99B38`) |
| `_TRY_GET_VEHICLE_CONTROL_INPUT_VALUE` | `outValue:float*` | `outValue` | one float is written, not a vector (`+0x3826DF8`) |
| `_UPDATE_VISUAL_STATE_ON_ENTITY` | `visualState:Hash64` | `visualState` | 64 bits, compared whole; 0 takes the state away (`+0x3C217B0`) |
| `_WEAPON_GET_OBJECT_FROM_INVENTORY_ITEM` | `guid:InventoryGuid*` | `itemData` | the item's 16-byte id (`+0x3E940C0`) |

## 64-bit ids kept whole, and the last blocks

An `Any` is cut to 32 bits, so an id the game compares with 64 bits never matched: a prefetch frustum's, an IPL's and a prop's. The transport tasks, TASK_ENTER_ANIM_SCENE and _INVERSE_KINEMATICS_POINT_AT got a layout; the fields of nine blocks stand in `structs.toml`.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_IS_PED_RIDING_ON_ENTITY` | `insideVehicleOnly` | `checkRideState` | FALSE: any entity the ped rides on counts; TRUE: only a vehicle, and only while the ped is inside its bounding box (`+0x21449E0`) |
| `_UNLOAD_IPL_HASH` | `iplKey:Hash64` | `iplKey` | the 64-bit key, kept whole in the map REQUEST_IPL_HASH's keys go to (`+0x446BF60`) |
| `_UPDATE_SCRIPTED_PREFETCH_FRUSTUM` | `frustum:Hash64` | `frustum` | the frustum's 64-bit id, compared whole with each one's (`+0x1AB1580`) |

## The last blocks, from the scripts' side too

What the game's scripts put into a block before the call or read out of it after settles what the handler alone left open.

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_GET_SOCIAL_MEDIA_ACCOUNT_DATA` | `outFound:BOOL*` | `outData` | one byte: whether there is one (`setne`); the record itself is the result |
| `_GET_SOCIAL_MEDIA_POST_DATA` | `outFound:BOOL*` | `outData` | one byte: whether there is one (`setne`); the record itself is the result |
| `_GET_TEXT_MESSAGE_DATA` | `outFound:BOOL*` | `outData` | one byte: whether there is one (`setne`); the record itself is the result |
| `_ADD_FISHING_HOTSPOT` | `value0AndX:Hash64` | `hotspotValue0` | two numbers of 4 bytes in one cell: the handler copies the cells whole into a block of 0x38 bytes (`+0x4A7E310`); the game's script puts 0 and the place's x there |
| `_ADD_FISHING_HOTSPOT` | `yAndValue0C:Hash64` | `hotspotBlock08` | two numbers of 4 bytes in one cell: the handler copies the cells whole into a block of 0x38 bytes (`+0x4A7E310`); the script puts the place's y first |
| `_ADD_FISHING_HOTSPOT` | `value10And14:Hash64` | `hotspotBlock10` | two numbers of 4 bytes in one cell: the handler copies the cells whole into a block of 0x38 bytes (`+0x4A7E310`); 0 in the script |
| `_ADD_FISHING_HOTSPOT` | `value18And1C:Hash64` | `hotspotBlock18` | two numbers of 4 bytes in one cell: the handler copies the cells whole into a block of 0x38 bytes (`+0x4A7E310`); 0 and 1.0 in the script |
| `_ADD_FISHING_HOTSPOT` | `value20And24:Hash64` | `hotspotBlock20` | two numbers of 4 bytes in one cell: the handler copies the cells whole into a block of 0x38 bytes (`+0x4A7E310`); 6.0 and 0 in the script |
| `_CREATE_COMBAT_GROUP`, `_GET_COMBAT_GROUP_DEFINITION` | `definition`, `outDefinition` | | one block of 0x7E bytes (`+0x2E89200`, `+0x2E88E50`); a script compares `+0x18` with 4 |
| `_GET_PLAYER_DEFAULT_CAMERA_FILTER_SETTINGS` | `outSettings` | | eight floats: the photo mode multiplies, adds and holds them to 0 to 1 |
| `_GET_PLAYER_DEFAULT_CAMERA_LENS_SETTINGS` | `outSettings` | | ten floats: the photo mode builds the same block itself, 2.8, 256, the view angle twice, 0, 0, 1, 20, 0, 20 |
| `_EVENT_CHECK_PED_TRACKED_EVENTS_FROM_PED` | `outEventTypes` | | 8 bytes, a bit set for each type found |
| `_GET_SPAWN_TIMINGS_OF_COMPOUNDS` | `outTimings` | | 0x18 bytes (`+0x5EFBCF0`): the scripts read whole numbers at `+0x0` and `+0x4`, with 48 and 120 instead of 0 |
| `_CREATE_ROAD_SPAWN_SEARCH` | `args` | | 0xB6 bytes (`+0x15A8D30`); a script sets 350.0 at `+0x24` and a volume's size at `+0x30` |
| `_ADD_BUDDY_AREA` | `area` | | 0x30 bytes, by value (`+0x3CEB0D0`); no script calls it |
| `_REQUEST_RAGDOLL_FOR_PED` | `args` | | the kind at `+0x0` decides what is read behind `+0x8`; no two kinds use one place for different things (`+0x4BE4600`) |
| `_START_PLAYER_MULTI_SWITCH` | `args` | | the script writes the character's place at `+0x0`, the player's model key at `+0x20`, an angle at `+0x30` and flags at `+0x38` |
| `_RECORD_VEHICLE_DAMAGE_EVENT` | `damageInfo` | | a place at `+0x8`, a handle at `+0x14`, five objects of the game's scripts (`+0x2B7A3A0`, `+0x2B7A480`); no script calls it |
