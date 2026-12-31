# The game's known crashes

Written by `romevi-game`'s crash catalogue (`src/crashes/`): do not edit by hand. A test compares this file with the catalogue; `ROMEVI_PIN_WRITE=1 cargo test -p romevi-game crashes` writes it again. The framework's log names a crash of this table when a native faults at one of its offsets.

| Crash | Where | What | Guard | Checked | State |
|---|---|---|---|---|---|
| `listener-list-first` | `+0x4E98E10` | The game's listener list, first loop: a listener that is gone. | `listener-list-first` | stub test | guarded |
| `listener-list-second` | `+0x4E98E60` | The game's listener list, second loop: a listener that is gone. | `listener-list-second` | stub test | guarded |
| `dependency-walk-empty-slot` | `+0x395D5B2` | The dependency walk lowers the count of a slot that is still empty. | `dependency-walk-empty-slot` | stub test | guarded |
| `instance-reference-missing` | `+0x338229` | An instance reference whose instance is missing. | `instance-reference-missing` | stub test | guarded |
| `instance-reference-callers` | `+0x51F3713` | A caller of the instance reference given no instance. | `instance-reference-callers` | stub test | guarded |
| `instance-release-null` | `+0x51F3820` | An instance release given no instance. | `instance-release-null` | stub test | guarded |
| `stream-reference-dead-handle` | `+0x4E7F1A9` | A stream reference released through a dead handle. | `stream-reference-dead-handle` | stub test | guarded |
| `deferred-command-queue-full` | `+0x2426C2` | The game's deferred command queue is full. | `deferred-command-queue-full` | stub test | guarded |
| `ped-array-first` | `+0x613B56` | A ped array's first loop: a ped that is gone. | `ped-array-first` | stub test | guarded |
| `ped-array-second` | `+0x613B56` | A ped array's second loop: a ped that is gone. | `ped-array-second` | stub test | guarded |
| `pending-creation-set-full` | `+0x20A34A0` | A pending-creation set is full (100 of a kind). | `pending-creation-set-full` | stub test | guarded |
| `new-object-component-copy` | `+0x50705D0` | A queued job copies a component to an object it just made, which has no component list yet. | `new-object-component-copy` | stub test | guarded |
| `vehicle-gears-no-gearbox` | `+0x4AAEC44` | `_GET_NUM_AVAILABLE_VEHICLE_GEARS` on a vehicle without a gearbox. | `vehicle-gears-count-no-gearbox` | stub test | guarded |
| `vehicle-gears-set-no-gearbox` | not known | `_SET_VEHICLE_MAXIMUM_AND_MINIMUM_GEAR` on a vehicle without a gearbox. | `vehicle-gears-set-no-gearbox` | stub test | guarded |
| `ped-max-health-no-record` | `+0x1A44954` | `SET_PED_MAX_HEALTH` on a person the game keeps no health record for. | `ped-max-health-no-record` | stub test | guarded |
| `ped-health-no-record` | `+0x191D9E0` | `SET_ENTITY_HEALTH` on a person the game keeps no health record for. | `ped-health-no-record` | stub test | guarded |
| `seat-component-missing` | `+0x4C030B9`, `+0x2145F93` | `SET_PED_INTO_VEHICLE` or `TASK_WARP_PED_INTO_VEHICLE` on a vehicle without seats. | none | framework test | refused |
| `vehicle-window-bones-missing` | not known | A door or window of a vehicle whose model is not loaded yet. | none | in the game | refused |
| `seat-index` | not known | A seat number past the vehicle's seats. | none | framework test | refused |
| `script-call-stack-full` | `+0x3DE5877`, `+0x3DE5D73` | A game script restarted itself until its call stack was full. | none | in the game | refused |
| `story-restart` | not known | The story restarting itself (program `F024C932`). | none | none | refused |
| `script-tick-thread` | not known | A script tick on a thread of its own. | none | none | skipped: the framework makes no such thread |
| `blip-owner` | not known | A blip whose owner script is gone. | none | none | skipped: the framework's natives run in its own script thread's scope |
| `second-game-start` | not known | A second game started while one runs. | none | none | refused |
| `hang-kill` | `+0x2215C35`, `+0x23CF683` | The game's watchdog ended a game that stopped responding. | none | none | open |
| `full-component-pool` | `+0xF97708` | The game's pool of task parts is full. | `full component pool` | stub test | guarded |
| `target-scan-list` | `+0x9B2AEA` | The player's target-scan list points at nothing. | `target-scan list` | framework test | guarded |
| `body-link-gone` | `+0x4E28686` | A body's physics link is gone when it is read again. | `body link` | stub test | guarded |
| `gone-target` | `+0x574D9A` | A check on an entity's target after the target is gone. | `gone target` | stub test | guarded |
| `bone-target-gone` | `+0x167D27` | A target point on a bone of an entity that is gone. | `bone target` | stub test | guarded |
| `scene-list-processor` | `+0xC473E5` | A scene list without its processor. | `scene list processor` | stub test | guarded |
| `ped-teardown-link-set` | `+0x50E0BEB` | A person's task teardown sets a link on an owner that is gone. | `ped teardown link set` | stub test | guarded |
| `ped-teardown-link-clear` | `+0x50E0BD0` | A person's task teardown clears a link on an owner that is gone. | `ped teardown link clear` | stub test | guarded |
| `ped-teardown-owner-match` | `+0x4E6E536` | A person's task teardown matches listeners against an owner that is gone. | `ped teardown owner match` | stub test | guarded |
| `owner-map` | `+0x1B392D5` | An owner's map of the entities touching it, changed by two jobs at once. | `owner map` | stub test | guarded |
| `owner-map-reader` | not known | The job that takes an entity out of an owner's map, while another changes it. | `owner map reader` | stub test | guarded |
| `task-link` | `+0x9F2500` | A motion task's link to an object that was freed. | `task link` | stub test | guarded |
| `task-link-twin` | `+0xA7B72F` | The second motion task's link to an object that was freed. | `task link twin` | stub test | guarded |
| `record-owner-gone` | `+0x4EFD38F` | A person's record whose owner is gone. | `record owner` | stub test | guarded |
| `person-entering-no-record` | `+0x2146676` | Asking whether a person without a record of tasks is getting into a vehicle. | `person entering` | stub test | guarded |
| `update-handle-gone` | `+0x821440` | An object's update whose handle is gone at its end. | `update handle` | stub test | guarded |
| `part-entity-gone` | `+0x24F5759` | A vehicle part's update reads its linked entity after it is gone. | `part entity` | stub test | guarded |
| `part-entity-kind` | `+0x24F5438` | A vehicle part's update asks the kind of an entity that is gone. | `part entity kind` | stub test | guarded |
| `part-entity-nearby` | `+0x24F4FD5` | A vehicle part's update looks up near an entity that is gone. | `part entity nearby` | stub test | guarded |
| `part-body-gone` | `+0x24F53C3` | A vehicle part's physics body is gone. | `part body` | stub test | guarded |
| `ranked-parts-full` | `+0x388B7C5` | The frame's list of ranked parts overruns. | `ranked parts` | stub test | guarded |
| `vehicle-record-missing` | `+0x4FE1A18` | A vehicle's update without its records. | `vehicle record` | stub test | guarded |
| `closest-vehicle-without-seats` | `+0x4AAD563` | `GET_CLOSEST_VEHICLE` near a vehicle without seats. | none | in the game | guarded |
| `entity-update-no-object` | `+0x3BE2871` | The entity update calls through an entity's object pointer, which is empty. | `entity-update-no-object` | stub test | guarded |
| `wheel-car-instance-missing` | `+0x1119BD` | A wheel's update looks something up in its car's instance, which is missing. | `wheel-car-instance-missing` | stub test | guarded |
| `siren-control-part-missing` | `+0x3D2051F` | A setter of a car's controls, reached by the siren native, given no control part. | `siren-control-part-missing` | stub test | guarded |
| `siren-control-part-missing-2` | `+0x121DDFF` | The second setter of a car's controls given no control part. | `siren-control-part-missing-2` | stub test | guarded |
| `attach-mark-part-missing` | `+0x128ACF0` | Fastening an entity to one in another place marks a part the entity lacks. | `attach-mark-part-missing` | stub test | guarded |
| `new-entity-bone-missing` | `+0xBA4B35` | Making a part of a new entity reads a bone's number through an empty pointer. | `new-entity-bone-missing` | stub test | guarded |
| `ped-writhe-part-missing` | `+0x44F41A4` | `IS_PED_IN_WRITHE` asked about a person without the part it reads. | `ped-writhe-part-missing` | stub test | guarded |
| `task-tree-missing` | `+0x4F3EA40` | The search of a person's task tree, given no tree (`IS_PED_ACTIVE_IN_SCENARIO`). | `task-tree-missing` | stub test | guarded |
| `scenario-task-tree-missing` | `+0x4FEB671` | `GET_SCENARIO_POINT_TYPE_PED_IS_USING` asked about a person without a task tree. | `scenario-task-tree-missing` | stub test | guarded |
| `handle-sweep-shrunk` | `+0x55057FF` | An entity's handle list, swept while what the sweep calls shrinks it. | `handle-sweep-shrunk` | stub test | guarded |
| `timed-value-no-variants` | `+0x4BE1A` | A named value with time-of-day variants read from an item that has none. | `timed-value-no-variants` | stub test | guarded |
| `timed-colour-no-variants` | `+0x4BFF4` | A named colour with time-of-day variants read from an item that has none. | `timed-colour-no-variants` | stub test | guarded |
| `stream-reference-add-dead-head` | `+0x50367EC` | A stream reference added to a chain whose first entry was freed. | `stream-reference-add-dead-head` | stub test | guarded |
| `job-wait-slots-full` | `+0xC69488` | Every slot for a thread that waits for the game's jobs is taken. | `job-wait-slots-full` | stub test | guarded |
| `loading-screen-before-buffers` | `+0x31F50` | The loading screen is drawn before the frame buffers it builds in exist. | `loading-screen-before-buffers` | stub test | guarded |
| `freed-part-layers` | `+0x11622F` | A drawn part of a car is asked whether it has anything to draw after its list of layers was freed. | `freed-part-layers` | stub test | guarded |
| `car-bone-matrices-missing` | `+0x2F049` | A car's bones are placed while the car has no matrices for them. | `car-bone-matrices-missing` | stub test | guarded |
| `prop-holder-gone` | `+0x197B407` | A prop a person held in a scenario is let go after the person was removed. | `prop-holder-gone` | stub test | guarded |
| `list walk` | `+0x1EC8C2F` | A list walk reaches an entry that is gone. | `list walk` | stub test | guarded |
| `part update` | `+0x506E0A0` | A part's update reads a part that is gone. | `part update` | stub test | guarded |
| `empty getter` | `+0x4E3FA80` | A getter reads through an object that is empty. | `empty getter` | stub test | guarded |
| `part place` | `+0x5CAE950` | Placing a part reads a part that is gone. | `part place` | stub test | guarded |
| `vehicle update lookup` | `+0x35F43BA` | A vehicle's update looks up a vehicle that is gone. | `vehicle update lookup` | stub test | guarded |
| `update allocation` | `+0x1537542` | The update queue allocates for an entity that is gone. | `update allocation` | stub test | guarded |
| `update record` | `+0x1537562` | The update queue writes a record for an entity that is gone. | `update record` | stub test | guarded |
| `update array` | `+0x15373FA` | The update queue's array holds an entry that is gone. | `update array` | stub test | guarded |
| `update array scan` | `+0x153744C` | The update queue's scan reaches an entry that is gone. | `update array scan` | stub test | guarded |
| `vehicle update boundary` | `+0x3D012A9` | A vehicle's update reads its bounds without them. | `vehicle update boundary` | stub test | guarded |
| `vehicle later consumer` | `+0x3889977` | A later step reads a vehicle that is gone. | `vehicle later consumer` | stub test | guarded |
| `vehicle motion boundary` | `+0x3CFED30` | A vehicle's motion reads its bounds without them. | `vehicle motion boundary` | stub test | guarded |
| `vehicle motion consumer` | `+0x3D03745` | A vehicle's motion reads a vehicle that is gone. | `vehicle motion consumer` | stub test | guarded |
| `vehicle part set` | `+0x518D3C0` | A vehicle's part set reads a part that is gone. | `vehicle part set` | stub test | guarded |
| `vehicle collision target` | `+0x505AC22` | A vehicle's collision reads a target that is gone. | `vehicle collision target` | stub test | guarded |
| `vehicle part physics` | `+0x51364AE` | A vehicle part's physics reads a part that is gone. | `vehicle part physics` | stub test | guarded |
| `linked object` | `+0x812884` | An object's link reads an object that is gone. | `linked object` | stub test | guarded |
| `ground check` | `+0x33AE923` | A ground check reads an entity that is gone. | `ground check` | stub test | guarded |
| `world unload` | `+0x810BB0` | Unloading part of the world reads what is gone. | `world unload` | stub test | guarded |
| `vehicle contact surface` | `+0x2C7B4C` | A vehicle's contact reads a surface that is gone. | `vehicle contact surface` | stub test | guarded |
| `missing movement` | `+0x19E3406` | A ped's movement is missing when it is copied. | `missing movement` | stub test | guarded |
| `contacts given back` | `+0x4E510E0` | The contact lists are given back while in use. | `contacts given back` | stub test | guarded |
| `held object` | `+0x518D310` | An object a ped holds is gone. | `held object` | stub test | guarded |
| `vehicle piece` | `+0xDE33DB` | A vehicle's piece is gone. | `vehicle piece` | stub test | guarded |
| `missing list` | `+0x519FF3C` | A list is read that is not there. | `missing list` | stub test | guarded |
| `model part` | `+0x521967C` | A model's part is read that is not there. | `model part` | stub test | guarded |
| `driver's animation` | `+0x4E6EA20` | A driver's animation reads a subject that is gone. | `driver's animation` | stub test | guarded |
| `handbrake` | `+0x5299B00` | The handbrake reads a vehicle that is gone. | `handbrake` | stub test | guarded |
| `vehicle controls` | `+0x4EC2F60` | A vehicle's controls read a vehicle that is gone. | `vehicle controls` | stub test | guarded |
| `blip lookup` | `+0x548F2D0` | A blip's lookup reads an entity that is gone. | `blip lookup` | stub test | guarded |
| `frame flip` | `+0x9B2AF4` | The frame's flip reads what is gone. | `frame flip` | stub test | guarded |
| `missing model info` | `+0x62568F` | An entity's model information is missing. | `missing model info` | stub test | guarded |
| `vehicle-destroy-gone` | `+0x2363D4C` | A vehicle destroyed after the game already took it away. | none | none | skipped: the framework deletes only through `DELETE_ENTITY`, and only an entity the game's own lookup still finds |
| `script-fire-owner` | `+0x19F4535` | A fire started with `START_SCRIPT_FIRE` while no game script runs. | none | none | skipped: the framework's natives run in its own script thread's scope |
| `freed-ped-slot` | `+0x76442A` | A timed job reads a ped slot freed since the game's own prune of its lists. | none | none | open |
| `stream-name-taken` | `+0x258E3B2` | A streamed file registered under a name the game already has. | none | framework test | refused |
| `script-null-pointer-read` | `+0x3DE5770`, `+0x3DE5F4F` | The story script reads or writes a field of an object that is not there. | none | none | open |
| `skeleton-element-past-end` | `+0x4DA10B9` | A skeleton element looked up past the last one, as a breakable object updates. | none | none | open |
| `entity-lookup-destroyed` | `+0xD3506D` | A script's handle still leads to a car that was destroyed. | none | none | open |
| `listener-list-unmapped` | `+0x4E98DDF` | The listener broadcast walks a list that is no longer there. | none | none | open |
| `handling-name-unknown` | `+0x54D0809` | A car whose variation names a handling the game does not have. | none | none | open |
| `vehicle-part-walk-endless` | `+0x7CA89A` | A car's chassis part that lists no parts is put on again and again. | none | none | open |
| `freed-model-part` | `+0x5065288` | A person's model part looked up in a model resource that was freed. | none | none | open |

## Causes

**`listener-list-first`.** The loop reads each listener and its vtable without checking either. Reached: playing with other players near (crash reports).

**`listener-list-second`.** The loop reads each listener and its vtable without checking either. Reached: playing with other players near (crash reports).

**`dependency-walk-empty-slot`.** The adder (`+0x4ECE180`) raises the slot count before it stores the dependant, so a walk on another thread can read a counted slot that is empty. Reached: many vehicles made and deleted at once.

**`instance-reference-missing`.** The fast path raises the reference of the instance its lookup found, found or not. Reached: the player's model changed quickly, near traffic.

**`instance-reference-callers`.** The caller reads the instance its global holds without checking it is there. Reached: the player's model changed quickly, near traffic.

**`instance-release-null`.** The release lowers the count of what it was given without checking it. Reached: the player's model changed quickly, near traffic.

**`stream-reference-dead-handle`.** The release reads the handle's entry after its liveness test said it is dead. Reached: the player's model changed quickly, near traffic.

**`deferred-command-queue-full`.** The queue ends the game (`int3`) when its ring has no room for one more command. Reached: a resource calling `DISABLE_AMBIENT_ROAD_POPULATION` every frame.

**`ped-array-first`.** The loop gives each entry to a type check without checking the entry. Reached: the player's model changed while peds are near.

**`ped-array-second`.** The loop gives each entry to a type check without checking the entry. Reached: the player's model changed while peds are near.

**`pending-creation-set-full`.** The insert writes past the set's end once it holds its capacity. Reached: 150 vehicles made in one tick.

**`new-object-component-copy`.** The component lookup reads the new object's list without checking it, and the copy does not check its target. Reached: many shared cars made and removed quickly (a crash report).

**`vehicle-gears-no-gearbox`.** The worker reads the gear count through the gearbox lookup's answer unchecked. Reached: the native on a vehicle without a gearbox.

**`vehicle-gears-set-no-gearbox`.** The worker gives the gearbox lookup's answer to the setter (`+0x24E58A0`) unchecked; where in the setter it faults was not read. Reached: the native on a vehicle without a gearbox.

**`ped-max-health-no-record`.** The worker has a record made when there is none and reads it unchecked; the maker may refuse. Reached: the native on a driver of the game's own streets, a few seconds after a join.

**`ped-health-no-record`.** As `ped-max-health-no-record`, in the worker that sets the health. Reached: the native on a driver of the game's own streets, a few seconds after a join.

**`seat-component-missing`.** The workers read the seat component lookup's answer unchecked. Reached: either native on a vehicle without a seat component.

**`vehicle-window-bones-missing`.** The model is not loaded yet: the door and window natives need its bones. Reached: a crash report.

**`seat-index`.** The game checks the number against the vehicle only after it has looked the seat component up; the framework holds the number to -2 to 14. Reached: `SET_PED_INTO_VEHICLE` with seat 40.

**`script-call-stack-full`.** A script restarts another that is running, in a loop, until its own call stack (frames of `0x38` bytes) is full, and the game ends itself. Reached: Photo Mode opened many times in a row; the story restarting.

**`story-restart`.** The same family as a script's full call stack; the program is not known here. Reached: playing with other players near (crash reports).

**`script-tick-thread`.** Particular to a thread another program made. Reached: playing with other players near (crash reports).

**`blip-owner`.** A blip made outside a script thread's scope. Reached: playing with other players near (crash reports).

**`second-game-start`.** Two games share one save and one runtime folder. Reached: Play pressed twice.

**`hang-kill`.** The title's heartbeat stood still; the runtime samples where the game stood. Reached: a long stall.

**`full-component-pool`.** The take ends the game (`int3`) when the pool's free list is empty; the guard gives no part, which the task checks for. Reached: driving a parked car, alone on a server (seen once).

**`target-scan-list`.** The reset calls through a list whose memory was reserved and never committed. A stub cannot see that, so a fault handler takes this one fault and goes on as if there were no list. Reached: playing with other players near (crash reports).

**`body-link-gone`.** The step checks the link, then reads it again while another thread may clear it; the guard reads it once and takes the step's way without one. Reached: a person moved out of a moving car (seen 2026-12-19).

**`gone-target`.** The check resolves the target's handle and reads the answer unchecked; the guard answers as the game does for a gone target. Reached: a car's copy taken over (seen 2026-12-19).

**`bone-target-gone`.** The entity and its link are used unchecked; the guard adds nothing, the function's own way. Reached: police aiming at a copy whose person was just retired (seen 2026-12-20).

**`scene-list-processor`.** A worker calls the processor the list keeps without checking it; the guard skips the call. Reached: another player's copy taken away after a fight (seen 2026-12-14 and 2026-12-21).

**`ped-teardown-link-set`.** The teardown reads the task's owner unchecked; the guard returns from it. Reached: another player's copy seated in a car (seen 2026-12-19).

**`ped-teardown-link-clear`.** The teardown reads the task's owner unchecked on its way out; the guard clears nothing. The offset is read from the code, not from a report. Reached: not seen on its own; the same teardown as the link set.

**`ped-teardown-owner-match`.** The match passes the owner on unchecked; the guard answers no match. Reached: a person's task ending with its owner gone (seen 2026-12-20).

**`owner-map`.** One job grows the map while another reads its old buckets; the guard lets one job in at a time. Reached: many people about (the commonest crash with three to six players).

**`owner-map-reader`.** The same map; the guard shares the first job's lock. Reached: many people about.

**`task-link`.** The link is not owned, so its memory may be used again; the guard checks the object's vtable first. Reached: big crowds.

**`task-link-twin`.** The same code as the first task's; the same check. Reached: big crowds.

**`record-owner-gone`.** The record's owner is read unchecked while the person is taken down. Reached: playing with other players near (crash reports).

**`person-entering-no-record`.** The record is looked up by the person's handle and read unchecked; some people of the street have none. Reached: playing with other players near (crash reports).

**`update-handle-gone`.** The update checks its handle at the start and looks it up again unchecked at the end. Reached: playing with other players near (crash reports).

**`part-entity-gone`.** The link is checked once at the start and read again after calls that may clear it. Reached: five to seven players about.

**`part-entity-kind`.** The link is checked once at the start and read again after calls that may clear it. Reached: five to seven players about.

**`part-entity-nearby`.** The link is checked once at the start and read again after calls that may clear it. Reached: five to seven players about.

**`part-body-gone`.** The update calls through the body its handle finds without checking it found one. Reached: two players' cars bumping (seen 2026-12-21).

**`ranked-parts-full`.** The list is as long as an earlier count that leaves some parts out; the guard skips a part with no room left. Reached: two and five players about.

**`vehicle-record-missing`.** The update tests the first record only and reads the second unchecked. Reached: playing with other players near (crash reports).

**`closest-vehicle-without-seats`.** Its filter reads the seat component lookup's answer unchecked; the call is repaired to give a blank component. Reached: the native near a vehicle without a seat component.

**`entity-update-no-object`.** The pointer is used without a look; the guard takes the update's own way past the call, as for an entity marked to be passed over. Reached: many cars and people made and removed, not on demand (seen once).

**`wheel-car-instance-missing`.** The lookup reads the instance without a look; the guard answers nothing found. Reached: many copies of cars made at once, not on demand (seen once).

**`siren-control-part-missing`.** A car just made has no control part yet; the guard returns without setting anything. Reached: the siren native on a car just made (seen once, in a player's report).

**`siren-control-part-missing-2`.** The same code as the first setter; the same guard. Reached: not seen; found by reading the same code as a crash that was.

**`attach-mark-part-missing`.** Most callers check for the part and this one does not; the guard returns without the mark. Reached: seconds after a player came near another who held something (seen once).

**`new-entity-bone-missing`.** The model's bone data is read without a look; the guard takes the function's way for a model without that bone. Reached: many cars made after a teleport, not on demand (seen once).

**`ped-writhe-part-missing`.** The native reads a flag of the part at once; the guard answers no. Reached: a script asking about a street person (seen in a player's report).

**`task-tree-missing`.** The native hands the tree on without a look; the guard finds no task. Reached: not seen; found by reading the same code as a crash that was.

**`scenario-task-tree-missing`.** The native reads the tree without a look; the guard answers 0. Reached: not seen; found by reading the same code as a crash that was.

**`handle-sweep-shrunk`.** The count read again can be below the entries still to visit, and at 0 the index wraps; the guard ends the sweep through its own end. Reached: two players and many street people (seen twice).

**`timed-value-no-variants`.** The item's array of variants is read without a look; the guard answers the function's value for an unknown entry. Reached: seconds after a far move of the player, not on demand (seen once).

**`timed-colour-no-variants`.** The same read as the value's; the guard answers the table's default colour. Reached: not seen; found by reading the same code as a crash that was.

**`stream-reference-add-dead-head`.** The old first entry's liveness test finds it dead, and the add reads through it anyway; the guard starts a chain of its own, as for an empty one. Reached: seconds after a far move of the player, not on demand (seen once).

**`job-wait-slots-full`.** The search for a slot stops the game (`int3`) instead of waiting; the guard waits a millisecond and searches again. Reached: ten seconds after a player was moved into a new session (seen once).

**`loading-screen-before-buffers`.** The render thread can draw before the graphics setup ran, and the buffer stops the game (`int3`); the guard leaves the picture out until the buffer is there. Reached: a cold start (a few in a hundred on a test machine).

**`freed-part-layers`.** The drawn part keeps the list's address without a reference, and the list goes when the part is taken off; the guard answers nothing to draw when the list has no vtable of the game's before it or holds more than its room. Reached: not reproduced on demand; seen once about a minute and a half after many parts of a street car in view were changed.

**`car-bone-matrices-missing`.** The placing clears a mark in each bone's matrix without a look; the guard takes the function's own way out, and the car's bones keep their place for that frame. Reached: many cars about, not on demand (seen once).

**`prop-holder-gone`.** The letting go reads the person who held the prop without a look; the guard takes the function's own way out when the holder is gone, and the prop is not let go that once. Reached: not reproduced on demand; reported once, right after a person in a scenario was removed.

**`list walk`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`part update`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`empty getter`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`part place`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`vehicle update lookup`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`update allocation`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`update record`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`update array`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`update array scan`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`vehicle update boundary`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`vehicle later consumer`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`vehicle motion boundary`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`vehicle motion consumer`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`vehicle part set`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`vehicle collision target`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`vehicle part physics`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`linked object`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`ground check`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`world unload`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`vehicle contact surface`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`missing movement`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`contacts given back`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`held object`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`vehicle piece`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`missing list`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`model part`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`driver's animation`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`handbrake`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`vehicle controls`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`blip lookup`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`frame flip`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`missing model info`.** The game reads through a pointer it does not check; the guard checks it and takes the function's own way out. Reached: playing with other players near (crash reports).

