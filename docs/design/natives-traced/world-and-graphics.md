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
|  | `doorFlags` | `i2` | bits kept in the door at `+0x101`: with any of them a door found at least 0.1 open goes over to motion state 2 (`+0x3AE7210`), 0x10 and 0x80 have a use of their own (`+0x3AEDDA0`, `+0x3AE1EE0`); the scripts pass 2 |
| `_SET_DOOR_OPEN_RATIO` | `atOnce` | `b2` | bit 1 of the door's `+0x102`: set, the door is at the ratio at once (`+0x121AC60`); not set, its kind moves it |
|  | `doorFlags` | `i3` | bits kept in the door at `+0x101`: with any of them a door found at least 0.1 open goes over to motion state 2 (`+0x3AE7210`), 0x10 and 0x80 have a use of their own (`+0x3AEDDA0`, `+0x3AE1EE0`); the scripts pass 2 |
| `_SET_DOOR_RATIO_AWAY_FROM_POSITION` | `ratio` | `f1` | held to -1 to 1, the door's goal (`+0x2C181F0`) |
|  | `atOnce` | `b2` | as _SET_DOOR_OPEN_RATIO's (`+0x688910`) |
|  | `position` | `vec3` | kept in the door at `+0xF4` with the direction kind 6 |
|  | `doorFlags` | `i4` | bits kept in the door at `+0x101`: with any of them a door found at least 0.1 open goes over to motion state 2 (`+0x3AE7210`), 0x10 and 0x80 have a use of their own (`+0x3AEDDA0`, `+0x3AE1EE0`); the scripts pass 2 |
| `_SET_DOOR_RATIO_TOWARDS_POSITION` | `ratio` | `f1` | held to -1 to 1, the door's goal (`+0x2C180C0`) |
|  | `atOnce` | `b2` | as _SET_DOOR_OPEN_RATIO's (`+0x3AE9720`) |
|  | `position` | `vec3` | kept in the door at `+0xF4` with the direction kind 5 |
|  | `doorFlags` | `i4` | bits kept in the door at `+0x101`: with any of them a door found at least 0.1 open goes over to motion state 2 (`+0x3AE7210`), 0x10 and 0x80 have a use of their own (`+0x3AEDDA0`, `+0x3AE1EE0`); the scripts pass 2 |
| `_SET_DOOR_RATIO_CLOCKWISE` | `atOnce` | `b2` | as _SET_DOOR_OPEN_RATIO's (`+0x5BE71A0`) |
|  | `doorFlags` | `i3` | bits kept in the door at `+0x101`: with any of them a door found at least 0.1 open goes over to motion state 2 (`+0x3AE7210`), 0x10 and 0x80 have a use of their own (`+0x3AEDDA0`, `+0x3AE1EE0`); the scripts pass 2 |
| `_SET_DOOR_RATIO_COUNTERCLOCKWISE` | `atOnce` | `b2` | as _SET_DOOR_OPEN_RATIO's (`+0x3CDDF90`) |
|  | `doorFlags` | `i3` | bits kept in the door at `+0x101`: with any of them a door found at least 0.1 open goes over to motion state 2 (`+0x3AE7210`), 0x10 and 0x80 have a use of their own (`+0x3AEDDA0`, `+0x3AE1EE0`); the scripts pass 2 |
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
|  | `lethalAsDamage` | `b4` | TRUE: a health under the ped's limit for being incapacitated is not set but dealt as damage by entityKilledBy (`+0x4BEFAE0`, through `+0x2B836F0` as APPLY_DAMAGE_TO_PED's); FALSE only sets the number. Switched off when keepProtected applies |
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
| `_SYNC_GET_DATA_AT_ENTITY_INDEX` | `outGuid:InventoryGuid*` | `outData` | the 16-byte id of the entry (`+0x447B240`) |
| `_SYNC_GET_REGISTERED_ENTITY_BY_KEY` | `outEntity:Entity*` | `outEntity` | gets the entity's handle (`+0x20F3050`) |
|  | `key` | | the address of a 64-bit key, as _LOAD_GUID_ASSET returns it |
| `_SYNC_GET_REGISTERED_ENTITY_FROM_GUID` | `guid:InventoryGuid*` | `guid` | 16 bytes read whole (`+0x4465828`) |
|  | `outEntity:Entity*` | `outEntity` | gets the entity's handle (`+0x101C3A0`) |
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
|  | `trailSpeed` | `p9` | metres a second: each part of the trail gets the time the way to it takes at this speed (1000 ms by it, times the distance, `+0x27877C0`); 0 gives all of it at once |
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
| `_SET_BINK_MOVIE_FROM_HASH` | `alwaysNew` | `b1` | FALSE gives back the slot of a movie of this hash that is already there, TRUE always asks for a new one (`+0x3A15F00`) |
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
|  | `thirdIds:Any*` | `any4` | a script array of numbers beside it |
|  | `count` | `i5` | how many entries of the three arrays are used |
|  | `targetFlag1` | `b6` | kept in each entry |
|  | `targetFlag2` | `b7` | kept in each entry |
| `_SET_LIQUID_LEVEL_FOR_ENTITY` | `level` | `f1` | kept in the entity's liquid part at `+0x8C` (`+0x3C24BD0`) |
|  | `liquidValue90` | `f2` | kept beside it at `+0x90` |
| `_SET_MATERIAL_VECTOR_FOR_ENTITY` | `componentIndex` | `i1` | which of the ped's or object's looks (`+0x3C24930`) |
|  | `variable:Hash` | `i2` | the material's value of this name, of the vector kind (`+0x4DA2D90`) |

