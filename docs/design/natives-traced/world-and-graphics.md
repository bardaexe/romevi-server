# Natives traced: the world and graphics

The evidence for the rows of `tools/natives/traced/world-and-graphics.tsv`: MISC, ENTITY, OBJECT, GRAPHICS, CAM, CAMERA, STREAMING, MAP, PATHFIND, PATH, PHYSICS, VOLUME, SHAPETEST, FIRE, WATER, INTERIOR, CLOCK, TXD, IK, DECORATOR, SYSTEM and BUILTIN.
How a handler reads its cells, what the confidences mean and everything read before is in
[NATIVES-TRACED.md](../NATIVES-TRACED.md). Offsets are from the image base of build 1.0.2.1.
Everything here was read in the executable; nothing was run.

Read in the C a decompiler makes of the handlers and of what they call, each named place checked there. A name
such as `requestFlag5` says where the value is kept and nothing more: what reads it was not found.

## Doors

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_SET_DOOR_ACCESS_GROUP` | `accessGroup:Hash` | `i1` | looked up by hash in the table of door access groups (`+0x1A784B0`, `+0x686520`), its index kept in the door at `+0x106` |
|  | `resetWhen` | `i2` | kept at `+0x107`: 1 and 4 take the group back when the door's physics or its game mode state goes (`+0x3AE6800`, `+0x3AE7A10`, `+0x3AE7B90`), 3 when the door is shut (`+0x121AC60`); the scripts pass 0, 1 and 2 |
| `_SET_DOOR_ACCESS_TYPE` | `accessType:Hash` | `i1` | looked up by hash in the table of door access types (`+0x13906E0`), its index kept in the door at `+0x105` |
| `_IS_DOOR_OPEN` | `tolerance` | `f1` | TRUE when the open ratio, without its sign, is at least 1 minus this (`+0x3CE12A0`) |
| `_CLEAR_DOOR_FLAGS_REQUEST` | `highPriority` | `b1` | the door keeps 13 layers of flag requests at `+0x40`, a higher one wins (`+0x5504C00`): TRUE is layer 8, FALSE layer 7 (`+0x3CEA910`) |
| `_CLOSE_DOOR` | `atOnce` | `b1` | bit 1 of the door's `+0x102`, as _SET_DOOR_OPEN_RATIO's: the door is there at once |
|  | `doorByte101` | `i2` | kept in the door at `+0x101`; not 0 starts another step in `+0x3AE7210` |
| `_SET_DOOR_OPEN_RATIO` | `atOnce` | `b2` | bit 1 of the door's `+0x102`: set, the door is at the ratio at once (`+0x121AC60`); not set, its kind moves it |
|  | `doorByte101` | `i3` | kept in the door at `+0x101`; not 0 starts another step in `+0x3AE7210` |
| `_SET_DOOR_RATIO_AWAY_FROM_POSITION` | `ratio` | `f1` | held to -1 to 1, the door's goal (`+0x2C181F0`) |
|  | `atOnce` | `b2` | as _SET_DOOR_OPEN_RATIO's (`+0x688910`) |
|  | `position` | `vec3` | kept in the door at `+0xF4` with the direction kind 6 |
|  | `doorByte101` | `i4` | kept in the door at `+0x101`; not 0 starts another step in `+0x3AE7210` |
| `_SET_DOOR_RATIO_TOWARDS_POSITION` | `ratio` | `f1` | held to -1 to 1, the door's goal (`+0x2C180C0`) |
|  | `atOnce` | `b2` | as _SET_DOOR_OPEN_RATIO's (`+0x3AE9720`) |
|  | `position` | `vec3` | kept in the door at `+0xF4` with the direction kind 5 |
|  | `doorByte101` | `i4` | kept in the door at `+0x101`; not 0 starts another step in `+0x3AE7210` |
| `_SET_DOOR_RATIO_CLOCKWISE` | `atOnce` | `b2` | as _SET_DOOR_OPEN_RATIO's (`+0x5BE71A0`) |
|  | `doorByte101` | `i3` | kept in the door at `+0x101`; not 0 starts another step in `+0x3AE7210` |
| `_SET_DOOR_RATIO_COUNTERCLOCKWISE` | `atOnce` | `b2` | as _SET_DOOR_OPEN_RATIO's (`+0x3CDDF90`) |
|  | `doorByte101` | `i3` | kept in the door at `+0x101`; not 0 starts another step in `+0x3AE7210` |
| `_GET_DEFAULT_DOOR_AUTOMATIC_DISTANCE` | `distanceIndex` | `i0` | 0 to 4, an index into the table of distances at `+0x63409E0`; -1.0 beyond it. Which door each entry is for is not known |

## Objects

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `CREATE_OBJECT` | `networkFlag1` | `b3` | 0 or 2 in the request (`+0x4C217D0`); with networkFlag2 also set the network layer is asked whether one more object may be made (`+0x1B3ABF0`) |
|  | `networkFlag2` | `b4` | a byte of the request; the network layer is asked only when networkFlag1 is set too (`+0x1B3ABF0`) |
|  | `requestFlag3` | `b6` | the third byte of the request (`+0x4C217D0`) |
|  | `requestValue` | `i7` | kept as a number in the request (`+0x4C217D0`) |
| `VI_CREATE_OBJECT_ASYNC` | `networkFlag1` | `b3` | as CREATE_OBJECT's (`+0x4C22070`) |
|  | `networkFlag2` | `b4` | as CREATE_OBJECT's |
|  | `requestFlag3` | `b6` | as CREATE_OBJECT's: the third byte of the request |
|  | `requestFlag4` | `b7` | the fourth byte of the request, 0 from CREATE_OBJECT |
|  | `requestValue` | `i8` | as CREATE_OBJECT's |
| `CREATE_PICKUP` | `pickupValue102` | `p5` | 0 or more: kept in the pickup at `+0x102` and in its object's pickup part at `+0x34` (`+0x3344AE0`) |
|  | `isNetworked` | `p6` | only then the network layer is asked for a place and the pickup is registered there (`+0x4C204A0`) |
|  | `pickupValue108` | `p8` | kept in the pickup at `+0x108` when not 0 |
|  | `pickupValue110` | `p9` | kept in the pickup at `+0x110`, read when its object is made (`+0x3340A00`) |
|  | `pickupValue20` | `p10` | when not 0 kept at `+0x20` of the pickup's extra record (`+0x3344DC0`) |
| `CREATE_PICKUP_ROTATE` | `flags` | `hash3` | placement flags: bit 0 is taken off and the rest combined (`+0x4C207E0`) |
|  | `pickupValue102` | `i4` | as CREATE_PICKUP's |
|  | `isNetworked` | `b6` | as CREATE_PICKUP's (`+0x4C207E0`) |
|  | `pickupValue108` | `i8` | as CREATE_PICKUP's |
|  | `pickupValue110` | `f9` | as CREATE_PICKUP's |
|  | `pickupValue20` | `i11` | as CREATE_PICKUP's |
| `_CREATE_KIT_OBJECT_ASYNC` | `rotationRadians` | `vec2` | turned into a quaternion as radians (`+0x3EB6980`) |
|  | `requestFlag` | `b3` | kept in the request at `+0x4D`, and 1 or 2 less it before that (`+0x58925A0`) |
| `_CREATE_PICKUP_OBJECT_ASYNC` | `value20` | `i20` | the field `+0x20` of the block _APPLY_PICKUP_DATA_TO_OBJECT takes too |
| `_APPLY_PICKUP_DATA_TO_OBJECT` | `value20` | `i20` | the field `+0x20` of the pickup block (NATIVES-TRACED.md) |
| `DOES_OBJECT_OF_TYPE_EXIST_AT_COORDS` | `requirePhysics` | `p5` | TRUE also asks for the found object's physics instance (`+0x38`, `+0x4C203C0`) |
| `GET_CLOSEST_OBJECT_OF_TYPE` | `networkCheck` | `p5` | TRUE first asks the network layer (its virtual `+0xE8`, the test before a networked object is made, `+0x4C20020`) |
| `GET_OBJECT_FRAGMENT_DAMAGE_HEALTH` | `countWay` | `p0` | FALSE walks the fragment's parts with `+0x5351650`, TRUE its list at `+0x170` (`+0x4C1F730`) |
|  | `excludeRootPart` | `p1` | TRUE leaves the first part out, both of the parts counted and of the number they are divided by (`+0x4C1F730`) |
| `PLACE_OBJECT_ON_GROUND_PROPERLY` | `widerGroundTypes` | `b1` | the ground probe's types: 0x20020C4 when TRUE, 4 when FALSE (`+0x1A26860`); what each bit stands for is not known |
|  | `probeFlag46` | `p1` | adds bit 46 to the ground probe's types (`+0x1A26860`) |
| `_PLACE_OBJECT_ON_GROUND_PROPERLY_DEFERRED` | `widerGroundTypes` | `b1` | queued for PLACE_OBJECT_ON_GROUND_PROPERLY, its first switch (`+0x3CE02C0`) |
|  | `probeFlag46` | `b2` | queued for PLACE_OBJECT_ON_GROUND_PROPERLY, its second switch (`+0x3CE02C0`) |
| `PREVENT_COLLECTION_OF_PORTABLE_PICKUP` | `toggle` | `p1` | sets or clears the flag of the pickup's flags (`+0x28`, `+0x4C1CFD0`) |
|  | `secondFlag` | `p2` | FALSE is flag 6 of the pickup, TRUE flag 36 (`+0x4C1CFD0`) |
| `ROTATE_OBJECT` | `targetHeading` | `f1` | radians, 0 to 2 pi; compared with the object's own heading, TRUE is returned once it is reached (`+0x4C1C990`) |
|  | `maxStep` | `f2` | radians the object turns at most in one call, the shorter way round |
|  | `unused3` | `b3` | not handed on: the worker takes three values (`+0x4C1C990`) |
| `SET_OBJECT_GLOW_IN_SAME_TEAM` | `physicsScale1D8` | `f1` | a third of it is kept in the object's physics part at `+0x1D8` (`+0x4C19C10`); nothing in it touches a glow |
| `SET_OBJECT_PHYSICS_PARAMS` | `physicsValue78` | `p2` | above -1.0 handed to the physics type's own setter (virtual `+0x78`, `+0x4C19780`) |
|  | `linearDamping` | `vec3` | its three parts go to three damping vectors in a row (`+0x70`, `+0x80`, `+0x90` of the physics type); -1.0 leaves one as it is |
|  | `angularDamping` | `vec4` | the same for the next three (`+0xA0`, `+0xB0`, `+0xC0`) |
|  | `collisionMargin` | `p9` | between 0 and 0.1, applied to the object's collision shape when that is a mesh (`+0x47C7510`) |
|  | `physicsValue98` | `p10` | above 1.0 handed to the physics type's own setter (virtual `+0x98`) |
| `_CALCULATE_OBJECT_PATH` | `pathParams` | `any1` | a struct read up to `+0x5F` (`+0x2DADCE0`) |
| `_COMPUTE_OBJECT_PATH_POINT` | `distance` | `f1` | how far along the path; the scripts pass _GET_TOTAL_PATH_LENGTH_OF_OBJECT's result (`+0x3B15D80`) |
| `_DESTROY_MOBILE_PHONE_FOR_PED` | `immediately` | `b1` | FALSE lets the ped put the phone away (`+0xD93A80`), TRUE ends the interaction itself (`+0x4C1A2F0`) |
|  | `clearValue464` | `b2` | with immediately also sets the interaction's `+0x464` to 0 |
| `_GET_FISHING_LINE_DATA` | `outData` | | three numbers of 4 bytes: the line's entity value, `+0xA0` of the line, and a length held to 0 or more (`+0x2553D20`) |
| `_GET_MODEL_EXTENSION_HASH` | `entity:Entity*` | `ref0` | the address of an entity handle (16 bytes, `+0x4C1FC70`) |
| `_SET_MODEL_EXTENSION_HASH` | `entity:Entity*` | `ref0` | the address of an entity handle (`+0x4C18940`) |
|  | `extension:Hash` | `i1` | kept at `+0x8` of the part _GET_MODEL_EXTENSION_HASH returns |
|  | `updateNow` | `b2` | another branch in `+0x1CB3070` |
| `_GET_OBJECT_ITEM_TYPE_HASH` | `entity:Entity*` | `ref0` | the address of an entity handle (`+0x4C1F6E0`) |
| `_GET_OBJECT_EFFECT_PARAM_FLOAT` | `keyHigh:Hash` | `i1` | the high half of the 64-bit key of the value in the object's effect map (`+0xA8`, `+0x4C1FBA0`) |
|  | `keyLow:Hash` | `i2` | the low half of that key |
| `_GET_OBJECT_EFFECT_PARAM_INT` | `keyHigh:Hash` | `i1` | the high half of the 64-bit key of the value in the object's effect map (`+0xA8`, `+0x4C1FAD0`) |
|  | `keyLow:Hash` | `i2` | the low half of that key |
| `_SET_OBJECT_EFFECT_PARAM_BOOL` | `keyHigh:Hash` | `i1` | the high half of the 64-bit key in the object's effect map (`+0x4C19FE0`) |
|  | `keyLow:Hash` | `i2` | the low half of that key |
| `_SET_OBJECT_EFFECT_PARAM_FLOAT` | `keyHigh:Hash` | `i1` | the high half of the 64-bit key in the object's effect map (`+0x4C19EF0`) |
|  | `keyLow:Hash` | `i2` | the low half of that key |
| `_SET_OBJECT_EFFECT_PARAM_INT` | `keyHigh:Hash` | `i1` | the high half of the 64-bit key in the object's effect map (`+0x4C19E20`) |
|  | `keyLow:Hash` | `i2` | the low half of that key |
| `_GET_PERSISTENT_HASH_ACTIVE` | `hash:Hash` | `i0` | looked up in the store of persistent hashes (`+0x4C1F1C0`) |
|  | `storeByte` | `i1` | a byte kept beside the hash |
| `_REMOVE_STORED_PROPS_FROM_ALL_ENTITIES` | `skipChecks` | `b0` | FALSE leaves entities whose slot flag is set, or a stored prop of which has it, as they are (`+0x3BFBBA0`) |
| `_REQUEST_ENTITY_PROP_STATE_UPDATE` | `propFlag5` | `b1` | bit 5 of the props' state (`+0x2B8`, `+0x4C1CAD0`) |
|  | `propFlag6` | `b2` | bit 6 of the props' state |
|  | `updateNow` | `b3` | TRUE takes one more step when `+0x3BEC260` allows it |
| `_RESET_CARRIABLE_PROPS_VISIBILITY` | `entities` | `any0` | a script array of entity handles (`+0x3C28D60`) |
| `_SC_INBOX_ADD_CATEGORY_HASHES_TO_LIST` | `inbox` | `hash0` | the inbox's id, as in the other inbox natives (`+0x4C1C620`) |
| `_SC_INBOX_CAN_CLAIM_REWARD` | `moreChecks` | `b1` | TRUE goes on with the item and unlock checks after the first says no (`+0x29314E0`) |
| `_SC_INBOX_CLEAR_NEW_MESSAGES` | `dropWay` | `b1` | picks how each queued message is let go of (`+0x323E180`) |
| `_SC_INBOX_MARK_MESSAGES` | `viewedCount` | `i1` | the first so many of the messages are also reported (`+0x4C1C3B0`) |
|  | `messages` | `any2` | a script array of 16-byte message ids |
| `_SC_INBOX_MESSAGE_HANDLE_VIEWED` | `report` | `b1` | TRUE also queues a request to the service (`+0x323E980`) |
|  | `requestTime` | `i2` | handed to that request; the game itself uses 5000 (`+0x4C1C3B0`) |
| `_SC_INBOX_RETRIEVE_MESSAGE_AT_INDEX` | `skipTexts` | `b3` | FALSE also fills in the four texts at `+0x10` to `+0x28` of outMessage (`+0x4C1BF80`) |
| `_SET_ENABLE_EXTRA_OBJECT_FLAGS` | `toggle` | `b0` | written as it is into the three objects the switch covers (`+0x3CDDF20`) |
| `_SET_OBJECT_TARGETTABLE_FOCUS` | `toggle` | `p1` | bit 7 of the object's targeting part, which is made for it when TRUE (`+0x4C195E0`) |
|  | `focusFlag` | `p2` | handed on beside it (`+0x12B3C60`) |
| `_TRY_GET_OBJECT_GUID` | `outGuid:InventoryGuid*` | `outGuid` | 16 bytes, the id at `+0x2010` of the object's item part (`+0x4A99350`) |

## Entities: position, health and attachment

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `SET_ENTITY_COLLISION` | `toggle` | `b1` | the switch itself: FALSE sets the bit 'no collision' (21 of `+0x234`) and calls the entity's own way to take it off (`+0x3C27BA0`) |
|  | `collisionOption2` | `toggle` | the second switch; on an object with physics FALSE skips a step (`+0x3C27BA0`) |
|  | `collisionOption3` | `keepPhysics` | handed to the entity's own setter as its first value (virtual `+0x148`) |
| `SET_ENTITY_COORDS` | `vehicleGroundProbe` | `f6` | vehicles only: both reach values of the probe that puts the vehicle on the ground (`+0x1E18E4C`); -1.0 in every script |
| `SET_ENTITY_COORDS_NO_OFFSET` | `vehicleGroundProbe` | `f5` | as SET_ENTITY_COORDS's |
| `_SET_ENTITY_COORDS_AND_HEADING` | `vehicleGroundProbe` | `f5` | as SET_ENTITY_COORDS's (`+0x5C30320`) |
| `_SET_ENTITY_COORDS_AND_HEADING_NO_OFFSET` | `warp` | `p6` | a jump: the kinematic target is dropped (`+0x53ECC10`) and the matrix of the last step set to the new one (`+0x1B74440`) |
|  | `vehicleGroundProbe` | `f5` | as SET_ENTITY_COORDS's |
| `_SET_ENTITY_COORDS_AND_HEADING_NO_OFFSET_DEFERRED` | `xAxis` | `b3` | queued for _SET_ENTITY_COORDS_AND_HEADING_NO_OFFSET, its first switch (`+0x58C0830`) |
|  | `warp` | `b4` | queued for the same native's second switch |
|  | `vehicleGroundProbe` | `f5` | queued for the same native's last value |
| `_SET_ENTITY_COORDS_NO_OFFSET_DEFERRED` | `xAxis` | `b2` | queued for SET_ENTITY_COORDS_NO_OFFSET, its first switch (`+0x58D0740`) |
|  | `yAxis` | `b3` | queued for its second switch (the jump, see _SET_ENTITY_COORDS_AND_HEADING_NO_OFFSET's warp) |
|  | `zAxis` | `b4` | queued for its third switch |
|  | `vehicleGroundProbe` | `f5` | queued for its last value |
| `SET_ENTITY_ROTATION` | `warp` | `p5` | the last value of the entity's own set-matrix call (virtual `+0x170`, `+0x5270110`), where the coordinate natives hand their jump |
| `_SET_ENTITY_ROTATION_PARALLEL_TO_LINE` | `warp` | `p7` | the same value of the same call (`+0x3C25EC0`) |
| `_SET_ENTITY_KINEMATIC_TARGET` | `quaternionX` | `f2` | the four make the target's quaternion, normalised (`+0x3C26490`) |
|  | `quaternionY` | `f3` | its second part |
|  | `quaternionZ` | `f4` | its third part |
|  | `quaternionW` | `f5` | its fourth part |
|  | `targetValue40` | `f6` | kept with the target at `+0x40` (`+0x2897C0`); 0 in the scripts |
| `SET_ENTITY_HEALTH` | `keepProtected` | `b3` | with health 0 and TRUE a ped whose protection holds is left alone (`+0x3C273D0`) |
|  | `healthOption4` | `b4` | handed to `+0x4BEFAE0`, switched off when keepProtected applies; there it guards the step down to a lower health |
| `GET_ENTITY_HEIGHT_ABOVE_GROUND` | `includeWater` | `b1` | TRUE takes the water's surface when that is above the ground (`+0x2084E30`) |
| `PLACE_ENTITY_ON_GROUND_PROPERLY` | `longGroundProbe` | `p1` | objects only: TRUE sets a value of the ground probe to 100.0 (`+0x1A26860`) |
| `_PLACE_ENTITY_ON_GROUND_PROPERLY_DEFERRED` | `longGroundProbe` | `b1` | queued for PLACE_ENTITY_ON_GROUND_PROPERLY (`+0x588D8B0`) |
| `FORCE_ENTITY_AI_AND_ANIMATION_UPDATE` | `updateWay` | `p1` | objects: also bit 3 of `+0x211`; vehicles: bit 1 of `+0x1C0` instead of bit 0 (`+0x3C32890`) |
| `APPLY_FORCE_TO_ENTITY` | `unused12` | `p12` | the worker takes it and never reads it (`+0x3C36D50`) |
|  | `scaleByTimeStep` | `p13` | TRUE multiplies the force by the frame's time step (`+0x3C36D50`) |
| `APPLY_FORCE_TO_ENTITY_CENTER_OF_MASS` | `applyToChildren` | `p8` | TRUE does the same to every entity attached below it (`+0x3C2B200`) |
| `_LAUNCH_ENTITY_TOWARDS_COORD` | `angleDegrees` | `f2` | held to -89 to 89 and turned into radians (`+0x3C2B040`) |
| `ATTACH_ENTITY_TO_ENTITY` | `attachFlag` | `p9` | attachment flag 0x20 when a ped is attached to something else than a ped, 0x10 otherwise (`+0x3C36900`) |
| `ATTACH_ENTITY_TO_ENTITY_PHYSICALLY` | `args` | `p18` | a struct of 0x60 bytes: the other entity at `+0x8`, offsets from `+0x18`, the bones at `+0x48` and `+0x50`, the rotation order at `+0x4C` (`+0x5DAB340`) |
| `SET_OBJECT_AS_NO_LONGER_NEEDED` | `object:Entity*` | `object` | the address of an entity handle (16 bytes), cleared (`+0x1556AA0`) |
| `SET_PED_AS_NO_LONGER_NEEDED` | `ped:Entity*` | `ped` | the address of an entity handle, cleared (`+0x1556AA0`) |
| `SET_VEHICLE_AS_NO_LONGER_NEEDED` | `vehicle:Entity*` | `vehicle` | the address of an entity handle, cleared (`+0x1556AA0`) |
| `_SET_ENTITY_AS_MISSION_ENTITY_DEFERRED` | `bScriptHostObject` | `b1` | queued for SET_ENTITY_AS_MISSION_ENTITY, its first switch (`+0x3CDDDF0`) |
|  | `bGrabFromOtherScript` | `b2` | queued for its second switch |
| `_ENSURE_ENTITY_IS_HIGH_PRIORITY` | `toggle` | `b1` | bit 0 of the entity's priority part, which is made for it when TRUE (`+0x3C344D0`) |
|  | `clearPriorityFlag1` | `b2` | TRUE clears bit 1 of the same byte, FALSE sets it |
| `_GET_HEADING_OF_ENTITY_BONE` | `fromDrawnSkeleton` | `p2` | peds: TRUE takes the bone from the copy kept per drawn frame (`+0x3C2D9C0`) |
|  | `rotationOrder` | `p3` | the switch of the quaternion to angles (`+0x5EFB3E0`), as GET_ENTITY_ROTATION's |
| `_GET_LAST_DRAWN_ROTATION_OF_ENTITY_BONE` | `fromDrawnSkeleton` | `b2` | TRUE takes the bone from the copy kept per drawn frame (`+0x3C2E8C0`) |
|  | `rotationOrder` | `i3` | the switch of the quaternion to angles (`+0x5EFB3E0`) |
| `_BREAK_ENTITY_FRAGMENT_AT_BONE` | `breakOption` | `b2` | TRUE goes on where the part has no joint of its own to break (`+0x3C364B0`) |

## Entities: damage and sight

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_GET_ALL_ENTITIES_THAT_DAMAGED_ENTITY` | `maxAgeMs` | `i2` | only damage at most this old; 0 for any (`+0x4BEC130`) |
|  | `outEntities` | | gets a script array the game makes |
| `_GET_LAST_DAMAGE_AMOUNT_BY_TYPE` | `maxAgeMs` | `i2` | only damage at most this old; 0 for any (`+0x5A79980`) |
| `_GET_LAST_AMOUNT_OF_DAMAGE_FROM_ENTITY` | `outDamageType:Hash*` | `ref2` | the hash _GET_LAST_DAMAGE_AMOUNT_BY_TYPE compares its damageType with (`+0x19DA0`) |
| `HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY` | `includeDrivenVehicle` | `p2` | TRUE also counts damage by the vehicle otherEntity drove (`+0x20844C0`) |
|  | `includeLinkedEntity` | `p3` | TRUE also counts damage by the entity kept at `+0x8E8` of a ped's vehicle part, whose own ped it must be |
| `_IS_ENTITY_LAST_DAMAGED_BY_ENTITY` | `includeDrivenVehicle` | `b2` | TRUE also counts the vehicle otherEntity drove, and damage of type 0x11 (`+0x2083F10`) |
|  | `includeLinkedEntity` | `b3` | as HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY's |
| `_HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY_WITH_DAMAGE_TYPE` | `maxAgeMs` | `i3` | only damage at most this old; 0 for any (`+0x130C980`) |
|  | `includeDrivenVehicle` | `b4` | TRUE also counts damage by the vehicle otherEntity drove (`+0x3C2D5B0`) |
|  | `includeLinkedEntity` | `b5` | as HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY's |
| `_HAS_ENTITY_BEEN_DAMAGED_BY_ANY_OF_TYPE` | `damageClass` | `i2` | 1 is damage kind 2 alone, 2 the kinds 9, 10 and 17, 3 the kinds 2, 3, 4, 6, 7, 8 and 12 (`+0x32ED4C8`) |
| `HAS_ENTITY_CLEAR_LOS_TO_COORD` | `losFlag24Off` | `b2` | FALSE adds 0x1000000 to the probe's flags (`+0x3C2D580`) |
| `HAS_ENTITY_CLEAR_LOS_TO_ENTITY` | `losFlag24Off` | `b2` | FALSE adds 0x1000000 to the probe's flags (`+0x3C2D500`) |
| `IS_ENTITY_AT_COORD` | `drawDebug` | `p7` | TRUE hands the box to the debug drawing (`+0x29E2030`); the answer is the same |
|  | `checkHeight` | `p8` | TRUE compares the height too (`+0x3C2C650`) |
| `IS_ENTITY_AT_ENTITY` | `drawDebug` | `p5` | TRUE hands the box to the debug drawing (`+0x29E2030`); the answer is the same |
|  | `checkHeight` | `p6` | TRUE compares the height too (`+0x3C2C650`) |
| `IS_ENTITY_IN_AREA` | `drawDebug` | `p7` | TRUE hands the box to the debug drawing (`+0x29E2030`); the answer is the same |
|  | `checkHeight` | `p8` | TRUE compares the height too (`+0x3C2C650`) |
| `_GET_ENTITY_COLLIDING_ENTITY` | `outModel` | `ref2` | the 64-bit model key of the entity it touches (`+0x60` of its model, `+0x2085090`), 0 without one |