**`vehicle-destroy-gone`.** The destroy (`+0x2363D20`) looks the vehicle up by its own handle (`+0x4DB6340`) and reads the answer unchecked: 0 when the handle's slot is free. Reached: a traffic car the game removed, destroyed again by the code that took it over.

**`script-fire-owner`.** The native makes the fire, then files it in the running script's handle list without checking there is one. Reached: `START_SCRIPT_FIRE` called between the game's script runs.

**`freed-ped-slot`.** The game prunes freed slots from its ped lists, but a timed job walks the same lists without checking a slot is still in use, and reads through a null object. Reached: seen after a lost connection, and while falling under the map.

**`stream-name-taken`.** The registration (`+0x258E220`) stops the game (`int3`) when the name belongs to one of its own assets. Reached: a server's stream file named like a stock model or texture.

**`script-null-pointer-read`.** Two of the script interpreter's instructions go through a pointer off the script's stack without a look (the read often after a change of the player's model). No guard: the only way out ends or unwinds the script's run inside the interpreter, and the framework's own script thread runs the same program. Reached: player reports, half of them after a change of the player's model.

**`skeleton-element-past-end`.** The walk over the skeleton's parts does not stop at their count. No guard: the function has no answer for "not found", and every caller reads the element at once, so a guard would have to make one up. Reached: one old player report, never seen again.

**`entity-lookup-destroyed`.** The typed lookup calls through what is left of the entity's vtable. No guard: the check would sit in the lookup every entity native goes through, on one report; the framework's natives refuse a handle the game's lookup does not find. Reached: one player report, from a car native.

**`listener-list-unmapped`.** The list pointer looks good and points at nothing. No guard: no stub can tell that without a memory query on a function with more than a thousand callers. Reached: seconds after a far move of the player (one report).

**`handling-name-unknown`.** The handling is looked up by name and copied without a look. No guard yet: only a car a server adds can name one, and servers do not give the game cars yet. Reached: a server with added cars (one player report).

**`vehicle-part-walk-endless`.** Putting a chassis part on calls itself for every part without parts of its own, this one included, until the stack is full. No guard yet: only a car a server adds can have such a chassis. Reached: a server's menu making the same added car (two player reports).

**`freed-model-part`.** The lookup calls through the resource's first field, which a freed block has cleared. No guard: the test would read through a register whose meaning at the place no byte of the game's code there shows, so it could fault where the game does not. Reached: a test with two games and shared traffic (seen once).