## Bullets and occupied places

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `SHOOT_SINGLE_BULLET_BETWEEN_COORDS` | `bulletFlag1` | `p7` | bit 1 of the shot's flags, FIRE_SINGLE_BULLET's byte `+0x5C` (`+0x3EB3A90`) |
|  | `bulletFlag12` | `p13` | 0x1000 of the shot's flags, FIRE_SINGLE_BULLET's byte `+0x5E` |
| `SHOOT_SINGLE_BULLET_BETWEEN_COORDS_IGNORE_ENTITY` | `bulletFlag1` | `p7` | bit 1 of the shot's flags (`+0x3EB3A90`) |
|  | `speed` | `f7` | the same place as SHOOT_SINGLE_BULLET_BETWEEN_COORDS's speed, FIRE_SINGLE_BULLET's `+0x28` |
|  | `secondEntity` | `p14` | FIRE_SINGLE_BULLET's entity at `+0x3C`, used when not 0 |
| `SHOOT_SINGLE_BULLET_BETWEEN_COORDS_IGNORE_ENTITY_NEW` | `bulletFlag1` | `p7` | bit 1 of the shot's flags (`+0x3EB3A90`) |
|  | `bulletFlag12` | `p14` | 0x1000 of the shot's flags |
|  | `bulletOption3` | `p15` | the third of the bytes FIRE_SINGLE_BULLET takes from `+0x5E` on (`+0x3EB4160`) |
|  | `bulletOption4` | `p17` | the byte after it |
|  | `secondEntity` | `p20` | FIRE_SINGLE_BULLET's entity at `+0x3C`, used when not 0 |
| `IS_AREA_OCCUPIED` | `checkBuildings` | `b2` | entity type 1 of the search's types, before vehicles (2) and peds (3) (`+0x3EA00E0`) |
|  | `checkObjects` | `b5` | entity type 4 of the search's types |
|  | `searchFlag` | `b6` | the search's second set of flags is 2 or 0 (`+0x637630`) |
|  | `ignoreEntity` | `entity` | the one entity that doesn't count (`+0x3EA01D0`) |
|  | `ignoreDeadPeds` | `b8` | TRUE leaves out peds that are dead or dying (`+0x3EA01D0`) |
| `IS_POSITION_OCCUPIED` | `checkBuildings` | `p4` | entity type 1 of the search's types, before vehicles (2) and peds (3) (`+0x3EA00E0`) |
|  | `checkObjects` | `p7` | entity type 4 of the search's types |
|  | `searchFlag` | `p8` | the search's second set of flags is 2 or 0 (`+0x637630`) |
|  | `ignoreDeadPeds` | `p10` | TRUE leaves out peds that are dead or dying (`+0x3EA01D0`) |
| `GET_COORDS_OF_PROJECTILE_TYPE_WITHIN_DISTANCE` | `onlySlow` | `p4` | TRUE only finds a projectile slower than half a metre a second (`+0x3EB0380`) |
| `GET_PROJECTILE_OF_PROJECTILE_TYPE_WITHIN_DISTANCE` | `outProjectile:Entity*` | `outProjectile` | gets the projectile's entity handle |
|  | `onlySlow` | `p5` | TRUE only finds a projectile slower than half a metre a second (`+0x3EB0380`) |
| `HAS_BULLET_IMPACTED_IN_BOX` | `hitOption1` | `b1` | a switch of the search (`+0x2865C10`); with both on the answer is FALSE at once |
|  | `hitOption2` | `b2` | the switch beside it |
|  | `outHitValue1` | `ref3` | the first half of the hit's 8-byte key, -1 without a hit (`+0x4C08520`) |
|  | `outHitValue2` | `ref4` | the second half of that key |
|  | `outHitValue3` | `ref5` | a number beside it, -1 without a hit |
|  | `outHitValue4` | `ref6` | a number beside it, 0 without a hit |
| `_GET_NUMBER_OF_BULLETS_IMPACTED_ENTITY` | `countWay` | `p1` | TRUE only counts when one of the game's checks allows it (`+0x3EB0BB0`) |
|  | `skipSecondList` | `p2` | FALSE also goes through the list counted at `+0x7643440` |
| `GET_LINE_PLANE_INTERSECTION` | `lineStart` | `vec0` | the line's start (`+0x3EB96B0`) |
|  | `lineEnd` | `vec1` | the line's end; the direction is lineEnd minus lineStart |
|  | `planePoint` | `vec2` | a point of the plane: its product with the normal is the plane's distance |
|  | `planeNormal` | `vec3` | the plane's normal |

## Weather, map states, areas and events

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `SET_WEATHER_TYPE` | `changeNow` | `p1` | TRUE changes the weather at once (`+0x3E950F0`); read only without a transition |
|  | `persist` | `p2` | TRUE also keeps the type as the one the game stays at (`+0xAB461CC`), which CLEAR_WEATHER_TYPE_PERSIST takes back |
|  | `weatherFlag` | `b5` | goes with a change at once: bit 0 is kept at `+0xAB461AC` (`+0x2371E60`) |
|  | `dryGround` | `p5` | TRUE sets the ground's wetness, which rises while it rains, and the puddle level to 0 (`+0xAB46220`, `+0xAB4622C`; `+0xD74BF0` moves both) |
| `SET_RANDOM_WEATHER_TYPE` | `onlyAllowed` | `p0` | TRUE steps on until a type passes the game's check (`+0x181CBA0`) |
| `_GET_FORCED_WEATHER` | `overrideWeather` | `p1` | the hash of the type at `+0xAB461B0`, 0 without one (`+0x3EAF180`) |
| `REMOVE_POP_MULTIPLIER_SPHERE` | `sendToOthers` | `b1` | in a networked game TRUE also sends the removal (`+0x3E99D10`) |
| `_ADD_MAP_STATE_REQUEST` | `location:Hash` | `i0` | the location's hash, the request's key (`+0x2AD6270`); _GET_ACTIVE_MAP_STATE takes the same |
|  | `requestId:Hash` | `i1` | the request's own hash, so that it can be taken back |
|  | `priority` | `i3` | the highest wins: the request takes over when none has more |
|  | `applyNow` | `b4` | TRUE applies the state at once even when it isn't the highest (`+0x5525590`) |
|  | `requestFlag19` | `b5` | a byte of the request (`+0x19`) |
|  | `durationSeconds` | `f6` | above 0 the request ends after so many seconds |
|  | `realMinutes` | `i7` | not 0: the request ends so many minutes from now by the real clock (`+0x3C21550`: times 60 on the seconds since 1970) |
| `_GET_ACTIVE_MAP_STATE` | `location:Hash` | `i0` | looked up in the map states (`+0x9381E0`) |
| `_ADD_SCRIPT_AREA_SETTINGS` | `settings` | | a struct the game reads by its class (`+0x4ABDD40`) |
| `_ADD_SHAPE_TO_SCRIPT_AREA` | `shape` | | a shape object, as _CREATE_SCRIPT_AREA takes (`+0x3C214B0`) |
| `_CREATE_SCRIPT_AREA` | `nameHash:Hash` | `i0` | kept in the area at `+0x10` and `+0x14` (`+0x3C20CF0`); 0 for none |
| `_ADJUST_COORD_TO_GROUND` | `coords:Vector3*` | `coords` | read, and its z set to 1.5 above the ground found under it (`+0x44F8220`) |
| `_ATTACH_SCRIPT_AREA_TO_ENTITY` | `attachFlag64` | `b3` | kept in the attachment at `+0x64` (`+0x18B3210`) |
|  | `attachFlag65` | `b4` | kept in the attachment at `+0x65` |
|  | `boneIndex` | `i5` | the entity's bone, -1 for the entity itself (`+0x18B3210`) |
| `_ATTACH_SCRIPT_AREA_TO_ENTITY_AT_CURRENT_POSITION` | `attachFlag64` | `b2` | kept in the attachment at `+0x64` (`+0x18B3210`) |
|  | `attachFlag65` | `b3` | kept in the attachment at `+0x65` |
|  | `boneIndex` | `i4` | the entity's bone, below 0 for the entity itself (`+0x3C21340`) |
| `_DETACH_SCRIPT_AREA_FROM_ENTITY` | `removeArea` | `b1` | TRUE also calls what _REMOVE_AREA calls (`+0x13975B0`) |
| `_CLEAR_SCRIPT_AREA_EVENT_TRIGGER` | `trigger:Hash` | `i1` | the trigger's hash in the area's set (`+0x3C20D70`) |
| `_CLEAR_VOLUME_AREA_WITH_FLAGS` | `volume` | `i0` | the volume's handle, kept in the order at `+0x8` (`+0x5972C40`) |
| `_FIND_ALL_SCRIPT_AREAS_WITH_SPAWN_POINTS` | `outAreas` | | gets a script array the game makes (`+0x5DAA6D0`) |
| `_FIND_SPAWN_POSITION_FOR_PED` | `outResult` | `outResult` | the found place, written by `+0x19126F0` |
|  | `radius` | `f3` | above 0 the search keeps to so many metres around coords (`+0x5C04350`) |
|  | `spawnFlags` | `i4` | kept in the search beside the ped |
|  | `nearest` | `b5` | TRUE takes the point nearest to coords, FALSE one by chance |
|  | `spawnOption` | `b6` | kept in the search beside spawnFlags |
| `_FIND_BEST_RESPAWN_POINT_ASYNC` | `respawnValue1` | `i0` | the first number of the order kept at `+0x92AC930` (`+0x5BD02C0`) |
|  | `respawnValue2` | `f1` | the number after it |
|  | `respawnValue3` | `i2` | the number after that |
| `_GET_ALL_RESPAWN_ANIM_SCENES_FOR_TYPE` | `type:Hash` | `i0` | looked up by hash in the table of respawn scenes (`+0x3C203B0`) |
| `_ADD_FORCED_EVENT_AT_COORDS` | `event:Hash` | `i0` | the event's hash, the key of both stores (`+0x44882B0`) |
|  | `eventValue1` | `i1` | kept with the event |
|  | `hours` | `f2` | times 3600 taken from the present time, so the event counts from so many hours ago |
|  | `eventValue8` | `i4` | kept in the event at `+0x20` |
|  | `eventValue9` | `i5` | kept in the event at `+0x24` |
|  | `eventValue10` | `i6` | kept in the event at `+0x28` |
|  | `eventValue0` | `i7` | the event's first number |
|  | `listEntry1` | `i8` | added to the event's list when not 0 |
|  | `listEntry2` | `i9` | added to the event's list when not 0 |
| `_FREE_PINNED_MAP_ENTITY_GROUP` | `group:Hash` | `i0` | looked up by hash in the pinned groups (`+0x3C327F0`); 0 does nothing |
| `_GET_CURRENT_MISSION_AREA_INFO` | `entry:Hash` | `i1` | looked up by hash in the area's sorted entries; 0 for none (`+0x4518B00`) |
|  | `outData` | | the area's place and settings in 0x28 bytes, then two script arrays the game makes |
| `_GET_AREA_DATA_HASH` | `outValue:Hash*` | `outValue` | the value kept under the key (`+0x186BB20`) |
| `_GET_RANDOM_POINT_NEAR_COORDS` | `outCoords` | | the point at `+0x8` of a struct, its heading at `+0x18` (`+0x3C1BBF0`) |

