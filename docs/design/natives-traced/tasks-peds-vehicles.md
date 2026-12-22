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
| `_CLEAR_PED_TASKS_ADVANCED` | `keepMovementMode` | `b1` | TRUE resets the crouch mode when it is not 3 (`+0x9C4A90`), only with b5 |
|  | `clearSecondary` | `b3` | passed to `+0x5C79E80`, where FALSE keeps a running secondary task |
|  | `clearRemembered` | `b4` | FALSE stops there; TRUE also empties what the ped's component remembers (`+0x44F74C0`) |
|  | `resetMovement` | `b5` | needed for keepMovementMode to matter |
| `CLEAR_PED_TASKS_IMMEDIATELY` | `removeFromVehicle` | `p1` | worker `+0x1C97B40` calls `+0x5D0E900` only when set: it takes the ped out of the vehicle or off the mount it is on (component `+0x4DD7540`), and every occupant of its own seats |
| `_CLEAR_SCRIPT_TASK` | `urgent` | `b2` | the first argument of the task's own can-it-end test (virtual `+0x30`), called at `+0x44F73B0` before the task is taken away |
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
| `_EASE_PED_OUT_OF_INTIMIDATED_TASK` | `immediate` | `b1` | sets bit 0 of the task's `+0x2F0` in place of bit 7 (`+0x44F6F20`) |
| `_EASE_PED_OUT_OF_SCENARIO_TOWARDS_COORD` | `urgent` | `b1` | the exit request's reason is 0x1C in place of 0x27 (`+0x5E536B0`) |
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
|  | `ignoreCarryState` | `b2` | TRUE leaves out the test that it can be carried now (`+0x51D0D80`) |
| `_GET_ITEM_INTERACTION_ITEM_COUNT` | `current` | `b1` | as in GET_ITEM_INTERACTION_ITEM_ID (`+0x44F5E60`) |
| `GET_ITEM_INTERACTION_ITEM_ID` | `current` | `b1` | TRUE: the interaction running now (`+0x4F3E9A0`); FALSE: only while two overlap, the second of them (`+0x558120`) |
| `GET_ITEM_INTERACTION_PROMPT_PROGRESS` | `current` | `b1` | as in GET_ITEM_INTERACTION_ITEM_ID (`+0x44F5DC0`) |
| `_GET_PED_RIDING_VEHICLE` | `includeInactive` | `b1` | FALSE also wants the byte `+0x3164` of the ped's riding state to be 1 (`+0x44F56F0`) |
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
| `_IS_SCENARIO_OCCUPIED` | `includeReserved` | `b1` | lets the point's own busy test (`+0x53B7C50`) count |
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
|  | `immediate` | `b3` | sets the byte beside the parameter's new value (`+0x4ED6360`) |
| `_SET_DESIRED_ITEM_INTERACTION_MODE` | `immediate` | `b2` | sets the request's option 2 beside the mode (`+0x580`, `+0x44EEFF0`) |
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
|  | `skipApproach` | `b9` | kept at `+0x1C0` of the task (`+0x344A4D0`) |
| `_STUFF_ROBBERY_ITEM_FROM_OBJECT` | `siteGroup` | `i2` | as in _STUFF_ROBBERY_ITEM_FOR_PED |
|  | `itemIndex` | `i3` | as in _STUFF_ROBBERY_ITEM_FOR_PED |
|  | `lootObject:Object` | `entity2` | resolved as an object (`+0x133BBD0`) |
| `_TAKE_ITEM_INTERACTION_ENTITY` | `fromFinishedInteraction` | `b1` | TRUE takes it from an interaction in its state 8 (`+0x114EB90`); FALSE from the running one |
| `TASK_ANIMAL_ALERTED` | `durationMs` | `p2` | times 0.001 into both ends of the task's random duration (`+0x6C8`, `+0x6CC`, drawn at `+0x1A90170`); the scripts pass -1 |
| `TASK_ANIMAL_UNALERTED` | `taskFlag21C` | `p3` | kept at `+0x21C` of the task; nothing but the copy of the task that reads it was found |
|  | `withoutModelSettings` | `p4` | `+0x381`: TRUE as when the animal has no settings of its own (`+0x19A6D20`) |
| `TASK_BARK` | `playSound` | `b2` | TRUE takes another clip hash and is kept at `+0x144` (`+0x4A2E290`) |
| `_TASK_BOARD_VEHICLE` | `seat:Hash` | `p3` | compared with the names of the vehicle's seats (`+0x1CA78D0`); 0 for any |
|  | `moveBlendRatio` | `f4` | kept as the boarding request's walk speed (`+0x59BAB00`) |
| `_TASK_CHECK_ITEM_INTERACTION_STATE` | `conditions` | `any1` | a block: least and most time in the state at 0 and 4, least and most progress at 8 and 12 (0 or less skips each), flag bits at 16 (`+0x44F7C20`) |
| `_TASK_CLEAR_ITEM_INTERACTION` | `keepItem` | `b1` | FALSE sets bit 0 of the interaction's `+0x518`, TRUE bit 4 (`+0x44F7900`) |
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
| `TASK_EVERYONE_LEAVE_VEHICLE` | `onlyFleeing` | `b1` | TRUE skips every occupant for whom `+0x4E52850` is false |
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
|  | `reactionValue` | `p7` | times 1000, a whole number of the reaction's settings |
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
| `_TASK_USE_SCHEDULE` | `skipFirstApproach` | `b2` | kept at `+0x430` of the schedule task, used once and cleared (`+0xE00A80`, `+0xE00F80`) |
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