## Model hides and swaps

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `CREATE_MODEL_HIDE` | `swapFlag4` | `b3` | bit 4 of the record's flags; TRUE also gathers a list for the box around it (`+0x2761770`) |
|  | `lazy` | `p5` | TRUE only registers it; FALSE also applies it at once to what stands there (`+0x3C35990`) |
| `CREATE_MODEL_HIDE_EXCLUDING_SCRIPT_OBJECTS` | `swapFlag4` | `p5` | goes where CREATE_MODEL_HIDE's swapFlag4 goes; this native has no lazy switch (`+0x3C35A10`) |
| `CREATE_MODEL_SWAP` | `swapFlag4` | `p6` | goes where CREATE_MODEL_HIDE's swapFlag4 goes (`+0x3C358A0`) |
| `REMOVE_MODEL_HIDE` | `lazy` | `p5` | FALSE puts what stands there back at once, TRUE only ends the record (`+0x2762220`) |
| `REMOVE_MODEL_SWAP` | `lazy` | `p6` | FALSE puts what stands there back at once, TRUE only ends the record (`+0x2762220`) |

## Lists, carried things, owners and interactions

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_ADD_ENTITY_TO_CARRIABLE_ENTITY_LIST` | `listValue` | `i2` | kept with the entry (`+0x40D4200`) |
| `_REMOVE_ENTITY_FROM_CARRIABLE_ENTITY_LIST` | `extraStep` | `b2` | TRUE also calls `+0x40D3810` for the entry |
| `_GET_CARRIABLE_ENTITY_LIST_FROM_PED` | `type` | `i1` | only things of this type (`+0x1E85D0`) |
|  | `slot` | `hash2` | looked up in the attach slots (`+0x81AC0`); 0 for all |
| `_REMOVE_ATTACHED_ENTITIES_OF_TYPE` | `allSlots` | `b2` | TRUE takes the things of every slot and leaves slot unread (`+0x3C29E20`) |
|  | `slot:Hash` | `i3` | looked up in the attach slots (`+0x81AC0`) |
| `_QUERY_ENTITY_ATTACHED_AT_SLOT` | `outAttachment` | `outEntity` | 0x28 bytes: the slot's key, the entity handle at `+0x4`, the item id at `+0x14`, a number at `+0x24` (`+0x130D330`) |
| `_DELETE_CARRIABLE` | `entity:Entity*` | `entity` | the address of an entity handle, cleared (`+0x3C35470`) |
| `_RELEASE_CARRIABLE_ENTITY` | `entity:Entity*` | `ref0` | the address of an entity handle (`+0x3C2A1F0`) |
|  | `evenRecent` | `b1` | FALSE leaves out an entity that is in the game's short lists of recent ones (`+0x9A2540`) |
| `_GET_IS_CARRIABLE_ENTITY_BLOCKED` | `includeFlag23` | `b1` | TRUE also counts bit 23 of the entity's `+0x10` (`+0x3C2EC20`) |
| `GET_CARRIABLE_FROM_ENTITY` | `recordByte` | `i1` | 0 returns the byte at `+0x5C` of the compound's record, 1 the one at `+0x5D`, others 0 (`+0x2AFB200`) |
| `_GET_MATCHING_ENTITIES_IN_SCRIPT_AREA` | `modelKey` | `any4` | the model key, as GET_MATCHING_ENTITIES's (`+0x1DB0860`) |
|  | `modelName` | `str5` | text hashed when given, as GET_MATCHING_ENTITIES's |
| `GET_MATCHING_ENTITIES` | `flags` | `p3` | bit 0 leaves the volume out, bit 1 asks for entities outside the lists of the volume (`+0x5B81710`) |
|  | `name` | `p5` | text hashed (`+0x4FC2180`) and compared with each entity's; 0 for all |
| `_GET_ENTITIES_NEAR_POINT` | `entityType` | `p5` | 1, 2 or 3: an entry of the table of entity masks at `+0x6536C30` (`+0x1331700`) |
| `_GET_ALL_ENTITIES_WITH_TAG` | `setKey:Hash64` | `any1` | a 64-bit key looked up in the store of tag lists (`+0xC27880`) |
|  | `entityTypes` | `i2` | bits: 1 peds, 2 vehicles, 4 objects, 8 the rest (`+0x2084880`) |
|  | `filter` | `ref3` | a script callback asked for each entity, 0 for none (`+0x3C32140`) |
| `_GET_NUMBER_OF_ENTITIES_WITH_TAG` | `entityTypes` | `i1` | bits: 1 peds, 2 vehicles, 4 objects, 8 the rest (`+0x2084880`) |
|  | `filter` | `ref2` | a script callback asked for each entity, 0 for none (`+0x3C2E2C0`) |
| `_GET_OWNED_ENTITY` | `ownershipKind` | `i1` | the low 7 bits of the owned entry's kind (`+0x20847D0`); the scripts pass 2 |
|  | `ownershipFlag40` | `b2` | adds 0x40 to that kind |
| `_REMOVE_PARTICLE_FX_FROM_OWNED_ENTITY` | `ownershipKind` | `i1` | the owned entry's kind, as _GET_OWNED_ENTITY's (`+0x40B2630`) |
|  | `ownershipFlag40` | `b2` | as _GET_OWNED_ENTITY's |
| `_SET_ENTITY_OWNER` | `owner` | | a struct: the owner's entity handle at `+0x8`, then numbers up to `+0x30`, the last in minutes (`+0x18CFF50`) |
| `_GET_FACTION_STANDING_FOR_ENTITY` | `usePosition` | `b3` | TRUE takes the entity's position into account, FALSE none (`+0x155A4E0`) |
| `_HAS_ENTITY_CRIMES_FOR_FACTION` | `usePosition` | `b2` | TRUE takes the entity's position into account, FALSE none (`+0x5DAACE0`) |
| `_GET_LIST_ENTRY_OF_FACTION` | `outEntry` | | 0x1C bytes: the index, then three 8-byte values (`+0x3C2E690`) |
| `_SET_ENTITY_INTERACTION_ENABLED` | `secondSwitches` | `b3` | TRUE takes the entity's second set of switches (`+0x108`) instead of the first (`+0x10`, `+0x1500BB0`) |
| `_SET_ENTITY_INTERACTION_VARIANT` | `interactionFlag13` | `b2` | bit 13 of the entity's interaction flags (`+0x180`, `+0x3C26A20`) |
| `_SET_ENTITY_THREAT_TIER` | `alsoBaseTier` | `p2` | TRUE also writes the tier at `+0x84` (`+0x3C25A30`) |
| `_GET_INTERACTION_POINT_COORDS` | `outCoords:Vector3*` | `ref2` | the point's place, or the middle of its box (`+0x3C2F2D0`) |
|  | `outBoxSize:Vector3*` | `ref3` | half the box of the point's part (`+0x55CFD30`); not a number for a plain point |
|  | `outIsBox:BOOL*` | `ref4` | 1 when the point is a box, 0 for a plain point |
| `_GET_INTERACTION_POINT_TRANSFORM` | `transformWay` | `b4` | FALSE works from the point's own bone (`+0x3C2ECE0`) |
| `_GET_INFO_FOR_ITEM_ON_ENTITY` | `outAmount` | `ref1` | the number at `+0x1030` of the entity's item part (`+0x20A1880`) |
|  | `outGuid:InventoryGuid*` | `any2` | the item's 16-byte id, at `+0x1038` of the same part |
| `_SET_EXTRA_ITEM_FOR_CARRIABLE` | `item` | | a struct of 0x28 bytes: six keys and numbers (`+0x3C25640`) |
| `_SET_EXTRA_ITEM_FOR_ENTITY` | `itemCount` | `i2` | kept with the item at `+0x528`, and at `+0x540` when higher (`+0x1BDFE70`) |
|  | `item` | | a struct of 0x30 bytes: six keys and numbers, bit flags at `+0x2C` (`+0x3C25270`) |
| `_SYNC_GET_DATA_AT_ENTITY_INDEX` | `outGuid` | `outData` | the 16-byte id of the entry (`+0x447B240`) |
| `_SYNC_GET_REGISTERED_ENTITY_BY_KEY` | `outEntity:Entity*` | `outEntity` | gets the entity's handle (`+0x20F3050`) |
|  | `key` | | the address of a 64-bit key, as _LOAD_GUID_ASSET returns it |
| `_SYNC_GET_REGISTERED_ENTITY_FROM_GUID` | `outEntity:Entity*` | `outEntity` | gets the entity's handle (`+0x101C3A0`) |
|  | `guid` | | the address of a 16-byte id |
| `_PIN_MAP_ENTITY_BY_GUID` | `pinValue` | `vec1` | 16 bytes kept beside the entity in the pin (`+0x2762EE0`) |
|  | `pinKind` | `i2` | a number kept in the pin (`+0x5879910`) |

## Entities: looks, routes and screens

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_CREATE_FOOTPATH_TRAIL` | `trailValue1` | `p3` | handed to the trail's maker and kept in its record (`+0x3388080`) |
|  | `trailValue2` | `p4` | the record's second value |
|  | `trailFlag` | `p5` | the record's flag |
|  | `trailValue3` | `p6` | the record's third value |
|  | `trailValue4` | `p7` | the record's fourth value |
|  | `trailValue5` | `p8` | the record's fifth value |
|  | `trailRate` | `p9` | 1000 divided by it is used when it is not 0 (`+0x27877C0`) |
|  | `trailStart` | `p10` | TRUE starts from the entity's own point (`+0x5380A80`) |
| `_GET_GALLERY_PHOTO_TEXTURE_NAME` | `secondTextures` | `b1` | TRUE takes the names 1024 further on (`+0x28BF990`) |
| `_GET_LAST_END_POINT_OF_ROUTE_IN_GPS_SLOT` | `distance` | `any1` | the address of a distance along the route; below 0 it counts from the end (`+0x2A77950`) |
|  | `outCoords:Vector3*` | `any2` | the route's place there |
|  | `outDirection:Vector3*` | `any3` | the way the route goes there, of length 1 |
|  | `routeFlag` | `i4` | only bit 0 is read (`+0x3C2E7E0`) |
| `_GET_NORMALIZED_SCREEN_SIZE_OF_ENTITY` | `outSize` | | two numbers of 4 bytes, width and height (`+0x3C2E5E0`) |
| `_GET_RENDERTARGET_HASH_OF_MAP_ENTITY` | `targetIndex` | `i1` | 0 to 3, else 0 is returned (`+0x3C2DDF0`) |
| `_SET_ANIMPOSTFX_ATTACH_VOLUME` | `attachKind` | `i1` | a byte kept in the effect's record (`+0x29115A0`) |
|  | `attachHandle` | `i2` | a number kept beside it |
| `_SET_ANIMPOSTFX_POSITION` | `positionValue` | `f2` | kept in the effect's record after the place (`+0x28DFCF0`) |
|  | `positionFlag1` | `b3` | a byte after that |
|  | `positionFlag2` | `b4` | picks the effect's record and is kept in it |
|  | `positionFlag3` | `b5` | a byte after that |
|  | `positionFlag4` | `b6` | the last switch of the native |
| `_SET_ANIMPOSTFX_TRANSITION_PARAMS` | `transitionValue` | `f3` | kept in the effect's record at `+0x30` (`+0x2911910`) |
| `_SET_ATMOSPHERE_TIMECYCLE_PARAM` | `layer:Hash` | `i0` | looked up by hash in the atmosphere's table (`+0x494D20`) |
| `_SET_BINK_MOVIE_FROM_HASH` | `movieOption1` | `b1` | kept in the request at `+0xA` (`+0x3A15F00`) |
|  | `movieOption2` | `b2` | handed to the movie's request (`+0x3C284A0`) |
|  | `movieValue3` | `i3` | handed to the movie's request |
|  | `movieOption4` | `b4` | handed to the movie's request |
|  | `movieValue5` | `f5` | used once the movie is made; a whole number turned into a float in the scripts |
| `_SET_ENTITY_BINK_MOVIE_AUDIO` | `volume` | `f2` | decibels, held to -100 to 100 and then to at most 0 (`+0x1745E00`) |
|  | `absolute` | `b3` | FALSE adds it to the movie's own volume |
| `_SET_ENTITY_MASK_PARAMS` | `maskValue1` | `f0` | kept at `+0x7B94444` (`+0x28EBCE0`) |
|  | `maskValue2` | `f1` | kept at `+0x7B94448` |
|  | `maskValue3` | `f2` | kept at `+0x7B9444C` |
|  | `maskValue4` | `f3` | kept at `+0x7B94450` |
|  | `maskValue5` | `f4` | kept at `+0x7B94454` |
| `_SET_ENTITY_RENDER_TARGETS` | `targetIds` | `any1` | a script array of numbers, one a target (`+0x3C24720`) |
|  | `secondIds` | `any3` | a script array of numbers beside it |
|  | `thirdIds` | `any4` | a script array of numbers beside it |
|  | `count` | `i5` | how many entries of the three arrays are used |
|  | `targetFlag1` | `b6` | kept in each entry |
|  | `targetFlag2` | `b7` | kept in each entry |
| `_SET_LIQUID_LEVEL_FOR_ENTITY` | `level` | `f1` | kept in the entity's liquid part at `+0x8C` (`+0x3C24BD0`) |
|  | `liquidValue90` | `f2` | kept beside it at `+0x90` |
| `_SET_MATERIAL_VECTOR_FOR_ENTITY` | `componentIndex` | `i1` | which of the ped's or object's looks (`+0x3C24930`) |
|  | `variable:Hash` | `i2` | the material's value of this name, of the vector kind (`+0x4DA2D90`) |