## Goals, content and activities

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_ADD_CHILD_GOAL_CONTEXT` | `goalContext` | `i0` | the parent, a key of the goal contexts (`+0x3C39360`) |
|  | `childContext` | `i1` | the child, another key of the same store; the same as the parent does nothing |
|  | `priority` | `i2` | kept with the child, and raised in the child's own record to at least this |
| `_ADD_CONTENT_TAG` | `content:Hash` | `i0` | the key of the store of content tags (`+0x2E87900`) |
|  | `tag:Hash` | `i1` | the tag added to it |
|  | `tagFlag` | `b2` | kept with the tag |
| `_ANNOUNCE_ACTIVITY_START` | `activityKind` | `b0` | TRUE announces with the hash 0xBFA75777, FALSE with 0xE96B33EB (`+0x44F8200`) |
|  | `activity:Hash` | `i1` | the activity's hash |
|  | `variation` | `i2` | 0x8D41E8EA is treated on its own (`+0x44F8200`); 0 in the scripts |
| `_ANNOUNCE_ACTIVITY_END` | `activityKind` | `b0` | as _ANNOUNCE_ACTIVITY_START's (`+0x44F8210`) |
|  | `activity:Hash` | `i1` | the activity's hash |
|  | `variation:Hash` | `i2` | the second hash, where _ANNOUNCE_ACTIVITY_START takes a Hash too |
| `_CONTROL_SCRIPTED_MODE_STATE` | `modeState` | `i0` | kept at `+0x14` of the mode, -1 when it ends (`+0x3C35CE0`) |
|  | `active` | `b1` | FALSE ends the mode |
| `_CONFIGURE_COOLDOWN_OUTCOME_DURATION` | `outcomeValue1` | `i2` | kept with the outcome at `+0x14` (`+0x4ABA910`) |
|  | `outcomeValue2` | `i3` | kept with the outcome at `+0x18` |
|  | `outcomeValue3` | `i4` | kept with the outcome at `+0x1C` |
| `_CONFIGURE_INSTANCE_OUTCOME` | `instance:Hash` | `i0` | the first key of the store of outcomes (`+0x4AB9F10`) |
|  | `outcome:Hash` | `i1` | the second key, as _CONFIGURE_COOLDOWN_OUTCOME_DURATION's outcome |
|  | `outcomeValue1` | `i2` | kept with the outcome at `+0x14` |
|  | `outcomeValue2` | `i3` | kept after it |
|  | `outcomeValue3` | `i4` | kept after that |
| `_CONDITION_ACTIVATE` | `condition` | `any0` | a struct: two hashes, a number at `+0xC`, one at `+0x10`, a name at `+0x14` (`+0x5A92EB0`) |
| `_CONDITION_GET_ALL_ACTIVE` | `outConditions` | | gets a script array of the active conditions' hashes (`+0x59A8D10`) |
| `_CONDITION_GET_DATA` | `outData` | | the struct _CONDITION_ACTIVATE takes (`+0x3CE9CB0`) |
| `_CREATE_KEY_SET` | `keys` | `any0` | count entries of 0x10 bytes, each two hashes and a value (`+0xD6A0D0`) |
|  | `count` | `i1` | how many entries |
| `_EVALUATE_EASING_CURVE_LERP` | `from` | `f2` | the value at the curve's start (`+0x3CE3AF0`) |
|  | `to` | `f3` | the value at the curve's end |
| `_EVALUATE_EASING_CURVE_MAP_RANGE` | `value` | `f1` | the value to turn over (`+0x3CE3AE0`) |
|  | `inFrom` | `f2` | where value's range starts |
|  | `inTo` | `f3` | where value's range ends |
|  | `outFrom` | `f4` | the answer at inFrom |
|  | `outTo` | `f5` | the answer at inTo |
| `_CALL_ELEVATOR_TO_FLOOR` | `holdOnArrival` | `b2` | TRUE keeps the elevator's hold time (`+0xD8`) at least 5 seconds ahead once it is at the floor, and is cleared then (`+0x2BEE920`) |
| `_CHECK_LOOT_TABLE_FOR_ENTITY` | `modelKey:Hash64` | `any0` | handed to the model lookup (`+0xBF810`), 0 for none |
|  | `lootedEntity` | `entity2` | the entity whose loot is asked for (`+0x3EB8AA0`) |
| `_CLEAR_CRIME_RECORD_FOR_PED` | `secondRecord` | `b1` | TRUE is the record at `+0x15E0`, FALSE the one at `+0x1460` (`+0x3EB8810`); _GET_CHARGE_REPORT_FOR_PED reads the same two |
| `_GET_CHARGE_REPORT_FOR_PED` | `secondRecord` | `b2` | TRUE is the record at `+0x15E0`, FALSE the one at `+0x1460` (`+0x3EB2F10`) |
|  | `outReport` | | a struct of 0x98 bytes: the charges, their number at `+0x80`, flags after it |
| `_CLEAR_WORLD_HASH_REMAP` | `hash:Hash` | `i0` | the hash whose other hash is taken away (`+0x3CEA4E0`) |

## Compounds and locations

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_ADJUST_COMPOUND_SNAPSHOT_FLAGS` | `snapshot` | `i1` | kept in the compound's record at `+0x28` (`+0x3C37750`); _REPORT_COMPOUND_SNAPSHOT_RELEASED compares its own with it |
|  | `flags` | `i2` | kept beside it at `+0x2C` |
| `_CLEAR_COMPOUND_EVENT_TIMES` | `event:Hash` | `i1` | the second key of the entries taken out, as the compound is the first (`+0x3C363A0`) |
| `_DELETE_SNAPSHOT_OF_COMPOUND` | `snapshot` | `i1` | the second key of the snapshot taken out (`+0x3C35300`) |
| `_COMMIT_COMPOUND_SLOT_DATA` | `data` | | 10 bytes: a 64-bit value and two bytes (`+0x3C35F20`) |
| `_FETCH_COMPOUND_SLOT_DATA` | `outData` | | the same 10 bytes (`+0x3C329F0`) |
| `_GET_COMPOUND_ITEM_DATA` | `item:Hash` | `i1` | compared with each of the compound's entries (`+0x3C31440`) |
| `_GET_METADATA_OF_COMPOUND` | `outMetadata` | | a struct the game fills (`+0x3C2E640`) |
| `_GET_PROGRESS_DATA_OF_COMPOUND` | `outData` | | a struct the game fills (`+0x3C2DEB0`) |
| `_DOOR_SYSTEM_IS_LOCATION_OF_TYPE` | `type:Hash` | `i1` | compared with each of the location's types (`+0x3CE3B30`) |
| `_GET_ASSIGNED_LOCATION_SLOT_ID` | `slotIndex` | `i1` | -1 for the location's own choice, else below its count (`+0x2F6A610`) |
| `_GET_BLIP_NAME_FOR_LOCATION_SLOT` | `slotIndex` | `i1` | below the location's count, else 0 is returned (`+0x3CE31E0`) |
| `_GET_LOCATION_BLIP_COORDS` | `slotIndex` | `i1` | below the location's count (`+0x3CE1E70`) |
| `_FIND_CLOSEST_LOCATION_OF_TYPE_WITH_FLAG` | `flag` | `b3` | a flag the location must have as given (`+0x3CE38F0`) |
| `_FIND_CLOSEST_LOCATION_OF_TYPE_WITH_FLAGS` | `flagMask` | `i3` | which of the location's flags are looked at (`+0x3CE39B0`) |
|  | `flagValues` | `i4` | what those flags must be |
| `_FIND_CLOSEST_LOCATIONS_OF_TYPE_WITH_FLAGS` | `flagMask` | `i3` | as _FIND_CLOSEST_LOCATION_OF_TYPE_WITH_FLAGS's (`+0x3CE3430`) |
|  | `flagValues` | `i4` | what those flags must be |
|  | `maxCount` | `i5` | how many are kept |
|  | `outLocations:Any*` | `any6` | a script array of the locations and their distances |
| `_FIND_CLOSEST_LOCATIONS_OF_TYPE` | `useFlag` | `b3` | TRUE looks at the flag (`+0x3CE33C0`) |
|  | `flag` | `b4` | what the flag must be |
|  | `maxCount` | `i5` | how many are kept |
|  | `outLocations:Any*` | `any6` | a script array of the locations and their distances |
| `_GET_LOCK_CODE_INFO` | `lock:Hash` | `i0` | looked up by hash (`+0x1D40120`) |
|  | `outData` | | a struct the game fills (`+0x4484920`) |
| `_GET_LOT_INDEX_OF_ESTATE` | `otherOwner` | `b1` | picks the hash the owner's list is looked for with (`+0x2B21DA0`) |
| `_GET_DETECTED_ENTITIES` | `detector` | `i0` | the detector's number (`+0x3CE2C90`) |
|  | `outEntities` | | a script array of entity handles |

## Outfits, kits and characters

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_FILL_OUTFIT_COLLECTION_ASYNC` | `otherCollections` | `any1` | a script array of collection numbers; the collection itself and -1 are passed over (`+0x3EB50E0`) |
|  | `entries1` | `any2` | a script array of 12-byte entries |
|  | `entries2` | `any3` | a script array of 12-byte entries |
|  | `fillOption` | `b4` | handed to the fill (`+0x27A50F0`) |
| `_FILL_OUTFIT_COLLECTION_WITH_FILTER_ASYNC` | `otherCollections` | `any1` | a script array of collection numbers; the collection itself and -1 are passed over (`+0x3EB4230`) |
|  | `entries` | `any2` | a script array of 12-byte entries |
|  | `fillOption` | `b3` | handed to the fill (`+0x2773C10`) |
| `_FORCE_APPLY_OUTFIT_AND_OVERRIDES_FROM_COLLECTION_TO_PED` | `override1` | `any3` | compared with the outfit's entries unless bit 0 of flags is set (`+0x2772770`) |
|  | `override2` | `any4` | compared with the outfit's entries unless bit 1 of flags is set |
| `_GET_ALL_VALUES_FOR_PLAYER_CHARACTER_CATEGORY` | `character:Hash` | `i0` | looked up in the sorted table of characters (`+0x27C5250`) |
|  | `category:Hash` | `i1` | compared with each of the character's categories; 0 for none |
| `_GET_ELEMENTS_OF_OUTFIT` | `flags` | `i2` | bit 0 also gives the elements a check would leave out (`+0x3EB2840`) |
|  | `outElements` | | a script array the game makes, then the number of each kind |
| `_GET_PLAYER_PERSCHAR_DIRT_INFO_FOR_ZONE` | `perschar:Hash` | `i0` | looked up in the sorted table of characters (`+0x27C9060`) |
|  | `outData` | | a struct the game fills (`+0x3EB0680`) |
| `_GET_PLAYER_PERSCHAR_INCLUDED_KIT` | `outKit:Hash*` | `ref1` | the kit, 0 without one (`+0x3EB0600`) |
|  | `outValue:int*` | `ref2` | the number kept with it |
|  | `outTimeLeft:int*` | `ref3` | a time of the character less the present one |

## Phone, news and links

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_GET_ASSOCIATED_SOCIAL_MEDIA_ACCOUNTS` | `media:Hash` | `i0` | the hash a post or an account is known by (`+0x3CE1B30`) |
| `_GET_ASSOCIATED_SOCIAL_MEDIA_POSTS` | `media:Hash` | `i0` | the same kind of hash (`+0x3CE1AF0`) |
| `_GET_ASSOCIATED_SOCIAL_MEDIA_TAGS` | `media:Hash` | `i0` | the same kind of hash (`+0x3CE1AB0`) |
| `_GET_DEEPLINK_CONTEXT` | `outSecondValue` | `ref1` | the number beside the context (`+0x3CE2CF0`) |
| `_GET_DEEPLINK_ARG_GUID` | `argument:Hash` | `arg` | the argument's name, looked up by hash (`+0x1DFA490`) |
|  | `outGuid:InventoryGuid*` | `outGuid` | 16 bytes, the argument's id (`+0x3CE2E30`) |
| `_GET_NEWS_ITEM_INFO` | `outFound:BOOL*` | `outData` | one byte: whether the item is known (`+0x3CE1E10`); the info itself is the result |
| `_GET_NEWS_SOURCE_INFO` | `outFound:BOOL*` | `outData` | one byte: whether the source is known (`+0x3CE1DE0`); the info itself is the result |
| `_GET_PROPERTY_LABEL_HASH` | `property:Hash*` | `ref0` | the address of a property's kind hash, compared with ten known ones (`+0x40C73B0`) |

## Pool

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_GET_BALLS_HIT_FIRST_BY_BALL` | `outBalls` | `any2` | gets a script array the game makes (`+0x3EB2F60`) |
| `_GET_NUMBER_OF_CUSHIONS_HIT_BEFORE_BALL_CONTACT` | `event` | `i2` | the event _GET_BALL_FIRST_CONTACT_EVENT returned: the cushions before it are counted (`+0x3EB0B60`) |

## Script areas, triggers and compounds

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_GET_SCRIPT_AREAS_ENTITY_IS_IN` | `lookupKey` | `i0` | the first half of the key the entity's areas are looked up with, 0 the other (`+0x3C1E640`) |
|  | `responseGroup:Hash` | `i2` | only areas of this group, as _SET_RESPONSE_GROUP_OF_SCRIPT_AREA gives it; 0 for all |
|  | `outAreas` | | gets a script array the game makes |
| `_GET_SCRIPT_AREA_INFO` | `outInfo` | | a struct the game fills (`+0x14A4930`) |
| `_GET_SCRIPT_AREA_MEMBER_IDS` | `outIds` | | a struct the game fills (`+0x3C1ED00`) |
| `_GET_SCRIPT_AREA_SPAWN_POINT` | `outData` | | a struct of 0x100 bytes: the point's kinds at `+0x4`, its place at `+0x10`, two script arrays at `+0x30`, its scenario point at `+0x40` (`+0x19126F0`) |
| `_SET_RESPONSE_GROUP_OF_SCRIPT_AREA` | `responseGroup:Hash` | `i1` | kept in two parts of the area (`+0x3C1CB70`) |
| `_REGISTER_SCRIPT_AREA_ENTITY_TRIGGER` | `triggerValue` | `i4` | kept with the trigger, with three flags in its low bytes (`+0x3C1DF70`) |
| `_REGISTER_SCRIPT_AREA_EVENT_TRIGGER_FOR_ENTITY` | `triggerValue1` | `f2` | the trigger's first number (`+0x3C1DDC0`) |
|  | `triggerValue2` | `f4` | the trigger's second number; -1.0 in the scripts |
|  | `triggerValue3` | `f5` | the trigger's third number; mostly -1.0 in the scripts |
|  | `triggerValue4` | `f6` | the trigger's fourth number; mostly 0 |
| `_REGISTER_SCRIPT_AREA_EVENT_TRIGGER_FOR_ENTITY_TAG` | `tag:Hash` | `i1` | the entities' tag (`+0x3C1DEA0`) |
|  | `triggerValue1` | `f2` | the trigger's first number, as for one entity |
|  | `triggerValue2` | `f4` | the trigger's second number |
|  | `triggerValue3` | `f5` | the trigger's third number |
|  | `triggerValue4` | `f6` | the trigger's fourth number |
| `_IS_SCRIPT_AREA_EVENT_TRIGGER_ACTIVE` | `trigger:Hash` | `i1` | the second half of the trigger's key beside the area (`+0x3C1E330`) |
| `_PICK_NEXT_SCRIPT_AREA_ENTRY` | `entry` | `i1` | the entry the last call gave; its place in the area's list is looked for (`+0x3E9A420`) |
| `_PICK_PREVIOUS_SCRIPT_AREA_ENTRY` | `entry` | `i1` | the entry the last call gave (`+0x3E9A380`) |
| `_QUERY_SCRIPT_AREAS_OF_TYPE_NEAR_COORDS` | `outAreas` | | gets a script array the game makes (`+0x2082C90`) |
| `_SET_SCRIPT_AREA_SHAPE` | `shape` | | a shape object, as _CREATE_SCRIPT_AREA takes (`+0x3C1C570`) |
| `_IS_POINT_IN_AREA_TYPE` | `coords:Vector3*` | `any0` | the address of the point (`+0xC89A20`) |
| `_GET_WORLD_EVENTS_OF_AREA_DEFINITION` | `areaDefinition:Hash` | `i0` | looked up by hash among the area definitions (`+0x6ECC60`) |
|  | `outData` | | a struct the game fills (`+0x3C1E540`) |
| `_GET_TOTAL_OF_TERRITORY_STAT` | `stat` | `i1` | 6 to 10 and more pick a number of the compound's record (`+0x3C2DC40`) |
| `_IS_SCRIPT_STATE_BIT_OF_COMPOUND_SET` | `bit` | `i1` | the bit's number in the compound's word of state bits (`+0x2AFA720`), held to 0 to 31 |
| `_REPORT_COMPOUND_SNAPSHOT_RELEASED` | `snapshot` | `i1` | must be the snapshot kept in the compound's record at `+0x28`, which is then cleared with its flags (`+0x3C29620`) |
| `_SET_CHARACTER_LEVEL_OF_COMPOUND` | `recordByte` | `i1` | 0 is the byte at `+0x5C` of the compound's record, 1 the one at `+0x5D` (`+0x3C281C0`); GET_CARRIABLE_FROM_ENTITY reads them |
|  | `level` | `i2` | kept only when it is higher than the level before |
| `_SET_VISIT_COUNT_OF_COMPOUND` | `count` | `i1` | kept in the compound's record at `+0x34` (`+0x3C23410`) |
| `_READ_COMPOUND_EVENT_TIME` | `compound:Hash` | `i0` | the first key of the kept times (`+0x3C2A540`) |
|  | `event:Hash` | `i1` | the second key, as _CLEAR_COMPOUND_EVENT_TIMES takes |
| `_WRITE_COMPOUND_EVENT_TIME` | `compound:Hash` | `i0` | the first key of the kept times (`+0x3C216A0`) |
|  | `event:Hash` | `i1` | the second key |
|  | `task` | `i2` | the third key, _READ_COMPOUND_EVENT_TIME's task |
|  | `time` | `i3` | what _READ_COMPOUND_EVENT_TIME gives back |

## Game modes, requests and goals

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_IS_THIS_GAME_MODE_REWARD_AVAILABLE` | `reward:Hash` | `i0` | compared with each reward of the game mode (`+0x3C2B620`) |
|  | `moreChecks` | `b1` | TRUE goes on with the item and unlock checks after the first says no (`+0x29314E0`) |
| `_LAUNCH_GAME_MODE` | `gameMode:Hash` | `i0` | compared with the hash of the one the game treats on its own (`+0x3C2B030`) |
| `_PROCESS_GAME_MODE_REQUEST` | `gameMode:Hash` | `i0` | looked up by hash in the game modes (`+0x2AFCA30`) |
|  | `requestByte` | `i1` | a byte kept in the game mode's state at `+0x198` (`+0x3C2AB90`) |
| `_OVERRIDE_CURRENT_GAME_MODE_DATA` | `data` | | 0x14 bytes: a hash, two numbers and an 8-byte value (`+0x3C2ADF0`) |
| `_REMOVE_CHILD_GOAL_CONTEXT` | `childContext:Hash` | `i1` | the child to take out, as _ADD_CHILD_GOAL_CONTEXT's (`+0x3C29E10`) |
| `_REGISTER_GOAL_CONTEXT_CALLBACKS` | `firstCallback` | `any1` | a script callback, kept in the context (`+0x3C2A3F0`) |
|  | `secondCallback:Any*` | `any2` | a script callback, kept beside it |
| `_REMOVE_MAP_STATE_REQUEST` | `location:Hash` | `i0` | the location's hash, as _ADD_MAP_STATE_REQUEST's (`+0x3C1DC90`) |
|  | `requestId` | `i1` | the request's own hash |
|  | `applyNow` | `b2` | handed on as _ADD_MAP_STATE_REQUEST's applyNow is (`+0x1120480`) |
| `_INITIATE_SCRIPTED_ENVIRONMENT_STAGE` | `stage:Hash` | `i0` | looked up by hash in the environment's stages (`+0x3EB9650`) |
|  | `stageValue` | `i1` | handed to the stage's start (`+0x3348FD0`) |
| `_SET_TRANSITION_PRESET_VARIATION` | `variation:Hash` | `i0` | looked up by hash in the preset's variations (`+0x3E95790`) |
| `_PLM_QUEUE_SAVEGAME_OPERATION_WITH_PARAM` | `operationValue` | `i1` | kept in the queued operation at `+0x14` (`+0x3E9A210`) |
| `_SET_WANTED_ESCAPE_TIME` | `timeMs` | `i1` | milliseconds; -2 lets the game work it out (`+0x3E95370`) |
| `_INSERT_INCIDENT_LOCATION` | `data` | | the location's record (`+0x3EB95A0`) |

## Elevators

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_INSTRUCT_ELEVATOR_TO_CLOSE_DOORS` | `durationSeconds` | `f3` | above 0 the order ends after so many seconds (`+0x2C11450`) |
|  | `orderFlag` | `b5` | kept in the order at `+0x10`; 0 for the two natives that have no such switch |
| `_INSTRUCT_ELEVATOR_TO_OPEN_DOORS` | `durationSeconds` | `f3` | above 0 the order ends after so many seconds (`+0x2C11450`) |
|  | `orderFlag` | `b5` | kept in the order at `+0x10`; 0 for the two natives that have no such switch |
| `_INSTRUCT_ELEVATOR_TO_GO_TO_FLOOR` | `durationSeconds` | `f3` | above 0 the order ends after so many seconds (`+0x2C11450`) |
| `_INSTRUCT_ELEVATOR_TO_HOLD` | `durationSeconds` | `f3` | above 0 the order ends after so many seconds (`+0x2C11450`) |
| `_SET_ELEVATOR_FLOOR_OVERRIDE` | `overrideFlag` | `b2` | kept in the elevator at `+0xA8`, beside the floor at `+0xA4` (`+0x3C1CCE0`) |
| `_SUMMON_ELEVATOR_TO_FLOOR` | `holdOnArrival` | `b2` | TRUE keeps the elevator's hold time (`+0xD8`) at least 5 seconds ahead once it is at the floor, and is cleared then (`+0x2BEE920`) |

## Locations, media and ids

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_IS_CONTENT_COLLECTION_ITEM_UNLOCKED` | `collection:Hash` | `i0` | looked up by hash in the content collections (`+0x2B33580`) |
|  | `item` | `entity` | the item's 16-byte id |
| `_IS_NAMED_ITEM_AT_LOCATION` | `item:Hash` | `i1` | the item's name, looked for at the location (`+0x2EFEF20`) |
| `_IS_OBJECT_GUID_CONDITION_MET` | `conditionValue` | `i1` | kept in the check at `+0x30` (`+0x52588F0`); 0, 1 and 2 in the scripts |
| `_IS_OBJECT_GUID_CONDITION_MET_WITH_REASON` | `conditionValue` | `i1` | kept in the check at `+0x30` (`+0x52588F0`) |
| `_ROBBERY_SET_LOCATION_STATE` | `state` | `i1` | the location's state (setting 9), only ever raised (`+0x44810E0`) |
|  | `robberyValue1` | `i2` | compared with one kept value and raised to it (`+0x2DD97E0`) |
|  | `robberyValue2` | `i3` | compared with a second kept value and raised to it |
|  | `robberySetting10` | `i4` | the location's setting 10, only ever raised |
|  | `robberySetting11` | `b5` | the location's setting 11 |
| `_SET_ALL_SELL_SHOP_HASHES` | `shop1:Hash` | `i0` | kept at `+0x856BD98` (`+0x332F550`) |
|  | `shop2:Hash` | `i1` | kept at `+0x856BD9C` |
|  | `shop3:Hash` | `i2` | kept at `+0x856BDA0` |
| `_SET_CACHED_ESTATE_GUID` | `guid:InventoryGuid*` | `guid` | 16 bytes (`+0x2B22D90`) |
| `_SET_WORLD_HASH_REMAP` | `hash:Hash` | `location` | the hash that is to stand for another, _CLEAR_WORLD_HASH_REMAP's key |
|  | `otherHash:Hash` | `i1` | the hash it stands for (`+0x3CDC6B0`) |
| `_SUBMIT_LOCATION_REQUEST` | `location:Hash` | `i0` | kept with the script that asked (`+0x3CDBE70`) |
| `_WITHDRAW_LOCATION_REQUEST` | `location:Hash` | `i0` | the location asked for before (`+0x3CDB0C0`) |
| `_TRY_ADD_LOCATION_STATUS` | `statusData` | `ref0` | a struct: the status's hash, then its text or values from `+0x10` (`+0x2B13E50`) |
|  | `location:Hash` | `i1` | the location, the other half of the key (`+0x3E94CD0`) |
| `_TRY_REMOVE_LOCATION_STATUS` | `status:Hash` | `i0` | the first half of the key (`+0x3E94330`) |
|  | `location:Hash` | `i1` | the second half of the key |
| `_TRY_SET_ACTIVE_LOCATION_SET` | `locationSet:Hash` | `i0` | looked up by hash in the location sets (`+0x2B17FA0`) |
| `_TRY_GET_LOCATION_TYPE_DATA` | `outData` | | a struct the game fills (`+0x3E94740`) |
| `_TRY_GET_LOCATION_ASSET` | `assetKey:Hash64` | `any0` | a 64-bit key looked up in the location assets (`+0x3E94A90`) |
|  | `outAsset` | | a struct: the key, two 12-byte vectors, then more (`+0x3E94A90`) |
| `_TRY_GET_DISPLAY_MEDIA_INFO` | `media:Hash` | `i0` | looked up by hash in the display media (`+0x3E94BD0`); 0 for none |
|  | `outInfo` | | a struct the game fills, the hash at `+0x18` |
| `_TRY_GET_DISPLAY_MEDIA_TAGS` | `media:Hash` | `i0` | looked up by hash in the display media (`+0x3E94BD0`) |
|  | `outTags` | | a struct the game fills (`+0x3E94B90`) |
| `_TRY_GET_MATCHING_DISPLAY_MEDIA` | `tags1:Any*` | `any0` | a script array of tags, matched against each medium's own (`+0x2B3DF90`) |
|  | `tags2:Any*` | `any1` | a second script array of tags for the same match, 0 for none |
| `_TRY_GET_MATCHING_DISPLAY_MEDIA_WITH_FILTER` | `tags1` | `any0` | a script array of tags, as _TRY_GET_MATCHING_DISPLAY_MEDIA's (`+0x3E94670`) |
|  | `tags2` | `any1` | a second script array of tags for the same match, 0 for none |
|  | `filterValue1` | `i3` | handed to the search |
|  | `filterValue2` | `i4` | handed to the search |
|  | `mediaList` | `any5` | a script array, 0 for none |
|  | `outData` | `any6` | the found media, as _TRY_GET_MATCHING_DISPLAY_MEDIA's |
|  | `filterOption` | `b7` | the search's last switch |
| `_TRY_GET_COOLDOWN_EXPIRY_TIME` | `outExpiryTime:int*` | `outExpiryTime` | the time the cooldown ends (`+0x4A993C0`) |
| `_TRY_GET_RESTRICTION_EXPIRY_TIME` | `id:Hash` | `i0` | the restriction's key: this times 0x10000, 0x200 and the type (`+0x2B2F610`) |
|  | `type` | `i1` | the low byte of that key |
| `_TRY_GET_GUID_PRIORITY` | `outPriority:int*` | `outPriority` | the priority (`+0x57B88E0`) |
| `_TRY_GET_HANDLE_FROM_GUID` | `outHandle:int*` | `outHandle` | a handle made of the record's slot and generation in its pool (`+0x213B410`) |
| `_TRY_GET_MAPPED_GUID` | `hash:Hash` | `i0` | looked up in the sorted table of ids (`+0x3CDBAE0`) |
|  | `outGuid:InventoryGuid*` | `outGuid` | the 16-byte id kept beside the hash |
| `_TRY_GET_SPAWN_POINT_FOR_GUID` | `spawnType` | `i1` | 2 for any, else the type's bit must be set in the point's bits (`+0x1FC5960`) |
|  | `outPointValue` | `ref2` | the number at `+0x20` of the point (`+0x4A99170`) |
|  | `outCoords` | `ref3` | the point's place (`+0x40`) |
|  | `outPointValue2` | `ref4` | the number at `+0x20` of the point's own record, 0 without a point |
| `_TRY_GET_STATE_FOR_GUID` | `outState1` | `ref2` | the byte at `+0x68` of the record (`+0x4A99060`) |
|  | `outState2` | `ref3` | the byte at `+0x69` |
| `_TRY_CHECK_VOLUME_LOCKS_FOR_GUID` | `lockType` | `i1` | 8 is treated on its own (`+0x188EE20`) |
|  | `listLocks` | `b2` | TRUE also gives the locks that stand in the way (`+0x1A5FDF0`) |
|  | `outLocks` | `ref3` | gets a script array the game makes, only with listLocks |
| `_SYNC_GET_DATA_AS_PLACEMENT` | `key:Hash` | `i0` | the entry's hash (`+0x447B2C0`) |
|  | `outData` | | the entry's place and turn |
| `_SYNC_GET_DATA_BLOCK` | `key:Hash` | `i0` | the entry's hash (`+0x447B210`) |
|  | `block:Hash` | `i1` | the block's hash; 0 gives nothing |
|  | `outData:int*` | `outData` | 4 bytes, 0 without the block (`+0x2B23870`) |
| `_SYNC_GET_DATA_BY_HASH` | `outData` | | a struct the game fills (`+0x447B0C0`) |
| `_STRING_TO_TEXT_LABEL` | `outText` | | gets the text, at most bufferSize characters with the 0 at its end |

## Outfits, kits and items

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_GET_TABLE_INDEX_OF_HASH` | `hash:Hash` | `i0` | looked up in a sorted table of hashes (`+0x4483080`) |
| `_RELEASE_ITEM_ASSET` | `item:Hash` | `i0` | looked up by hash in the loaded item assets (`+0x3815240`) |
| `_REMOVE_CONFLICTING_OUTFIT_COLLECTION_ITEMS` | `items` | `any1` | a script array (`+0x3E99FC0`) |
| `_REMOVE_OUTFIT_COLLECTION_TAGGED_ITEMS` | `insertReplacements` | `b1` | TRUE puts a second list of items in once the tagged ones are out, with the source 0x44E21C90 (`+0x3E99E10`) |
| `_RESOLVE_OUTFIT_COLLECTION_FROM_PED` | `resolveFlags` | `i1` | handed to the search (`+0x27C65E0`) |
|  | `numbers` | `outData` | read, not written: a script array of numbers other than 0 (`+0x3E97020`) |
| `_SET_SAVED_PERSCHAR_OUTFIT_SOURCE` | `perschar:Hash` | `i0` | looked up in the sorted table of characters (`+0x3E958F0`) |
|  | `outfit:Hash` | `i1` | looked up among the character's saved outfits |
|  | `source:Hash` | `i2` | kept with the outfit at `+0xC` |
| `_SET_SAVED_PERSCHAR_OUTFIT_TYPE` | `perschar:Hash` | `i0` | looked up in the sorted table of characters (`+0x3E958E0`) |
|  | `outfit:Hash` | `i1` | looked up among the character's saved outfits |
|  | `type:Hash` | `i2` | kept with the outfit at `+0x8` |

## Weather, pool and lines

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_GET_WEATHER_FORECAST` | `outTemperature` | `ref4` | the temperature then (`+0x4344310`) |
|  | `outNextTemperature` | `ref5` | the temperature the next type brings |
|  | `localUnits` | `b6` | TRUE turns both into Fahrenheit for a player who doesn't use metric units (`+0x3EAEF80`) |
| `_GET_WEATHER_TYPE_TEMPERATURE` | `localUnits` | `b1` | TRUE turns it into Fahrenheit for a player who doesn't use metric units (`+0x3EAF080`) |
| `_HIT_POOL_CUE_BALL` | `sideOffset` | `f2` | kept beside the heading at `+0xBD0A4` (`+0x39084A0`) |
| `_PLACE_POOL_BALLS` | `placeWay` | `b1` | FALSE puts the first balls at places of its own (`+0x3E9A220`) |
| `_LINE_INTERSECTS_BOX` | `boxCentre` | `vec0` | the box's middle (`+0x3E9AAB0`) |
|  | `boxRotation` | `vec1` | the box's angles, in the order rotationOrder says |
|  | `boxSize` | `vec2` | the box's whole size, halved |
|  | `lineOption` | `b8` | the last switch of the test, not seen read |
| `_LINE_INTERSECTS_CAPSULE` | `capsuleCentre` | `vec0` | the capsule's middle: its ends are half a length to each side (`+0x3E9A8D0`) |
|  | `capsuleRotation` | `vec1` | the capsule's angles, in the order rotationOrder says |
|  | `halfLength` | `f2` | times the capsule's own up from the middle to an end |
|  | `radius` | `f3` | the capsule's radius |
|  | `withinSegment` | `b9` | TRUE wants the hit between lineStart and lineEnd, a part from 0 to 1 of the way (`+0x3E9A8D0`) |
| `_LINE_INTERSECTS_TRIANGLE` | `lineOption` | `b7` | the switch before withinSegment |
|  | `withinSegment` | `b8` | TRUE wants the hit between lineStart and lineEnd, not beyond (`+0x3E9A780`) |

## Logs

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_TELEMETRY_EVENT_CREATE` | `eventType` | `hash0` | compared with the types of the game's own events (`+0x1AABA70`) |
| `_TELEMETRY_EVENT_SEND` | `keepOpen` | `b1` | TRUE leaves out the last step after sending (`+0x5B83CC0`) |
| `_TELEMETRY_FAST_TRAVEL` | `reason:Hash` | `i1` | the third value of the game's own move note (`+0x1BAF210`) |
| `_TELEMETRY_FLAG_SET` | `flag` | `hash0` | compared with the seven or so flags the game knows (`+0x44D4780`) |
|  | `toggle` | `b1` | sets or clears that flag |
| `_TELEMETRY_MOVE_SET_MODE` | `moveType` | `hash0` | the first value of the game's own move note (`+0x1BAF210`) |
|  | `mode` | `i1` | the second value of that note |
| `_TELEMETRY_SHOP_ENTRY` | `shop:Hash` | `i0` | kept in the note, with the 16-byte id beside it (`+0x26332B0`) |
| `_TELEMETRY_SHOP_TV_TOGGLED` | `state` | `i1` | only 0x7BD73A0E and 0x9A964E0F are taken (`+0x44D4690`) |
| `_TELEMETRY_TRACKED_ACTIVITY_SET_CHECKPOINT` | `checkpoint:Hash` | `i1` | kept when it is another than before (`+0x2632880`) |
| `_TELEMETRY_TRACKED_ACTIVITY_SWITCH` | `activityValue:Hash64` | `any1` | 8 bytes kept with the activity at `+0x68` (`+0x1D2A1D0`) |
| `_LOG_CAMERA_ACTION` | `data` | | seven numbers of 4 bytes (`+0x262D6A0`) |
| `_LOG_EVENT_END` | `data` | | numbers: 4 bytes, two of 8 from `+0x8`, two of 4 (`+0x2631420`) |
| `_LOG_EVENT_START` | `data` | | 0x34 bytes: a number, 16 bytes, then more (`+0x1AC95D0`) |
| `_LOG_LOCATION_ACTION` | `data` | | nine numbers of 4 bytes (`+0x1894C20`) |
| `_LOG_MICROGAME_OVER` | `data` | | seven numbers of 4 bytes (`+0x2633740`) |
| `_LOG_PLAYER_PROGRESS` | `data` | | eight numbers of 4 bytes (`+0x59AA7B0`) |
| `_LOG_UI_STATE` | `data` | | two numbers, then two script arrays at `+0x8` and `+0x10` and 8 bytes at `+0x18` (`+0x263B340`) |
| `_LOG_VEHICLE_MANAGEMENT` | `data` | | three numbers and a script array at `+0x10` (`+0x26332F0`) |
| `_LOG_VIBE_OVER` | `data` | | numbers and script arrays up to `+0xA0` (`+0x4C1E0D0`) |

## Synced data

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `_SYNC_GET_DATA_BEST_MATCH` | `matchValue1` | `any0` | the search's first value (`+0x2B23FC0`) |
|  | `outMatch` | `any1` | the entry that fits best, 0 without one |
|  | `matchValue2` | `any2` | the search's second value |
|  | `matchData` | `any3` | the search's third value, an address |
| `_GET_DEEPLINK_ARG_BOOL` | `argument:Hash` | `arg` | the argument's name, looked up by hash in the link's arguments (`+0x1DFA490`) |
| `_GET_DEEPLINK_ARG_HASH` | `argument:Hash` | `arg` | the argument's name, looked up by hash (`+0x1DFA490`) |
| `_GET_DEEPLINK_ARG_INT` | `argument:Hash` | `arg` | the argument's name, looked up by hash (`+0x1DFA490`) |

## Types the machine code settles

| Native | Parameter | Was | Evidence |
|---|---|---|---|
| `GET_ENTITY_QUATERNION` | `x:float*` | `x` | one float is written (`+0x3C2FC63`, a store of 4 bytes), like y, z and w |
| `GET_CURR_WEATHER_STATE` | `percentWeather2:float*` | `percentWeather2` | one float is written (`+0x3EAF11F`) |
