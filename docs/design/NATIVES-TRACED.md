# Natives traced: peds, objects, doors and appearance

The natives the shared world's peds, objects and doors use, traced in the game executable:
each handler's address, what it calls, and how it reads its argument cells. The table
(`crates/romevi-natives/data/natives.tsv`) marks these rows `traced`; the call sites are
`crates/romevi-client/src/world/peds/` and `world/objects/`.

Build: `game_scarlett_master.exe`, Xbox Series build 1.0.2.1. Offsets are from the image base
(`0x140000000` in the file).

**Status.** All of this was found statically: disassembly and the call graph. None of it has
run in the game under ROME VI. The object creation and the weapon give use the layouts with
which vicehook made objects and gave weapons in the game. [What the game must
confirm](#what-the-game-must-confirm) lists what is left.

**Regenerating the table.** `tools/natives/generate.py` rebuilds `natives.tsv` from its
sources, then applies its `CORRECTIONS` and `tools/natives/traced.tsv`: one row a native whose
handler was read (its name, confidence, result, parameters and flags; an empty field keeps the
sources'). `python tools/natives/generate.py --table-only` applies `traced.tsv` to the table as
it is and rewrites `docs/natives/`, for when the sources are not at hand. A row's confidence
`traced` means its cells were read in the handler (the name stays the sources'; a leading `_`
still marks it unproven); `traced-descriptive` means the native had no name and the name given
says what the handler was seen doing, nothing more.

Rows read since December 22 are in `tools/natives/traced/`, one file per part of the natives, with
the evidence in [natives-traced/](natives-traced/) under the same name:
[tasks, peds and vehicles](natives-traced/tasks-peds-vehicles.md),
[the world and graphics](natives-traced/world-and-graphics.md),
[players, scripts and the interface](natives-traced/players-scripts-ui.md). They are applied after
`traced.tsv`: a field that is not empty replaces the one there, and a native that gets another
name keeps the earlier one as an alias. Two of the files that give the same field different values
stop the generator.

## How a handler reads its cells

A handler takes a context in `rcx`. `[ctx+0]` points to the argument cells, which are 8 bytes
each. `[ctx+8]` points to the result, and `[ctx+0x10]` holds the argument count. A negative
count makes the handler write its own 64-bit hash. Every handler takes the lock at `+0x4B40`
and leaves by a tail jump to `+0x4D9DAB0`. The table below says what each cell is, by how the
handler reads it:

- **Entity, Ped, Vehicle, Object:** a 16-byte GUID in two cells, resolved by `+0x526E340` (or
  `+0x7BA630`).
- **Vector3:** two cells, `x | y << 32` and then `z`.
- **BOOL:** read with `cmp dword … , 0` or `setne`.
- **float:** read with `vmovss`.
- **int or Hash:** a dword read.
- **Hash64:** a full qword read. In the framework, `Hash64` is the only number type that keeps
  all 64 bits; `Any` and `int` are cut to 32.

## Evidence

| Native | Handler | Worker and what it reaches | Cells read | Signature now |
|---|---|---|---|---|
| **Weapons** | | | | |
| `GET_CURRENT_PED_WEAPON_ENTITY_INDEX` `0x650F4A03C4C6F56C` | `+0x4A82850` | the weapon object at an attach point of the ped | ped 0-1; 2 dword (attach point; the game's scripts pass 0) | `Entity (Ped, int attachPoint)` |
| `_ADD_WEAPON_OBJECT_COMPONENTS` `0x7EB4D8252084C7E1` | `+0x4A7E7C0` | `+0x4ABDAB0`: entity `+0x133BBD0`, its weapon component (`+0x4F39FD0` on entity `+0x9C`); one request of at most 0x28 keys to add (each looked up in the attachment table, an unknown one skipped), handed to the weapon `+0x3B16CB0` | object 0-1; 2 a pointer to an array: count `u32` at `+0x08`, item size `u32` at `+0x10`, items from `+0x28` | `BOOL (Object, Any list)`; 1 when the object is a weapon and the list is not empty (not that a part went on) |
| `_REMOVE_WEAPON_OBJECT_COMPONENT` `0x097C22FBD51D88D4` | `+0x4A8D440` | `+0x4AA4F10`, the same lookups and request, one key to take off | object 0-1; 2 dword (attachment key) | `BOOL (Object, int key)`; 1 when the object is a weapon |
| `_REMOVE_WEAPON_OBJECT_COMPONENTS` `0x6F96CA1470CDD36D` | `+0x4A8D4A0` | `+0x4AA4E60`, as add, keys to take off | as add | `BOOL (Object, Any list)` |
| `_IS_WEAPON_MOD_ON_WEAPON_OBJECT` `0x0BBE7D0D80981DB3` | `+0x4A8B2B0` | `+0x4AA68C0`, the weapon component's fitted keys | object 0-1; 2 dword (attachment key) | `BOOL (Object, int key)`; 1 when the key is on it |
| `VI_GIVE_ITEM_TO_PED_ASYNC` `0xF6B90B9A3B4F8493` | `+0x4A87F20` | `+0x192CE10`; request check `+0x192DA80`; item lookup `+0x81790` (weapons only, by key); token `+0x192D3C0` | ped 0-1; a 48-byte request in cells 2-7, copied; 8 qword (cancel token); 9 dword (task-type token) | `Any (Ped, Any×6, Any taskContext, int closedTaskType)`, returns a script task |
| `SET_CURRENT_PED_WEAPON` `0xAB6883F352096D4D` | `+0x4A8ECA0` | `+0x4AA2E50` → `+0x1AEEA70(ped, weapon)`, which finds a weapon the ped owns and does nothing without one | ped; 6 dwords | `void (Ped, Hash32 weapon, BOOL equipNow, int attachPoint, BOOL, BOOL, int)`; selects only |
| `_GET_PED_CURRENT_HELD_WEAPON` (`GET_SELECTED_PED_WEAPON`) `0xA8FED2547BDA3A0F` | `+0x4A85C40` | `+0x213C790` | ped | `Hash (Ped)` |
| `_GIVE_WEAPON_COLLECTION_TO_PED` `0x338DA2FB7665FB50` | `+0x4A87EA0` | `+0x213C2C0` → `+0x19B0140` → `+0x4DD290`; synchronous | ped; 2 dwords | `void (Ped, Hash32 collection, Hash32 reason)`: a loadouts collection, not one weapon |
| `_REMOVE_WEAPON_FROM_PED_BY_GUID` `0x6E7EEB7AAE3C48EA` | `+0x4A8D3D0` | `+0x4AA4F90` | ped; 2 qword (pointer); 3 dword | `int (Ped, InventoryGuid*, Hash32 reason)` |
| **Vehicle parts** | | | | |
| `VI_APPLY_VEHICLE_LOOK_RECIPE` `0xF8D9720AB9633C40` | `+0x4A7E390` | `+0x4ABE000` → `+0x3D1E490`, which looks the key up in the parts table and fits it | vehicle 0-1; 2 dword (part key) | `void (Vehicle, Hash32 recipeHash)` |
| `VI_REMOVE_VEHICLE_LOOK_RECIPE` `0xBAF45734DD937C4E` | `+0x4A8CF40` | `+0x4AA5360`, the same lookup, the part taken off | as apply | `void (Vehicle, Hash32 recipeHash)`; the game's scripts take a slot's part off before fitting another |
| `_GET_VEHICLE_MOD_ITEM_SLOT` `0xAC7E989CA0303B7A` | | `+0x3817BC0`, the part's slot in the parts table | 0 dword (part key) | `Hash32 (Hash32 part)`; -1 for an unknown part |
| **Animations** | | | | |
| `PLAY_ENTITY_SCRIPTED_ANIM` `0xB818030E885E113A` | `+0x44C15B0` | `+0x44F2930`: ped, object or vehicle; task ctor `+0x4A4E870(task, args+8)`; given as script task `0x97` (`0x98` secondary) | entity 0-1; 2 pointer to a struct | `void (Entity, Any* args)` |
| `REQUEST_ANIM_DICT` `0xCDE06B4B579D5D52` | `+0x4469DE0` | hash-map lookup `+0x446BE10` / `+0x446CCC0` | 0 dword | `void (Hash animDict)` |
| `HAS_ANIM_DICT_LOADED` `0xFF64BF35D8009017` | `+0x4469400` | as above | 0 dword | `BOOL (Hash animDict)` |
| `DOES_ANIM_DICT_EXIST` `0xF280EAF2AC80BB34` | `+0x4468BB0` | `+0x446D550` | 0 dword | `BOOL (Hash animDict)` |
| `REMOVE_ANIM_DICT` `0xAC5CC2B9B89CEBAF` | `+0x4469C50` | `+0x446C130` | 0 dword | `void (Hash animDict)` |
| **Relationship groups** | | | | |
| `ADD_RELATIONSHIP_GROUP` `0xD6A6DBC9C781CF9A` | `+0x4BC66A0` | `+0x4BEF710`: nothing for 0; key `+0x29EA5C0`, manager `+0xA54D90`, add-or-find `+0xD3B910`; writes the group to `*out` and returns `out != 0` | 0 dword; 1 pointer | `BOOL (Hash name, Hash* groupHash)` |
| `SET_RELATIONSHIP_BETWEEN_GROUPS` `0xC8A5C85240DA1476` | `+0x4BDB410` | `+0x5E8EC60`: finds both groups (`+0x113960`) and does nothing if either is missing or the relation is above 5 | 3 dwords | `void (int relation, Hash, Hash)` |
| `SET_PED_RELATIONSHIP_GROUP_HASH` `0x7D62226D37F58B53` | `+0x4BDA5D0` | `+0x1742A40`: finds the group (`+0x113960`) and does nothing without it | ped; 2 dword | `void (Ped, Hash)` |
| `REMOVE_RELATIONSHIP_GROUP` `0x54C6C25D4945DBBB` | `+0x4BD4700` | `+0x5E8EF20` | 0 dword | `void (Hash)` |
| **Doors** | | | | |
| `_GET_DOOR_FROM_HASH` `0xB8F41C8FCC445A9F` | `+0x3CD1B00` | `+0x3CE29D0` → `+0x3CE19D0`: the door map (buckets at `0x7C22890`, count at `0x7C22898`), filled only from game data (`+0x14A4A50` ← `+0x2721E80`); returns the record's `[+0x10]` | 0 dword | `Hash64 (Hash doorHash)` |
| `_GET_DOOR_FROM_ENTITY` `0x00D31BCE46639701` | `+0x3CD1AA0` | `+0x3CE29F0` | object 0-1 | `Hash64 (Object)` |
| `_SET_DOOR_LOCK_STATE` `0x1DE879FD25AF2169` | `+0x3CD6E00` | `+0x3CDE040` → `+0x2C13060` → `+0x686700`, which looks the full 64-bit handle up in a hash table; the state goes to the component's `+0x10` | 0 qword; 1 dword | `void (Hash64 door, int lockState)` |
| `_GET_DOOR_OPEN_RATIO` `0x568293CB26F4DBBC` | `+0x3CD1BB0` | `+0x3CE2960` → `+0x686700`; a half float at `+0xE4` | 0 qword | `float (Hash64 door)` |
| `_SET_DOOR_OPEN_RATIO` `0xD86113579EC79365` | `+0x3CD6E50` | `+0x208DA80` | 0 qword; 1 float; 2 BOOL; 3 byte | `void (Hash64 door, float, BOOL, int)` |
| `_IS_LOCKED_DOOR` `0x3ADEA79DDF95AD81` | `+0x3CD44A0` | `+0x3CE1100` → `+0x686700`; flags at `+0x34` | 0 qword | `BOOL (Hash64 door)` |
| `IS_DOOR_CLOSED` `0xEEBA5EB63ACE1175` | `+0x3CD3FE0` | `+0x3CE1310` → `+0x686700`; half float at `+0xEA` | 0 qword | `BOOL (Hash64 door)` (was `Hash`) |
| `_HAS_DOOR_BEEN_REGISTERED` `0xFE4F0AC3A113154B` | `+0x3CD37E0` | `+0x3CE16F0` → `+0x686700` | 0 qword | `BOOL (Hash64 door)` |
| `_GET_OBJECT_FROM_DOOR_HASH` `0x99F2649F4A35382E` | `+0x3CD3160` | `+0x3CE1980` → `+0x3CE19D0` (the door map) | 0 dword | `Entity (Hash doorHash)` |
| `GET_CLOSEST_OBJECT_OF_TYPE` `0xB6C9BC961EBC05DD` | `+0x4C132F0` | `+0x4C20020` | coords 0-1; 2 float; 3 qword (model key); 4 not read; 5 BOOL (when true, it asks a manager and may give nothing); 6 not read | `Object (Vector3 coords, float radius, Hash64 modelKey, BOOL, BOOL, BOOL)` (was an entity and a 32-bit hash) |
| **Creating and reading** | | | | |
| `CREATE_OBJECT` `0x62D7F2A8EC299D67` | `+0x4C12A70` | `+0x4C21710` → token `+0x192D3C0(&cell8, cell9)`; returns a script task, not an object | 0 qword (model key); coords 1-2; 3, 4 BOOL; 5 not read; 6 BOOL; 7 int; 8 qword (cancel token); 9 dword (task-type token) | `Any (Hash64 modelKey, Vector3, BOOL, BOOL, Any, BOOL, int, Any cancelToken, int taskTypeToken)` |
| `VI_CREATE_OBJECT_ASYNC` (`CREATE_OBJECT_NO_OFFSET`) `0xB5D931480F975EE7` | `+0x4C129C0` | `+0x4C22070`; a script task | 11 cells; model key first, task-type token last | `Any (Hash64 modelKey, Vector3, BOOL×2, Any, BOOL×2, int, Any cancelToken, int taskTypeToken)` |
| `GET_ENTITY_HEALTH` `0x158C3F087DC97878` | `+0x3C09F50` | `+0x5DAB190`: resolve `+0x7BA630`, health `+0x2BA4E0`, a float rounded down (1 when between 0 and 1) | entity | `int (Entity)` |
| `SET_ENTITY_HEALTH` `0x742054EA53D89812` | `+0x3C13BE0` | `+0x3C273D0` | entity 0-1; 2 dword; killer 3-4; 5 BOOL; 6 tested as BOOL | `void (Entity, int, Entity killer, BOOL, BOOL)` |
| `SET_PED_ARMOUR` `0x344739AAF8F29535` | `+0x4BD7A70` | `+0x4BE2430`: armour component `+0x24D7FB0`; `amount × 1000` to `+0x2D9E200`, or 0 and below to `+0x2D9E220` | ped; 2 dword | `void (Ped, int amount)` |
| `SET_PED_MAX_HEALTH` `0xB0CBE62C0A09C873` | `+0x4BD9830` | | ped; 2 dword | `void (Ped, int)` |
| `SET_ENTITY_VISIBLE` `0x37B27ED0E86B4B03` | `+0x3C14F80` | | entity; 2 BOOL | `void (Entity, BOOL)` |
| `SET_ENTITY_COLLISION` `0xF6BAC47309907DF6` | `+0x3C134D0` | | entity; 2, 3, 4 BOOL | `void (Entity, BOOL, BOOL, BOOL)` |
| **Tasks** | | | | |
| `TASK_GO_TO_COORD_ANY_MEANS` `0x8705C177A43BB734` | `+0x44C5EF0` | `+0x44E6760`; script task `0x51` | ped; coords 2-3; 4 float; vehicle 5-6; 7 not read; 8 dword; 9 float | as in the table |
| `TASK_WANDER_STANDARD` `0xD8B095E444631F88` | `+0x44CA780` | `+0x5E52770`; task `0xFC` | ped; 2 float; 3 dword | `void (Ped, float, int)` |
| `TASK_FOLLOW_TO_OFFSET_OF_ENTITY` `0xCA847381CFB51BD1` | `+0x44C58A0` | `+0x44E7D90`; task `0x44` | 0-5; 6 float; 7 int; 8 float; 11, 13 BOOL; 9, 10, 12 not read | as in the table (14 cells) |
| `TASK_COMBAT_PED` `0xF8453B7B0E991B7B` | `+0x44C4990` | `+0x44EA980`; task `0x15` | ped; target 2-3; dwords 4-7 | as in the table |
| `TASK_ENTER_VEHICLE` `0xB92F63573DF1AF55` | `+0x4BFA020` | `+0x5803700` → `+0x5803780` | ped; vehicle; int; int; float; int | as in the table |
| `TASK_LEAVE_VEHICLE` `0x5B6F41FD2C24319E` | `+0x44C74A0` | `+0x44E1EA0` → `+0x44E1F00` | ped; vehicle; 4 int; ped 5-6; 7 qword; 8 dword | as in the table; synchronous |
| `TASK_STAND_STILL` `0x126CE6A66E641EC1` | `+0x44C84E0` | `+0x5E52B90`; task `0xB4` | ped; 2 int | `void (Ped, int)` |
| `GET_SCRIPT_TASK_STATUS` `0x79CD772A880E4147` | `+0x44BF470` | `+0x44F5070`: id `0x7D` read as `0x7E` (`+0x44D1860`); ids `0xCD`-`0x10A` go to `+0x1246980`, the rest to `+0x1F7CC40`, which returns the status byte at `+0x12C` of the ped's script-task record when the record's id at `+0x128` matches (or for id 0); anything else returns **7** | ped; 2 dword | `int (Ped, int taskId)` (was `Hash taskHash, BOOL`; the BOOL is not read) |

None of the task natives touches the task-type token (`+0x192D3C0`): they are synchronous.

### Script task ids

`GET_SCRIPT_TASK_STATUS` takes the game's script task id. The id is what each task's worker
gives to `+0x1A5F680` in `r8d`, not a hash. The ids follow the task names in alphabetical
order:

| Id | Task | Id | Task |
|---|---|---|---|
| `0x15` | `TASK_COMBAT_PED` | `0x51` | `TASK_GO_TO_COORD_ANY_MEANS` |
| `0x30` | entering a vehicle or transport | `0x8A` | `TASK_PAUSE` |
| `0x35` | leaving a vehicle (`+0x44E1F00`) | `0x97`, `0x98` | `PLAY_ENTITY_SCRIPTED_ANIM` |
| `0x40` | `TASK_FOLLOW_NAV_MESH_TO_COORD` | `0xB4` | `TASK_STAND_STILL` |
| `0x44` | `TASK_FOLLOW_TO_OFFSET_OF_ENTITY` | `0xFC` | `TASK_WANDER_STANDARD` |
| `0x4E` | `TASK_GO_STRAIGHT_TO_COORD` | | |

### The animation block

`PLAY_ENTITY_SCRIPTED_ANIM` (`+0x44C15B0`) takes the entity (cells 0-1) and, in cell 2, the
address of a block. Nothing reads its first 8 bytes: in a script it is an object of the script
heap (the handler marks the GC card of the slot holding the address when it points into the
heap), and those are its header. The worker `+0x44F2930` reads the block's `+0x34` and `+0x40`
and hands `block + 8` to the task's constructor `+0x4A4E870`, which allocates a 0x200-byte clip
request and copies the fields into it and into the task. Offsets below are from the block's
start (`romevi_game::spawn::anim_field`; subtract 8 for the constructor's).

| Block | Type | What the code does with it | What it is | Sure | ROME VI puts |
|---|---|---|---|---|---|
| `+0x00` | 8 bytes | not read | script header | high | 0 |
| `+0x08` | u32 | gates the next four (none taken when 0); the request's `+0x70`; the task looks it up in the anim-dictionary map `0xAB3CE88` (the map `HAS_ANIM_DICT_LOADED`'s worker `+0x446CCC0` searches) | clip dictionary hash | high | `joaat(dictionary)` |
| `+0x0C` | u32 | request `+0x74`, beside the dictionary | clip hash | medium-high (the game's clip references are `{dictionary, clip}`) | `joaat(name)` |
| `+0x10` | f32 | request `+0x78` (default 0) | a phase or offset | low | 0 (the default) |
| `+0x14` | f32 | request `+0x7C` (default 1.0) | the playback speed (1.0 its own; at 0 the body holds the clip's first frame) | high (seen in the game) | the clip's rate (1.0 by default) |
| `+0x18` | f32 | request `+0x94` (default 1.0; `+0x98` defaults to 0.5) | unknown; 1.0 in a block that plays | medium (seen in the game) | 1.0 |
| `+0x1C` | f32 or u32 | request `+0xC0`, only when not 0 | unknown; 1.0 in a block that plays. An unverified reading takes it as a u32: the hash of a bone filter's name (0 all bones), which keeps a clip to some bones, such as the upper body while the legs walk. Read that way, the 1.0 ROME VI puts is the dword `0x3F800000`, a filter no name gives. Not yet seen in the game | 1.0 in a block that plays: medium (seen in the game); the filter: low | 1.0, or a script's `filter` hash when it gives one (`ScriptedAnim::filtered`, `anim_field::FILTER`) |
| `+0x20` | f32 | request `+0xDC` (default 8.0) and task `+0xA94`; the task hands it unchanged (no reciprocal) as the third argument to `+0x12D64C0` and `+0x31B1860`, which set it on the clip network (`+0x4E4DF00`, signals `0xB83C1FF0` and `0x83AEB18B`). The engine's other callers of `+0x12D64C0` pass 0.0 there (`+0xBCFD89`, `+0x19B1968`), or a value from their data with 0.25 when it has none (`+0x1C02860`, constant `+0x6159CA4`) | blend in: a duration (seconds, by the engine's 0.0 and 0.25 and the scripts' 0.125 to 1.0; the unit is not yet seen in the game). The reflected `CMGMAnimResponse`, which carries the same four flag sets, names its pair `fBlendInTime` and `fBlendOutTime` | medium-high | the script's `blendInDuration` in seconds (0.125 by default) |
| `+0x24` | f32 | request `+0xFC` (default 8.0); the task sets its `+0xA98` with it through `+0xE28390`, which keeps the value of the highest priority (`+0xA9C`) and passes it down the task's chain; a later step (`+0x4A388AD`) sets it again when the clip's own value at task `+0x918` is larger | blend out: a duration, as blend in | medium-high | the script's `blendOutDuration` in seconds (0.125 by default) |
| `+0x28` | u32 | request `+0x1A0`, beside `+0x198` (dictionary) and `+0x19C` (the second clip) | how long the clip plays, in ms; `0xFFFFFFFF` for no set length | high (seen in the game) | the animation's time left, or `0xFFFFFFFF` |
| `+0x2C` | 8 bytes | request `+0x1C4` (default 0) | unknown | low | 0 (the default) |
| `+0x34` | u32 | request `+0x1B4` (bit 0 at `+0x1B8`), task `+0x518`; with bit 0 the worker first calls `+0x4FA1860(ped + 0x9C)` and `+0x58AE6E0` on a ped | `eTaskAnimationPhysicsControlFlags` (32 flags: fits; bit 0 `TAPC_OVERRIDE_PHYSICS`) | medium | from the flags |
| `+0x38` | u64 | request `+0x1A4`, task `+0x500`; bit 0 to task `+0x9D9` | `eAnimFlags`: 1 starts the clip again at its end, 2 holds its last frame, `0x400` keeps it from playing (seen in the game) | high | from the flags |
| `+0x40` | u64 | request `+0x1AC`, task `+0x510`; with bit 0 the worker gives the task as the ped's secondary one (script task `0x98`, not `0x97`) | `eTaskAnimationAiFlags` (bit 0 `TAAF_SECONDARY`) | high | from the flags |
| `+0x48` | u64 | request `+0x1BC`, task `+0x508`; bits 0, 15 and 16 set task `+0x798` bits 2, 1 and 0 | `eIkControlFlags` (bit 0 `AIK_DISABLE_LEG_IK`, 15 `AIK_UPPERBODY`, 16 `AIK_UPPERBODY_TAGS`); the game's script that plays a fidget as a secondary task gives `0x8000` | medium | the script's `ikFlags` (0 by default) |
| `+0x50` | f32 | request `+0x11C` (default 8.0) and task `+0xAA0` | a third blend (the anim scenes' records have a mover blend-in beside blend in and out); the game's scripts give -1.0 in 10 of their 33 calls | low | -1.0 for a script's clip (`ScriptedAnim::blending`), 8.0 for the body poses' clips |
| `+0x54` | u32 | task `+0xAF8`, only when not 0 | an option | low | 0 (default kept) |
| `+0x58` | Vector3 (16 bytes) | when any of x, y, z is not 0, task `+0xB28` = `0x18`; a transform with `+0x68` | where to play it | medium | 0 (where the entity is) |
| `+0x68` | Vector3 (16 bytes) | turned into a quaternion (the request's copy multiplies by π/180 first) | its rotation, in degrees | medium | 0 |
| `+0x78` | u32 | when not 0: request `+0x19C`, with the dictionary at `+0x198` | a second clip of the dictionary | low | 0 |
| `+0x7C` | 8 bytes | request `+0x188`, only with `+0x78` | taken with the second clip | low | 0 |
| `+0x88` | byte | task `+0x118` = its opposite (the constructor's default is 0) | unknown; a task method takes another path when `+0x118` is 1 | low | 0 (as a zeroed script struct) |

The flag sets are named by their widths and by the game's reflection data (the `rage::par` dump in
`C:\Project Americas\native-research\sources`, outside the repository): `CMGMAnimResponse` and
`CAnimSceneChangeTaskAnimationFlagsEventData` carry the same four sets (`eAnimFlags`,
`eTaskAnimationAiFlags`, `eTaskAnimationPhysicsControlFlags`, `eIkControlFlags`), and only the
physics set has 32 values or fewer. Their enum values are bit numbers. `+0xF2130`, which copies the
64-bit sets, is a plain 8-byte store: they are not pointers.

The flags a resource gives `TaskPlayAnim` are this game's `eAnimFlags` as they are
(`AnimFlags::anim`): looping 1, hold last frame 2, not interruptable 4, additive 8, extract
initial offset 16, tag sync in, out and continuous 32, 64 and 128, mover extraction 256
(`romevi_game::spawn::anim_flags`). Nothing translates GTA V's `TASK_PLAY_ANIM` flags: names,
hashes and flags of game things are the game's own. Its last argument, `aiFlags`, is the second
set, this game's `eTaskAnimationAiFlags` as they are (`AnimFlags::anim_ai`; the reflection
records name the field `AiFlags`): bit 0 `TAAF_SECONDARY` plays it as the secondary task, bit 1
`TAAF_ABORT_ON_PED_MOVEMENT`, bit 2 `TAAF_EXIT_AFTER_INTERRUPTED`, bit 3 `TAAF_FORCE_START`, bit 5
`TAAF_DONT_EXIT_ON_DEATH` (`romevi_game::spawn::ai_flags`). The IK and physics sets are 0.

An animation shows under `GET_SCRIPT_TASK_STATUS(ped, 0x97)`, or `0x98` when secondary.

## What this build has, native by native

- **Giving a weapon.** No synchronous native gives one weapon. The way to give one is
  `VI_GIVE_ITEM_TO_PED_ASYNC`, a script task: the ped, then a 48-byte request and two tokens.
  - The request: `+0x10` item key; `+0x14` preset key; `+0x18` mode 0-4 (1: an exact amount);
    `+0x1C` amount; `+0x20` an option; `+0x24` reason; `+0x28` 0, 1 or 2; `+0x2C` an option.
  - The weapon key is the 32-bit hash of the upper-case `WEAPONSPEC_…` name (for example,
    `WEAPONSPEC_PISTOL_SERVICE_DEFAULT` is `0x63701876`), not `WEAPON_…`.
  - The call needs the give task type `0x8DD851918FCDCCA4` as the calling program's token, and
    the task pinned (`+0x381A110`), polled until status 5 and released (`+0x205D410`), as
    `romevi_game::spawn` does for peds and vehicles. The task's error at `+0x20` is 0 when the
    item was given; it holds no entity.
  - The handler (`+0x4A87F20`) copies the ped (cells 0-1), the request (cells 2-7, 48 bytes),
    cell 8 as a qword and cell 9 as a dword, and calls `+0x192CE10(&ped, &request, cancel,
    token)`. The request check `+0x192DA80` reads `+0x10`, `+0x14`, `+0x18` (a jump table of
    five modes), `+0x1C` (multiplied by the mode's quantity), `+0x20`, `+0x24`, `+0x28` (0, 1 or
    2, each setting the give's options its own way) and `+0x2C`. Nothing reads `+0x00`-`+0x0F`:
    a script's struct header.
  - vicehook's working layout (vicehook 0.6.0 gave weapons in the game with it,
    `HAS_PED_GOT_WEAPON` true): request dwords `[4]` = weapon key, `[6]` = 2 (the usual
    quantity), `[7]` = `0xFFFFFFFF`, `[9]` = `0xE4DF46D5` (`joaat("Default")`, the reason);
    cells: ped (2), request (6), cancel 0, token. `romevi_game::spawn::give_request` lays out
    exactly this.
  - `SET_CURRENT_PED_WEAPON` only selects a weapon the ped already has.
  - `_GIVE_WEAPON_COLLECTION_TO_PED` is synchronous but gives a loadouts collection.
  - There is no plain `REMOVE_WEAPON_FROM_PED`. `_REMOVE_WEAPON_FROM_PED_BY_GUID` takes the
    weapon's inventory GUID. `_REMOVE_PED_WEAPONS_OF_TYPE` (`+0x4A8C060`) and
    `_REMOVE_ALL_PED_WEAPONS_OF_CATEGORY` (`+0x4A8BE80`) read only the ped and cell 2.
- **Animations.** There is no `TASK_PLAY_ANIM`. A script plays an animation with
  `PLAY_ENTITY_SCRIPTED_ANIM(entity, &args)`: [the block it takes](#the-animation-block).
  - The anim-dictionary natives take the dictionary's 32-bit hash. A string given to them is
    hashed by the framework.
- **Relationship groups.** `SET_RELATIONSHIP_BETWEEN_GROUPS` and
  `SET_PED_RELATIONSHIP_GROUP_HASH` do nothing for a group the game lacks. A resource's group
  must be added first with `ADD_RELATIONSHIP_GROUP(hash, &out)`, which adds the group or finds
  it if it is already there.
- **Doors.** The door natives take a door handle: 64 bits, looked up whole. Before this change
  the table typed it `Any`, which the framework cut to 32 bits.
  - `_GET_DOOR_FROM_HASH` finds only the doors the game's own data registers.
  - There is no `ADD_DOOR_TO_SYSTEM`, `DOOR_SYSTEM_SET_DOOR_STATE` or
    `IS_DOOR_REGISTERED_WITH_SYSTEM`. The door handlers run alphabetically by name and leave no
    gap for them.
  - FiveM's way still works: the resource picks the door, and the door is its model and
    position. Find the door's object with
    `GET_CLOSEST_OBJECT_OF_TYPE(position, radius, modelKey, false, false, false)`, then its
    handle with `_GET_DOOR_FROM_ENTITY`.
  - Model keys are 64-bit (see `romevi_game::spawn`).
- **Props.** `CREATE_OBJECT` and `VI_CREATE_OBJECT_ASYNC` give a script task, not an object.
  The handler `+0x4C129C0` reads cell 0 as a qword, 1-2 as the position, 3, 4, 6 and 7 as
  BOOLs, 8 as an int, 9 as a qword and 10 as a dword (cell 5 is not read), and calls
  `+0x4C22070`.
  - The task-type token is the last cell. With a token of 0, `+0x192D3C0` searches the program's
    task types, fails, and calls `+0x12D1D40(0, 0)`, which reads through a null pointer when a
    global count is not zero. The old call site did exactly this: it could crash the game and
    never got an object.
  - The object task type is `0x5A67CA801EB43EC7` (vicehook). vicehook's cells for
    `VI_CREATE_OBJECT_ASYNC`, with which it made objects in the game:
    `{model, x | y << 32, z, 0, 1, 0, 0, 0, 0, 0, token}`. `romevi_game::spawn::object_cells`
    lays out exactly this; the object is at the task's `+0x28`, as a ped or vehicle is.
- **Armour.** There is no `GET_PED_ARMOUR` by that name. `_GET_PED_TOTAL_ARMOUR`, an alias of
  `GET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER` (`+0x4BCDA20` → `+0x5E8F2C0`), reads a float
  through `+0xFE08B0`. Whether that is armour is not proven: `SET_PED_ARMOUR`'s component
  (`+0x24D7FB0`) is not on its path.

## What the call sites do now

- `world/peds/`:
  - Each group in the server's relationship table (`groups`) is added with
    `ADD_RELATIONSHIP_GROUP` before the relations are set.
  - A ped's own group is added before `SET_PED_RELATIONSHIP_GROUP_HASH`, so a ped that arrives
    before the table is not left out.
  - A go-to has ended when the ped is within 1.5 m of the point, or when
    `GET_SCRIPT_TASK_STATUS(ped, 0x51)` is 7.
  - A copy's weapon (the server's, a `WEAPONSPEC_` key) is given with `Creation::give` and
    selected with `SET_CURRENT_PED_WEAPON` once the give is done. A give the game refuses is
    not asked again for that ped; the weapon is selected anyway. A new ped for the copy (after
    a death) is given it again. One give starts a frame.
  - An animation task: `DOES_ANIM_DICT_EXIST`, then `REQUEST_ANIM_DICT` until
    `HAS_ANIM_DICT_LOADED`, then `PLAY_ENTITY_SCRIPTED_ANIM` through `Game::raw` with the
    framework's own block on the stack (`ScriptedAnim`). It ends when its duration passes (the
    framework then clears the ped's task, or its secondary task) or, after 500 ms, when
    `GET_SCRIPT_TASK_STATUS(ped, 0x97 or 0x98)` is 7. A dictionary the game lacks is not
    waited for.
- `world/objects/`:
  - A door is found FiveM's way. The shared door's number is first tried as the game's own door
    hash (`_GET_DOOR_FROM_HASH`). Otherwise it is the door's model key, and the door is the
    object of that model within 2 m of its position (`GET_CLOSEST_OBJECT_OF_TYPE`, then
    `_GET_DOOR_FROM_ENTITY`).
  - The 64-bit handle goes back whole.
  - A lock not applied because the door is not found yet (not streamed in) is tried again on
    the next frame.
  - A prop's copy is made with `Creation::object` once its model is loaded (one a frame), polled
    each frame, then made a mission entity and put in place. The server's frozen and hidden
    flags are applied once it exists.
- `romevi-session` `natives.rs`: the test that counts natives taking a 64-bit number now
  expects 26, not 17. The six door natives and three model-key natives were added.

## Follow-ups

Done since: objects (`Creation::object`), giving a weapon (`Creation::give`) and animations
(`ScriptedAnim`, above).

1. **Removing a weapon.** Done: `romevi_game::entities::weapons::take`. No native finds a weapon's
   inventory GUID by its key, so the game's own lookup is called: `+0x1AEEA70(ped object, key)`
   gives the item (`HAS_PED_GOT_WEAPON` and `SET_CURRENT_PED_WEAPON` use it), whose id is at
   `+0x20`, and `+0x114A4C0` takes it out, as `_REMOVE_WEAPON_FROM_PED_BY_GUID`'s worker
   (`+0x4AA4F90`) does. `_REMOVE_PED_WEAPONS_OF_TYPE`'s type values are not mapped. Not run yet.
2. **`CreateDoor` on the server.** Done (phase 5 branch): the server takes FiveM's
   `AddDoorToSystem(doorHash, model, x, y, z)`, keeping the resource's own hash apart from the
   model; views carry the hash in the object's detail beside the model and place the client
   searches with. `CreateDoor` is gone, and HOSTING.md documents the door system's functions.
3. **Blip colours, if the override does not take a `color_*` hash.** The fallback is one
   modifier per colour, added with `BLIP_ADD_MODIFIER` and taken off with
   `BLIP_REMOVE_MODIFIER`: red `0x725EA80A`, blue `0x30B73F71`, green `0xA2329CFC`, white
   `0x5C3CD939`, yellow `0xB844AAAF` (`BLIP_MODIFIER_TEMP_OBJECTIVE`). Only the framework's
   colour step (`world/marks/game.rs`) would change; the API, the wire and the server stay.
4. **Weapon attachments not used yet.** `_GET_MODIFIER_KEYS_OF_OBJECT(object, &array)` and
   `_GET_MODIFIER_KEYS_OF_WEAPON(inventoryId, guid, &array)` fill a script array (not callable
   safely from the framework); `_CAN_WEAPON_GUID_ACCEPT_COMPONENT` and
   `_GET_MODIFICATIONS_OF_WEAPON_ITEM` are named only. A weapon spec's `UsableModGroups` (nine
   unnamed group hashes) were not resolved, so which tints and finishes fit which weapon is
   unknown; what a part changes (its attribute entries) was not decoded. The give request's
   preset key (`+0x14`) is 0 or an unnamed hash in the game's scripts: giving a weapon already
   fitted through it is not understood. A server-side fit check could ship the 1,789 fit rows as
   the upgrades table ships.
5. **Vehicle parts not used yet.** `cmn_statmod_drive_4wd`, `nitrous_boost_basic` and
   `kers_boost_basic` are parts no vehicle's spec lists (whether the game fits them is
   unknown); `cmn_windows_statmod_bulletproof_01` is on 22 specs. A part's `features` point at
   stat records that were not located, so no level's numbers are known. 3,887 presets (318
   named `vehiclepreset_*`) could become a catalog kind. `_GET_MOD_KIT_ITEMS`,
   `_GET_MOD_SLOTS_FOR_VEHICLE`, `_GET_MOD_ITEMS_ON_VEHICLE`, `_GET_MOD_ITEMS_FOR_SLOT` and
   `SET_VEHICLE_MOD_KIT` were not disassembled.
6. **Animations.** The flag sets are 64 bits in the game and 32 in the API and on the wire (one
   game script uses anim bit 33; no listed clip needs it). A game that joins late starts a clip
   at its start phase, because it does not know the clip's length; the lengths are readable from
   the dictionaries' clip records if that is ever needed. Item clips (heal, pills, injection,
   eating) are played by the game's item interaction system, not by its scripts; clips whose
   names start with `i_` are a second set of the same lengths whose meaning is not known.

## Map objects: broken and looted

Traced for the broken and looted objects of the map (`romevi_game::map_objects`,
`romevi-client/src/world/map_objects/`). Read from the pools without calling the game; given
with the natives below.

- **The object pool is entry 4 of the pool table** (`hooks::sites::POOLS`, `+0xABBE7C0`), the
  same kind of pool as the vehicles' (2) and the peds' (3): slot size `0x110`, capacity 27,500;
  every live slot's kind byte (`+0x30`) is 4 and its handle's type bits are 4. Its entities'
  vtable (`+0x633E180`) answers the class id `0x9CEC50B6` in slot 1 (`+0x2BF7410`), the id the
  object natives' resolver asks for (`+0x133BBD0`).
- **Model:** `[object+0x20]` is the archetype; the 64-bit model key is at `archetype+0x60`
  (read at `+0xC5166F`).
- **Broken:** `HAS_OBJECT_BEEN_BROKEN(object, p1)` (worker `+0x4C1EB80`) is bit 1 (value 2) of
  the dword at `object+0xB0` (read at `+0x4C1EBAC`). With `p1` true it also answers true while
  bit 0 of the byte `+0x34` is clear (`+0x4C1EBB2`): pass false.
- **Looted:** `_IS_ENTITY_FULLY_LOOTED` (worker `+0x3C2C6D0`) is bit 0 of the byte at
  `object+0xEE` (read at `+0x3C2C6F9`). `_SET_ENTITY_FULLY_LOOTED(entity, looted)` (worker
  `+0x5DAA9C0`) does nothing when the bit already is `looted`; true sets bit 16 of the dword
  `+0xEC` and calls `+0x286EA90`; false undoes it (`+0x5DAAA26`: `+0x15A1C30`, `+0x15A1AB0`,
  the bit cleared, `+0x302C290`).
- **Breaking:** `_DAMAGE_OBJECT_FRAGMENT_BY_INDEX(object, index)` (worker `+0x4C20410`) refuses
  `0xFFFF` and an index at or past the fragment type's child count (the word at
  `[[frag+0x1A8]+0x36]`, checked at `+0x4C20460`), skips a child already broken (`+0x4E3F970`),
  else calls `+0x2697080`. `BREAK_ENTITY_GLASS` is in the table as traced.
- **Repair:** `FIX_OBJECT_FRAGMENT(object)` (worker `+0x4C1D070`) tail-calls `+0x2BF83F0`.
- `0xBE5AA4907B9D41DC` (table name `NETWORK_USE_LOGARITHMIC_BLENDING_THIS_FRAME`, alias
  `BREAK_ALL_OBJECT_FRAGMENT_BONES`): its worker `+0x4C1D0B0` resolves an object, takes its
  fragment instance (`+0x4E258F0`) and tail-calls `+0x2696E20`, beside the per-child breaker
  `+0x2697080`. The alias is the true meaning. Not called by the framework.
- **A script value for an object** comes from `+0x2A6520(entity, out, 2)` (`sites::OBJECT_VALUE`;
  `GET_CLOSEST_OBJECT_OF_TYPE`'s worker calls it at `+0x4C200F2`). Each value takes a slot of
  the game's handle pool, so one is made only for an object a state is given to.
- To confirm in the game: whether a broken or looted object that streams out and in comes back
  whole; whether fragment damage alone sets the broken bit on glass cases.

## An arrest

Read in the handlers, and seen in the game on 2026-12-26 with an officer a resource gave
`TASK_ARREST_PED`, on a server with no story running:

- `IS_PLAYER_BEING_ARRESTED(ped, orOnTheWay)` (`+0x3E8BB00`): the ped is the first argument (two
  cells), the flag the second. It gives a bit of the ped's state (`+0x4F68B50`: component byte
  `+0xCCC0`, bit 1), or, with the flag, also whether the ped runs task 0x53. In the game both turned
  true in the same second, about ten seconds after the order.
- On foot the arrest cuffs the player (`IS_PED_CUFFED` turns true with it), at the wheel it does not.
- The game's "Busted" screen then stays until something ends the arrest; the officer going does not.
- `RESET_PLAYER_ARREST_STATE(ped)` (`+0x3E8F900`) makes the first read false again; the cuffs stay
  until `UNCUFF_PED`. `CLEAR_PED_TASKS` is not needed for either.

The framework uses it in `crates/romevi-client/src/world/spawn/arrest.rs` (`arrest_release`).

## What the world gives

Traced for `world_loot` (`romevi_game::world_loot`, `romevi-client/src/world/systems/world_loot.rs`):
where the items lying in the world come from, and the one place they can be stopped.

- **No spawner.** `CREATE_PICKUP` registers a placement with `+0x3341CA0`; its only callers are the
  workers of `CREATE_PICKUP` and `CREATE_PICKUP_ROTATE`, so the map has no pickup placements. A bag
  of drugs on a table is an object of the map like the table.
- **An object becomes something to take** in `+0x2F7C7C0`, run over the interactive objects near
  the player: it looks its model's record up (`+0x4FA4CB0`), and gives it the pickup named at
  the record's `+0x128` (component `0x1000B`, `+0x2F7E470`) or a loot configuration
  (`+0x15A2290`, `+0x15A1570`). Its first test (`+0x2F7C906`) leaves an object whose visible bit
  (`+0x34`, bit 0, what `IS_ENTITY_VISIBLE` answers) is clear as it is, before any of that.
  `SET_ENTITY_VISIBLE` on an object sets the script's own say in that bit (`+0x2083150`, the vtable's
  slot `+0x1E0` with module 2, `+0xBA2F00`), so no other part of the game shows it again.
- **The records:** `[image+0xAB7F650]`, a sorted table at `+0x370` with a u16 count at `+0x378`,
  `{u64 model key, u64 record}`; 2,051 in the dump, 1,165 with a pickup. The pickups by how many
  models carry them: `0x4A0D7D15` `pickup_generic_loot_table` (613: 480 trading cards, jewellery,
  watches, gems, gold, masks), `0x4241F151` (247, drinks), `0x2D0C5E16` `pickup_generic_hat` (84),
  `0xE1D7A559` (62, packs, cigarettes, phones), `0x4F8D9A22` (49, snacks and cups), `0xAEE421EE` (37, cash, pills),
  `0x06F51662` (28, drugs), `0x84E77471` (12), `0x31EFF27D` (6) and `0x0D8E9AC7` (4) ammunition,
  `0x15210704` (8, models without a recovered name), `0x944D0F25` `pickup_generic_helmet` (4),
  `0x09B7A974` `pickup_generic_parachute` (2), `0x2EE8823B` armour (2), and seven with one model
  each. The pickups do not split into kinds such as jewellery and drugs one for one: jewellery and
  trading cards share one, and cash, pills and one bag of cocaine another.
- **The loot configurations:** `[image+0xA02E2C8]`, `{u64 model key, u32 configuration, u32}` at `+0x98`
  with a u16 count at `+0xA0` (`+0x1167D00`); 51 models in the dump: 37 taps, fountains and a tray of food,
  the rest a wallet, bags, a boombox and cannabis plants.
- **Guns** are laid out with models of their own, `w_preset_handgun_small_01` and thirteen like it
  (and `w_root_01`), which have no record. The entity's extension `0x76DE9E39` (one hash) seems to say
  which weapon. An object that is a weapon has the component the lookup `+0x4F39FD0` finds: column
  `0x1D` of the objects' table (columns at `+0xABBE024`, u16 indices at `+0xABBE030`).
- **What the map holds,** counted in the game's 166,072 map files (outside) and 6,308 type files (the
  insides of buildings), each by its models' keys:

  | | Outside | Inside |
  |---|---|---|
  | Guns, knives, grenades, golf clubs (`w_preset_...`) | 37 | 2,177, of them 1,721 in gun shops |
  | Ammunition with a pickup | 108 | 1,334 |
  | `prop_am_pu_ammo_exp_01a` and `..._bag_01a/b`, no pickup in the record | 6 | 113 |
  | Drugs | 163 | 1,312 |
  | Cash and medicine | 174 | 3,205 |
  | Jewellery and the rest of `pickup_generic_loot_table` | 386 | 9,304 |
  | Body armour | 7 | 173 |

  A building's inside counts once however often the building stands. No other model of these files
  whose name speaks of a gun, a magazine or ammunition has a record: boxes (`prop_am_ammo_box_01a`),
  crates, gun cases, `prop_am_weapon_mags_01a`, `prop_am_con_molotov_01a` and kitchen knives are
  decoration.
- **An object's owner** is bits 1 to 5 of `+0xB4` (`+0x1676F23`). In the dump, of 4,013 objects: 12
  on 3,277 and 15 on 534, all of them the map's furniture with population type 0; 5 on what scripts make
  (`CREATE_OBJECT`'s worker, `+0x4C21AC0`); 4, 7 and 21 to 27 on worn, carried, broken off and
  light objects.
- **Safes** are parts of the game's robbery places (`_GET_NAMED_ROBBERY_SITE_INFO` and the natives
  beside it). `_SET_ROBBERY_SAFE_STATE(object, state)` (worker `+0x446B240`) finds the object's
  part, asks it whether it is a safe (else answers false), keeps the state at `+0xF4`
  (`+0x2E04D40`) and has the contents made again (`+0x2DF0CE0`): 0 means the contents the safe
  chooses itself. The scripts give a safe already robbed `joaat("empty_safe")` (`0x11D9C27F`).
- **Cash registers** (`prop_am_till_01a` to `04a`) and the locked cash drawers
  (`prop_am_rob_drawers_secure_01a/b`) have no record and no loot configuration: they are parts of
  robbery places too, of kind 2 (the part's first method, `+0x10428B0`; a safe's is `+0x190FFF0`, kind 1),
  found at `+0x10` of the object's component in column `0x11` (`+0x1B01D0`). A part of kind 2 holds up
  to eight bundles of money (count at `+0xE4`, `0x28` bytes each from `+0xE8`: worth at `+4`, state at
  `+0xC`, from 3 on taken or lost). The game rolls them itself (`+0x1A2A780`, `+0x1A2A970`) and hands them
  out itself when the register is broken open (`+0x1247DD0`, event `0x087598E2`), with no script. Of
  a register with none it says that it is empty (state 2 at `+0x228`).
- **`_SET_ENTITY_ROBBERY_INFO(object, info)`** (worker `+0x446B7D0`) reads the type id of the script
  object at `[[info]+0x18]`: `0x4DA0B18B` is kind 2's. Its fields from `+0x08`: worth of all bundles, worth
  left, taken, lost, how many bundles (`+0x18`), a byte that leaves the bundles as they are (`+0x1C`)
  and a flag (`+0x1D`). Without that byte `+0x2E055B0` deletes the bundles and rolls new ones; a worth
  of 0 rolls none. `_GET_ENTITY_ROBBERY_INFO` fills the same object (`+0x2E054B0`). The framework
  lays the object out itself, so the setter is `framework-only`.
- **Which building an object stands in** is what `GET_INTERIOR_FROM_ENTITY` reads (`+0x7BA550`): the
  u32 at `+0xA4` with a negative low half has the inside's slot in its high half, else the low half of
  the u32 at `+0xA0` is the slot, negative outside. The insides' pool is at `[image+0x9E576C8]`, `0x150`
  bytes each, the model's 64-bit key at `+0x110`; in the dump all 534 objects with owner 15 lead to
  the prison's key. The model's name says what kind of place it is (`_gun_`, `_jwl_`, `_pwn_`, ...).
- To confirm in the game: that a store's items carry its inside and none of a neighbour's; that a
  register emptied stays empty when it is broken open and is full again after; what model and owner
  the object made from a gun's stand-in has; that a
  hidden item stays hidden and offers nothing; that a safe is empty
  after the state and full again after 0; whether anything to take has another owner than 12 and
  15 (the log's `world loot` line counts those).

## Blips, fades and passing through

**A fade out can bring the game's loading screen.** With `fadeFlag28` true, the fade starts the
loading screen once the picture is black, if a fade in has happened since the last time; the fade in that
follows takes it down. Seen in the game on
2026-12-28: `_INITIATE_SCREEN_FADE_OUT(owner, 500, 0, 0, 0, true, 0, 21)` shows the loading screen of a start,
as often as asked, and `_REVOKE_SCREEN_FADE_OUT(owner, 500, 21)` ends it.

Traced for the blip names and colours, the screen fades and passing through other players
(2026-12-19). The rows are `traced` in the table; their parameters are in
`tools/natives/generate.py`'s corrections. None of it has run in the game yet.

| Native | Handler | What it does | Signature now |
|---|---|---|---|
| **Blips** | | | |
| `_BLIP_SET_TEXT_BY_HASH` `0xDDBB343E2839E45E` | `+0x44BC690` | cells 0 and 1 as dwords to `+0x20F47F0(blip, label)`: the blip by handle (`+0x15446D0`), a text `{0, label}` built in place (`+0xC1AC80`), `+0xC1B770(blip, &text)`, the text freed (`+0xC1B950`) | `void (Blip blip, Hash label)` |
| `_BLIP_SET_TEXT` `0x6D506409F43F5177` | `+0x44BC6E0` | cell 0 a dword, cell 1 a whole cell (a script text object) to `+0x44F85E0`: the blip by handle, the object's words (`+0x2055010`), a text built from them (`+0x375E010(out, words, keep = 1)`), `+0xC1B770(blip, &text)`, freed | `void (Blip blip, Any text)`, `text` what `_CREATE_LOCALIZED_TEXT` returns: a resource cannot make one |
| `_BLIP_OVERRIDE_COLOUR` `0xB8122E322D15FD34` | `+0x44BC410` | cell 0 dword, cell 1 BOOL, cell 2 dword to `+0x44F8A80` then `+0x29E9CB0`: the blip's override record (`+0xC37410`) gets `{u8 set = 1, u32 colour}` at `+0xA0`, or the `set` byte cleared for false; returns whether the blip was found | `BOOL (Blip blip, BOOL override, Hash colour)` |
| **Screen fades** | | | |
| `_INITIATE_SCREEN_FADE_OUT` `0xF9D89F596FC8A650` | `+0x3CD38F0` -> `+0x3CE15F0` | builds a request (`+0x3CDEF00`: `+0x18` duration, `+0x1C`, `+0x20`, `+0x24`, byte `+0x28`, `+0x2C`, `+0x30` kind) and adds or replaces it (`+0x1DC53D0`) on channel 3 under a key of the calling script thread's id (`+0x4F61E80`) and `owner` | `void (Hash owner, int duration, int i2, int i3, int i4, BOOL b5, int i6, int kind)` |
| `_REVOKE_SCREEN_FADE_OUT` `0x4CEEDCC24AA10604` | `+0x3CD6350` -> `+0x3CDEE60` | the same request with only the duration and the kind, taken back (`+0x1DC5300`) | `void (Hash owner, int duration, int kind)` |
| `IS_SCREEN_FADED_OUT`, `IS_SCREEN_FADED_IN`, `IS_SCREEN_FADING_OUT`, `IS_SCREEN_FADING_IN` | `+0x3CD4910`, `+0x3CD48C0`, `+0x3CD49B0`, `+0x3CD4960` | the fade system is up (`+0x4F86320`), moving (`+0x4F86360`), out (`+0x4F86710`), and which way it moves (`+0x49BA80`) | `BOOL ()` |
| **Passing through** | | | |
| `SET_ENTITY_NO_COLLISION_ENTITY` `0x7DDC3C721FC840F9` | `+0x3C14850` -> `+0x3C262E0` -> `+0x13B7360` | both entities resolved (`+0x7BA630`); the first's physics (`+0x50BB780`) gets or refreshes an entry `{entity2, tag 0xE7A8CDF1, mode, fresh = 1}` in its list (`+0x150`, count `+0x14C`, 12 bytes each); mode 0 for `false`, 2 for `true`. **At most 20 entries**: one past that is dropped silently (`+0x13B74FC`) | `void (Entity entity1, Entity entity2, BOOL thisFrameOnly)` |
| `_REMOVE_ALL_NO_COLLISION_ENTITIES` `0xFB9CDD3093F62E7C` | `+0x3C10990` -> `+0x3C2A170` -> `+0x3BE3B50` | empties the entity's list | `void (Entity entity)` |
| `_SET_ENTITY_GHOSTED` `0x26DDBE5C164B6E62` | `+0x3C13AC0` -> `+0x5DAA970` | sets or clears bit 20 (`0x100000`) of the entity's flags at `+0x34`; what the bit does is not known | `void (Entity, BOOL)`; **not a ghost switch**: the proposed name misleads |
| `_SET_ENTITY_GHOSTED_FOR_TEAM` `0x26EA3D1B72750F90` | `+0x4C16C20` | takes the native lock and lets it go | does nothing in this build |

- **A blip's name** is a 16-byte text `{char* words, u32 hash}`. `+0x375E010(out, words, keep)`
  fills it (with `keep` not 0, a copy of the words through `+0xC1B970`); `+0xC1B770` writes the
  blip's name record (`[blip+0x130]`) or queues a command with a copy, so the caller frees its
  own text. The framework makes the same four calls for `Blip`'s `label`.
- **A blip's colour** is the 32-bit hash of one of the game's `color_*` names: every style and
  modifier row of the game's blip table carries such keys. That `_BLIP_OVERRIDE_COLOUR`'s third
  argument is one is inferred, not proven: no literal reaches it in the game's scripts.
- **The no-collision list's upkeep** (`+0x55056B0`, from the physics update `+0x3BE2840` while
  the list is not empty): an entry whose entity is gone is removed; mode 0 stays until the list
  is emptied; mode 2 stays only if it was refreshed since the last upkeep, so a call with `true`
  lasts one frame. The framework passes `true` every frame, so nothing it adds outlives it.
- **A fade** is a request: the screen is black while any owner's request stands. The game's own
  scripts pass their program's name hash as the owner, 0 or 500 ms to fade out, 0 to 6000 ms to
  fade back, 0 and `false` for `i2` to `i6`, and 21 as the kind in every call.

## Appearance

Traced for wardrobe pieces, tattoos and the radar (2026-12-20). The rows are `traced` in the
table; their parameters are in `tools/natives/generate.py`'s corrections. None of it has run in
the game yet.

A ped in this game is a model wearing items (a 32-bit key, the hash of the item's lowercase
name) and kits (a kit groups items; for a style the kit's hash is the item key). Every part of a
person is an item of a category (a 32-bit hash, for most the hash of a word): head, eyes, teeth,
eye caps, upper and lower body, skin, hair, hair colour, beard, moustache, eyebrows and their
colours, make-up, piercings, nails, grills, tattoos (one category a body zone) and the clothes.
There are no drawable or texture numbers, no head blend, face feature, overlay, hair colour or
eye colour native: no such name is in the table's 6,829 natives. ROME VI dresses a ped with the
game's own functions inside the framework (`romevi-game/src/outfit/`), behind `SetSkin` and
`PreviewSkin`.

| Native | Handler | What it does | Signature now |
|---|---|---|---|
| `_GET_KIT_CATEGORY` `0xDD880D8F2B9452E2` | `+0x3E862D0` -> `+0x3EB11F0` | cell 0 a dword; looked up in kit store 0 (`+0x65FB0(0, kit)`); the record's `+0x18`, or 0 when the kit is not in the store | `Hash (Hash kit)` |
| `_DOES_KIT_EXIST` `0xE1E167B6AC1CD34E` | `+0x3E83CF0` -> `+0x1A67880` | cell 0 read as a byte, cell 1 a dword | `BOOL (int store, Hash kit)` |
| `_REMOVE_OUTFIT_KIT_FROM_PED` `0xD91AA37E72B91618` | `+0x3E8F1D0` -> `+0x3E99E20` | the ped (`+0x526E340`), its model's kit store (`+0x2799490` on `[[ped+0x20]+0x60]`), the kit found there (`+0x65FB0`) and taken off by the ped's id at `+0x9C` (`+0x19E50C0(id, kit, 0)`); a kit not in that store goes through `+0x3E479A0` and `+0x27AB790(id, kit)` | `void (Ped ped, Hash kit)` |
| `_GET_ITEMSLOT_KIT_FOR_PED` `0x8822848B713C385E` | `+0x3E86040` -> `+0x3EB12B0` | the ped's component (`+0x50A16E0` on the id at `+0x9C`), the slot looked up (`+0x3997F50`); the record's `+8`, or 0 | `Hash (Ped ped, Hash slot)` |
| `_IS_PED_WEARING_ITEM_IN_CATEGORY` `0xEF6490AA6C162BBA` | `+0x3E8C160` -> `+0x3EA02F0` -> `+0x225380` | false for category 0 or no ped; an earlier read found 99 category hashes accepted | `BOOL (Ped ped, Hash category)` |
| `_IS_PED_WEARING_ITEM_WITH_TAG` `0x71047516D733B7C2` | `+0x3E8C1C0` -> `+0x3EA0270` -> `+0x27AA550` | false when either dword is 0 | unchanged: `BOOL (Ped, int, int)` |
| `_ADD_INVENTORY_ITEM_TO_PED` `0xCB938A84ADA7AA53` | `+0x3E829C0` -> `+0x3EB9110` | the ped, a dword refused at `0xFFFF` as a collection is, then a wait (below) | `Any (Ped, int collection, Any wait, int waitSlot)`; **refused** |
| `_FETCH_OUTFIT_COLLECTION_KITS_ASYNC` `0x7CB2C44217AD78A0` | `+0x3E840E0` -> `+0x3EB5E50` | the collection's load: refuses collection `0xFFFF`, registers the wait, calls the game's collection load `+0x27993D0` with owner 6 and its callbacks | `Any (int collection, Any wait, int waitSlot)`; **refused** |
| `_FILL_OUTFIT_COLLECTION_ASYNC` `0x28C06A9D385C0DAE` | `+0x3E84140` -> `+0x3EB50E0` | cells 5 and 6 are the wait | **refused** |
| `_REQUEST_OUTFIT_NAMED` `0x9E4F889A82485E21` | `+0x3E8F720` -> `+0x3E97600` | cell 0 an outfit looked up by `+0x14739B0`; cells 1 and 2 the wait (`+0x5DC2E70`) | **refused** |
| `_REQUEST_OUTFIT_FOR_PED_FROM_KIT` `0xAAB1DA038E5C18C0` | `+0x3E8F570` -> `+0x3E98F10` | the ped, two dwords, cells 4 and 5 the wait | **refused** |
| `_REQUEST_OUTFIT_FROM_MODEL` `0xF5232E6708E87849` | `+0x3E8F5E0` -> `+0x3E98E80` -> `+0x3E987A0` | cell 0 a whole cell, a dword, cells 2 and 3 the wait | **refused** |
| `_SET_SHOW_MINIMAP_OVERRIDE` `0xA1EA197B49682366` | `+0x44C3CF0` -> `+0x44ED850` | one BOOL (`setne`), stored as a byte at `+0x488` of what `+0x178A960` returns | `void (BOOL value)` |
| `CLEAR_PED_DECORATIONS` `0x2B125D88CA7D6825` | `+0x4BC7D90` -> `+0x586CE10` -> `+0x586CE30` | takes the ped, reads its id at `+0x9C`, reaches a component at `+0x9C0`; what it clears in this game is not known | unchanged |

Handlers read only for their cells, not corrected: `_REQUEST_OUTFIT_COLLECTION` (no cell; `+0x1AD8D40`
gives the collection), `_COPY_PED_OUTFIT_TO_COLLECTION`, `_COPY_PED_BASE_OUTFIT_TO_COLLECTION` and
`_COPY_APPEARANCE_OF_PED_TO_OUTFIT_COLLECTION` (the ped and a dword; `+0x1AAB2B0`),
`_REMOVE_OUTFIT_COLLECTION_ITEM` (two dwords; `+0x2777040`), `_RELEASE_OUTFIT_COLLECTION` (one
dword; `+0x2776B30`, `+0x1AD8A70`), `_GET_ITEM_CATEGORY` (one dword; `+0x5E8C010`).
`_CREATE_PED_OUTFIT`, `SET_PLAYER_MODEL` and `IS_PED_MALE` were not read again.

### Kit listings

Traced 2026-12-20 for a clothing menu that lists a model's wardrobe. Every handler below takes
the lock at `+0x4B40` and leaves by `+0x4D9DAB0`. Three things the workers share:

- **The script machine's arrays.** `+0xAEB590(count, capacity, type)` makes an array object of
  the game's script machine (count at `+8`, capacity at `+0xC`, type at `+0x20`), `+0xE5EEE0`
  and `+0x53C7F30` put an element in, `+0x14A2360` stores an array into a script variable (with
  the script heap's write mark). A resource gets a number back from a native and cannot read
  memory: an array object's address is nothing it can use.
- **The running program.** `+0x4F61F00` reads the running script thread from thread-local
  storage (`gs:[0x58]`, `+0x1478`) and gives its program's id (`[[thread+8]+0x348]`), 0 with no
  thread. `+0x4F61F30(id)` finds the program; it returns null for id 0 or an unknown id. The
  workers that call the pair read `[program+0x248]` (the program's table of types, by a 64-bit
  type hash) with no null check.
- **The stores.** `+0x65FB0(store, kit)` finds a kit in a kit store (0 the main one);
  `+0xFB4C70(model)` finds a ped model's outfits: the model's info (`+0xBF810`), its type checked
  (`[info+0x99] & 7 == 6`), then its 32-bit name hash (`[info+0x21C]`) looked up in the table at
  `[+0x78A9640]`: a count at `+4` and 0x20-byte entries at `+8` (two dwords first, a byte at
  `+0x18`). This is the table the catalog calls "ped model to outfits".

| Native | Handler, worker | Cells read | What it does | Signature now |
|---|---|---|---|---|
| `_GET_KIT_ENTRIES_FOR_MODEL` `0xE8BF3A800EA89901` | `+0x3E86340` -> `+0x3EB1030` | cell 0 a whole cell (the 64-bit model key) | Finds the running program (no null check), looks type `0x5997E5F56D5B68C6` up in it, finds the model's outfits (`+0xFB4C70`) and returns a new script array with one element an outfit: two dwords, a zero, the byte at `+0x18`. With no model: an empty array | `Any (Hash64 modelKey)`; **refused**: faults with no game program behind the call, and the result is nothing a resource can read |
| `_GET_INCLUDED_KITS_FOR_MODEL` `0x417DA746507A12C5` | `+0x3E85BC0` -> `+0x3EB15A0` | cell 0 a dword (a kit), cell 1 a whole cell (looked up with the kit by `+0xDDDF80`: assumed the model), cell 2 a pointer | False for kit 0 or cell 1 zero. Finds the kit (`+0x3E479A0(0, kit)`), finds the running program (no null check), type `0xACDBF465B568F414`, makes a script array of the kit's members (count at `[kit+0x3C]`, 8-byte pairs at `[kit+0x40]`) and stores it through the pointer | `BOOL (Hash kit, Hash64 modelKey, Any* array)`; **refused**: the same fault, and it writes a script array where a resource gave a plain cell |
| `_GET_ALL_TYPES_OF_KIT` `0x1BA1123A4512B84D` | `+0x3E84A90` -> `+0x3EB3320` | cell 0 a dword (a kit), cell 1 a pointer | False for kit 0. Gathers the kit's types (`+0x3E4B1A0`) and appends each to the script array the pointer already holds: it reads `[[pointer]+8]` at once | `BOOL (Hash kit, Any* array)`; **refused**: a plain cell holds no array, so the first type faults on a null read |
| `_INVENTORY_GET_KIT_ITEM_DATA_AT_INDEX` `0x0328E842CB0780BF` | `+0x3E8A7C0` -> `+0x3EA7890` | cells 0, 1, 2 dwords; cell 3 a pointer | Not a wardrobe listing: an inventory by its id (`+0xB44D50` on `[+0xA922BD8]`), an item instance in it (`+0xC38260`) of kind 5 or 6 (`+0xEC`); entry `index` of its list (0xD8 bytes each) copied into a record of at least 0x48 bytes, the first 0x20 through the script machine's handle copy (`+0x1079700`) | `BOOL (int inventory, int instance, int index, Any* record)`; **refused**: writes 0x48 bytes through a script-machine copy into what a resource gave |
| `_GET_KIT_TYPE` `0x8AF34C79C135154E` | `+0x3E863F0` -> `+0x3EB0F30` -> `+0x3E4B130` | cell 0 a dword | 0 for kit 0 or a kit not in store 0; else the first of the kit's types | `Hash (Hash kit)` |
| `_IS_KIT_MANAGED` `0xF56CB563EE229030` | `+0x3E8BF10` -> `+0x3EA04C0` | cell 0 a dword | False for kit 0 or a kit not in store 0; else a yes or no of the kit's category (`[kit+0x18]` given to `+0x11D6060`) | `BOOL (Hash kit)` |

Read for their calls only, signatures not corrected: `_GET_EXPANDED_KIT_HASHES` (`+0x3EB1F00`),
`_GET_EQUIPPED_ITEM_KIT_DATA_FOR_PED` (`+0x3EB21E0`), `_GET_KIT_PROPERTY_VALUES` (`+0x3EB0F40`),
`_GET_INCLUDED_ITEMS_OF_KIT` (`+0x3EB17B0`) and `_GET_IDENTIFIERS_OF_KIT_ATTRIBUTE`
(`+0x3EB1860`): every one makes or fills a script array (`+0xAEB590`), and the first two also
call the running-program pair. `_INVENTORY_GET_ALL_KIT_INFO` (`+0x3EA8570`) reads the same
inventory instance as the item-data native. None of them lists a wardrobe for a resource: the
game's own scripts get arrays from these natives and walk them, which only code inside the
script machine can do. The server's `Wardrobe` group lists a model's wardrobe instead, from a
table made from the catalog (ARCHITECTURE.md, "Wardrobes").

Calling the functions under the natives from the framework (`+0xFB4C70` and the kit store are
plain lookups) was weighed and dropped: they answer for what one game has loaded at that moment,
differ per player and need a player online.

- **The wait.** `+0x1C17700` (and its twin `+0x5DC2E70`) takes a whole cell and a dword from the
  native's cells. It reads the running script thread from thread-local storage (`gs:[0x58]`,
  `+0x1478`, the thread's `+0x20` method), then looks the dword up in that thread's program
  (entries at `+0x148`, count `+0x144`, 0x88-byte records). A negative dword goes to a static
  table or `+0x14A2270`. When the program has no entry, it calls `+0x12D1D40(0, 0)`, which reads
  `[0 + 8]` while the global count at `+0x98C16EC` is not zero: the same fault the object
  creation's zero token meets. A resource cannot give a program's entry, so the six natives that
  take a wait are refused.
- **Why natives alone do not dress a ped.** The game's own route is: request a collection, copy
  the ped's outfit into it, insert or remove items, load the collection
  (`_FETCH_OUTFIT_COLLECTION_KITS_ASYNC`), get its appearance request, wait for it, apply it,
  release. The load needs the wait above, and applying a collection that was not loaded crashed
  the game for ExtendedShops. That is why dressing is the framework's own work behind `SetSkin`.
- **Reading and removing** have natives: `_GET_KIT_CATEGORY`, `_IS_PED_WEARING_ITEM_IN_CATEGORY`,
  `_GET_ITEMSLOT_KIT_FOR_PED`, `_REMOVE_OUTFIT_KIT_FROM_PED`. A native changes one game only;
  what everyone sees and what is kept is the skin.

## What the game must confirm

- Weapon attachments (`world/attachments/`): that a part put on with
  `_ADD_WEAPON_OBJECT_COMPONENTS` shows and reads back with `_IS_WEAPON_MOD_ON_WEAPON_OBJECT`, on
  the local player's weapon and on a stand-in's; whether it stays through a holster, a weapon
  switch and a respawn; what two parts of one slot do; whether a `weapondeco_` tint and a
  `weaponkit_` key apply through the same native.
- Vehicle parts: that `VI_REMOVE_VEHICLE_LOOK_RECIPE` takes a fitted part off and the car stays
  whole; that the highest-numbered performance part is the strongest; turbo against
  supercharger on one car; whether parts go on a car someone sits in.
- Doors:
  - `_SET_DOOR_LOCK_STATE`'s values (0 unlocked, 1 locked are assumed).
  - That `_GET_DOOR_FROM_ENTITY` gives the same handle `_GET_DOOR_FROM_HASH` does for a door
    of the map.
  - That a 2 m search finds a door's object from the position a resource gives.
- `GET_SCRIPT_TASK_STATUS`: its values other than 7. Whether a finished go-to reads 7 or keeps
  its last status; the go-to's end does not depend on this, as arriving ends it too.
- `ADD_RELATIONSHIP_GROUP`: that the group it writes out equals the name's hash, as the server
  assumes (`world/rules/peds.rs` uses `joaat(name)`).
- Armour: that `_GET_PED_TOTAL_ARMOUR` reads armour, and `SET_PED_ARMOUR`'s scale (× 1000).
- Objects: that a prop's copy appears (vicehook's cells, run here from the framework's own
  script thread: the program it runs must have the object task type, as for stand-ins).
- Weapons: that a copy gets the weapon and holds it (`HAS_PED_GOT_WEAPON`); that a
  `WEAPON_…` hash a FiveM resource gives is refused (the task's error), not given as something
  else; everything about the give request beyond vicehook's working layout.
- Animations, beyond what was seen in the game (the speed at `+0x14`, 1.0 at `+0x18` and
  `+0x1C`, the length at `+0x28`, the flags at `+0x38`): the units of the blends; whether
  `+0x88` should be 1; that `GET_SCRIPT_TASK_STATUS` reads 7 once a clip has played out, and
  works for `0x98`; that `+0x10` is the phase a clip starts at; and what `+0x18`, `+0x1C`,
  `+0x2C`, `+0x54` and `+0x7C` are.
- Blips: that a label without a matching text label is drawn as written, and where the name
  shows (the map's legend, the tooltip); that `_BLIP_OVERRIDE_COLOUR` takes a `color_*` hash
  (else a colour-only modifier per colour, `BLIP_ADD_MODIFIER`).
- Passing through: that an entry on one entity is enough for the pair (the framework sets both
  directions), for a ped against a car and a car against a car, and how a stand-in the framework
  moves each frame behaves while it overlaps.
- Fades: that the pair works from the framework's script thread; what `i2` to `i6` and the kind
  are; that a request never taken back keeps the screen black.
- Appearance (`clothing-probe` steps): which `_SET_SHOW_MINIMAP_OVERRIDE` value hides the radar
  and whether it stays hidden; `_GET_KIT_CATEGORY` for a worn tattoo, a hair item and a shirt;
  whether `_REMOVE_OUTFIT_KIT_FROM_PED` takes a piece off the player's own person and whether the
  next skin puts it back; `_IS_PED_WEARING_ITEM_IN_CATEGORY` for a category the person wears and
  one they do not; what `CLEAR_PED_DECORATIONS` takes off a tattooed skin.
- Kits: what `_GET_KIT_TYPE`'s values and `_IS_KIT_MANAGED`'s yes or no mean, for a hair, a
  tattoo and a shirt (the wardrobe listing probe, step 2).

## The unnamed natives

The table's last 11 natives without a name (2026-12-20). No string, script name or earlier
title proves a name for any of them, so each has a descriptive one (`traced-descriptive`) that
says what its handler does. Their cells were already typed right; the names of the parameters
are new. None of it has run in the game yet.

| Native | Handler | What it does | Signature now |
|---|---|---|---|
| `0x94CF96E6CE45C1FD` | `+0x4BF4810` -> `+0x4C07F70` | an object from a global (`+0x4FD4560`), its radio component (`+0x1C0`) asked for its genre by `+0x245C070` (the function `_GET_ENTITY_RADIO_GENRE` uses); `0x52286504` when there is none | `Hash _GET_ACTIVE_RADIO_GENRE()` |
| `0xBE5C23272279A9D1` | `+0x4BF5660` -> `+0x2F050F0` | the dword looked up in a hash map of 16-byte entries (the lookup `_TRY_GET_MATCHING_DISPLAY_MEDIA_WITH_FILTER` also reaches); the entry's record `+0x18`, a byte; false when not found | `BOOL _IS_DISPLAY_MEDIA_FLAG_SET(Hash media)` |
| `0x37A6A63FE57FA549` | `+0x3E90DF0` -> `+0x3E95DE0` | a BOOL (`setne`) stored in one global byte when it differs; what reads the byte was not traced | `void _SET_MISC_GLOBAL_SWITCH(BOOL value)` |
| `0x72B6A7519D066200` | `+0x4C17870` -> `+0x4C191D0` | the entity as a pickup (`+0x58979E0`, else the object `+0x59AC220`), then bit 46 of the pickup's flags set or cleared by `+0x1B6FBE0`, the setter of `BLOCK_PICKUP_FROM_PLAYER_COLLECTION` (bit 43), `SET_PICKUP_HIDDEN_WHEN_UNCOLLECTABLE` (22), `_SET_ENTITY_FLAG_PICKUP_PLACED` (56) and `_SET_ENTITY_PICKUP_REGISTERED` (20) | `void _SET_PICKUP_FLAG_46(Entity pickup, BOOL value)` |
| `0xD694CD2B5ED980B4` | `+0x4BD0190` | resolves the ped (`+0x526E340`) and writes 0 to the result whatever it finds | `int _GET_PED_VALUE_ALWAYS_ZERO(Ped ped)` |
| `0xB916583434FD0762` | `+0x4509060` -> `+0x450F890` | cell 0 read as a byte, the player (`+0x4B0330`: 0 the local player); when its ped passes `+0x4E52850`, the float goes to `+0xCA4` of the record at the player's `+0x10A8` | `void _SET_PLAYER_INFO_FLOAT(int player, float value)` |
| `0xF4F8302A9720DDC6` | `+0x445C5A0` -> `+0x4488250` | the ped resolved; a record `{0xE7A8CDF1, byte, byte}` of the two BOOLs (the tag the no-collision list's entries carry) handed with the dword and the ped to `+0x2DE6450` | `void _SET_PED_TAGGED_SCRIPT_OPTIONS(int id, Ped ped, BOOL option1, BOOL option2)` |
| `0x0027EED4D15D9B32` | `+0x44608F0` -> `+0x44821C0` -> `+0x2761320` | the calling script thread's id (`+0x4F61E80`); when a global flag's bit 3 is set and the global owner id is that thread's, a global dword is set to 0 | `void _RELEASE_THIS_SCRIPT_STREAMING_STATE()` |
| `0x6C140CF048131153` | `+0x44BD890` -> `+0x5E53820` | the vehicle (`+0xD35050`), its task component (`+0x4FE39F0`, the one the drive-task natives use), handed to `+0x3797B0` | `void _RESET_VEHICLE_TASK_COMPONENT(Vehicle vehicle)` |
| `0x7DC679BC88D6D0F1` | `+0x4A920F0` -> `+0x4A9ED50` -> `+0x3D1F540` | the vehicle's control-input component (`+0x4EC2D10`, the one `_SET_VEHICLE_CONTROL_INPUT_ENABLED` uses): bit 1 of `+0xFC` set to the BOOL; when true, `+0x5299B00(component, 0)` | `void _SET_VEHICLE_CONTROL_INPUT_FLAG(Vehicle vehicle, BOOL value)` |
| `0xA6EC0A6FABFA920B` | `+0x4A91910` -> `+0x4A9F800` -> `+0x389DD90` | the vehicle's pick-up rope component (`+0x4E4F2E0`, the cargobob and tow truck natives'): when it holds a rope (`+0xD8`) and bit 2 of `+0x121` is set, the BOOL to the rope's `+0x286` | `void _SET_VEHICLE_PICK_UP_ROPE_FLAG(Vehicle vehicle, BOOL value)` |

Three more natives take a game script's wait (the last two cells, as the six of
[Appearance](#appearance)) and are refused: `_FILL_OUTFIT_COLLECTION_WITH_FILTER_ASYNC`
`0xA490361132B4E30A` (`+0x3E841C0` -> `+0x3EB4230`), `_REQUEST_OUTFIT_FOR_BODY_TYPE_FROM_KIT`
`0x3917CCB414B4228D` (`+0x3E8F500` -> `+0x3E99700`) and `_REQUEST_OUTFIT_HASH_FOR_BODY_TYPE`
`0xAC4EF8F92E5C040C` (`+0x3E8F6B0` -> `+0x3E97F80`). They were found by reading every handler
and the functions it calls three levels down for the wait (`+0x1C17700`, `+0x5DC2E70`); the
search finds the six refused before and no others.

## Reading every handler

From batch 2 on (2026-12-20), each native's handler is read by a sweep over the game executable
and the functions the handler calls, three levels down. For each argument cell it records how
the handler reads it: a dword, a float (`vmovss`), a BOOL (`cmp … 0` then `setne`), a byte, a
whole 64-bit cell, 16 bytes at once (an entity's reference or a vector), or the cell's address.
A 64-bit cell is followed into the functions it is handed to (in a register or on the stack):
read or written through, it is an address (a pointer parameter, typed by the size it is read
or written at); compared, stored or hashed, it is a value. A handler that marks the script
heap's card for a cell (the address of the slot, minus the heap's base, shifted by 9) takes an
address in the script heap there. The sweep also finds the game-script wait (`+0x1C17700`,
`+0x5DC2E70`) and the task-type token (`+0x192D3C0`). A row becomes `traced` when every cell
agrees with its type; its parameters keep the sources' names except as below.

- **A cell never read** is named `unusedN` (N its cell). Its type stays.
- **A one-cell value the game reads or writes through** becomes a pointer: `int*` for 4 bytes,
  `float*`, `Vector3*` or `Entity*` for 16 bytes by what it is, `Any*` when the size says
  nothing. A script gives `Native.Out(kind)` there, never a number.
- **A cell read whole** is `Hash64` (all 64 bits reach the game, and the framework does not
  check it against memory) only when it is proven a value: compared or computed with and
  never handed on or stored, handed to the door lookup (`+0x686700`, as `IS_DOOR_CLOSED`'s
  door), or given 64-bit constants by the game's scripts. A cell only stored or handed on
  could still be used as an address further down: it stays `Any` (32 bits, checked).
- **A model key**: a cell handed in `rcx` to `+0xBF810` (or `+0xE2A370`), the model lookup
  `IS_MODEL_VALID` (`+0x166AE10`), `REQUEST_MODEL` and `IS_MODEL_IN_CDIMAGE` use, is
  `modelKey:Hash64`: the 64-bit key `GET_ENTITY_MODEL` gives, or a model's name.

### Batch 2: what Qbox needs, and every model key

The 91 natives of the table that Qbox's resources call with an unknown parameter, and the 50
natives that hand a cell to the model lookup. Typed 32-bit before, these model keys lost their
upper half: `IS_PED_MODEL`, `IS_VEHICLE_MODEL`, `IS_THIS_MODEL_A_*`,
`GET_DISPLAY_NAME_FROM_VEHICLE_MODEL`, `GET_MAKE_NAME_FROM_VEHICLE_MODEL`,
`GET_VEHICLE_CLASS_FROM_NAME`, `GET_VEHICLE_MODEL_NUMBER_OF_SEATS`, `REQUEST_VEHICLE_ASSET`,
`HAS_VEHICLE_ASSET_LOADED`, `REMOVE_VEHICLE_ASSET`, `SET_VEHICLE_MODEL_IS_SUPPRESSED`,
`IS_ENTITY_TOUCHING_MODEL`, `PIN_CLOSEST_MAP_ENTITY`, `WOULD_ENTITY_BE_OCCLUDED` and the
proposed-name model natives. Read by hand as well:

| Native | Handler | What it reads | Signature now |
|---|---|---|---|
| `TASK_GO_STRAIGHT_TO_COORD` `0xB0E190742894A84B` | `+0x44C5BE0` -> `+0x44E7260` | the ped (cells 0-1), then cells 2-11 copied whole as one 80-byte block: a vector at `+0x00`, a float at `+0x10`, a dword at `+0x14` (a time in ms, -1 for none: `cvtsi2ss`, × 0.001), a byte at `+0x18`, floats at `+0x1C` and `+0x20` (the second the heading to end with, in radians, 40000 for none), 16 bytes at `+0x24` (an entity to face, looked up when not 0), a vector at `+0x40` (a place to face when not 0; then the heading does not count). The fields are packed 4 bytes apart, not one a cell: the sources' one float a cell put y where the game reads z | `void (Ped ped, Vector3 target, Hash64 speedAndTimeout, Hash64 cell5, Hash64 cell6, Hash64 cell7, Hash64 cell8, Hash64 cell9, Vector3 vector10)`: a cell holding two fields takes them packed (`low | high << 32`) |
| `GET_SHAPE_TEST_RESULT_INCLUDING_MATERIAL` `0xCB8BC0376085ADD5` | `+0x445F320` -> `+0x4483120` | cell 0 a dword; cells 1-5 addresses: 1 gets a dword (hit), 2 and 3 16 bytes each (end point, surface normal), 4 a dword (the material, `mov [rsi], eax` after `+0x4FC21D0`), 5 16 bytes (the entity hit, through `+0x2A6520`). The sources had cells 4-5 as one entity by value | `int (int shapeTestHandle, BOOL* outHit, Vector3* outEndCoords, Vector3* outSurfaceNormal, Hash* outMaterial, Entity* outEntityHit)` |
| `GET_CLOSEST_PED` `0x58807E9B3CC54789` | `+0x4BCA8C0` -> `+0x4BEB910` | cell 5 handed on the stack; the worker writes 16 bytes there (`vmovups [rsi], xmm0`) | `outPed:Ped*` |
| `DELETE_ENTITY`, `DELETE_PED`, `SET_ENTITY_AS_NO_LONGER_NEEDED` | | as `DELETE_VEHICLE`: the address of an entity's reference, read (two qwords) and cleared (16 bytes written) | `void (Entity* inOutEntity)` |
| `REMOVE_BLIP` `0xB8555AB50D3C3625` | | the address of a blip: a dword read, then cleared | `void (int* inOutBlip)` |

`DISABLE_PLAYER_FIRING` (`+0x44FE3D0`) reads neither of its cells: it calls `+0x451A430` with
nothing, for the local player, whatever it is given.
`PLAY_PED_AMBIENT_SPEECH_NATIVE`'s second cell is an address in the script heap (its handler
marks the card), as the table had it.

### Batch 3: the confirmed groups

Every row of the confirmed groups (`corroborated`, `guide`, `verified-*`, `xbox-*`, `traced`)
not yet in a batch: 1,773 natives. 1,549 agree cell for cell after the rules above and are
`traced` now (rows already read in an earlier review keep their word). The rest wait for a
reading by hand: their cells do not match the sources' count (a struct copied whole, a string
the handler formats with arguments, a parameter list that is off by one) and their parameters
stay as the sources had them.

- **Model keys read whole:** `CREATE_MODEL_HIDE`, `CREATE_MODEL_HIDE_EXCLUDING_SCRIPT_OBJECTS`,
  `CREATE_MODEL_SWAP`, `REMOVE_MODEL_HIDE`, `REMOVE_MODEL_SWAP`, `CREATE_PICKUP`'s model,
  `_ADD_MODEL_TO_EVENT_MONITOR` and `_GET_ENTITIES_FROM_PROP_SET` read their model as a whole
  64-bit cell: `Hash64`. They do not reach the model lookup directly, so they take a key, not a
  name.
- **Waits:** `_ADD_INVENTORY_ITEM_TO_PED`, `_FETCH_OUTFIT_COLLECTION_KITS_ASYNC`,
  `_FILL_OUTFIT_COLLECTION_ASYNC`, `_REQUEST_OUTFIT_FOR_PED_FROM_KIT` and
  `_REQUEST_OUTFIT_NAMED` take a game script's wait: refused (`deny`).
- **Natives that read none of their arguments** (they do nothing, or give a constant, in this
  build): `CREATE_GROUP`, `GET_VEHICLE_NODE_IS_SWITCHED_OFF`, `IS_PED_AIMING_FROM_COVER`,
  `IS_USING_KEYBOARD_AND_MOUSE`, `NETWORK_GET_ENTITY_IS_NETWORKED`,
  `NETWORK_GET_PLAYER_FROM_GAMER_HANDLE`, `NETWORK_HANDLE_FROM_FRIEND`,
  `NETWORK_HAS_CONTROL_OF_NETWORK_ID` (always TRUE), `NETWORK_REQUEST_CONTROL_OF_NETWORK_ID`,
  `NETWORK_UNREGISTER_NETWORKED_ENTITY`, `REMOVE_ALL_STICKY_BOMBS_FROM_ENTITY`,
  `SAVE_HIGH_QUALITY_PHOTO`, `SET_DISABLE_RANDOM_TRAINS_THIS_FRAME`,
  `SET_NETWORK_ID_EXISTS_ON_ALL_MACHINES`, `SET_VEHICLE_DOORS_LOCKED_FOR_ALL_PLAYERS`,
  `SET_VEHICLE_DOORS_LOCKED_FOR_PLAYER`, `TRIGGER_SONAR_BLIP`, `_CREATE_SPEED_VOLUME`,
  `_NETWORK_GET_PLAYER_OWNER_OF_NETWORK_ID`.

### Hashes typed `int`

The framework refuses a one-cell `int` (or `Any`) argument whose value, read as an address,
points into memory in use, so that a script cannot hand the game an address. A hash is any
32-bit value and can fall there: `IS_META_PED_USING_COMPONENT` refused the piece hash
`0x244DC378` that way. Such parameters are `Hash`, which the check leaves alone.

- `IS_META_PED_USING_COMPONENT` `0xB9548C32BD16DC09` (`+0x3E8BF70` -> `+0x3EA03D0`): the ped
  (cells 0-1), then cell 2's dword is the key of four lookups in the ped's model data
  (`+0x3E479A0`, `+0x65FB0`, `+0x3997FC0`, `+0x8746B0`): a component's hash.
  `BOOL (Ped ped, Hash component)`.
- 85 parameters the sources name as a string (`animDict`, `animName`, `clipSet`, `animSet`,
  `propertyName`, `variableName`, `entitySetName`, `effectName`, `cameraDictionary`,
  `scriptName`, `zoneName`, `shakeName`, `modifierName`, waypoint recordings' `name` and the
  like) that the handler reads as a 4-byte value: in this game those are the names' hashes.
- 32 parameters that the game's own scripts call with hash-like constants only (large, spread
  out values; read from the call sites' constant pushes): the `_TAG_*`, perschar, goal-context,
  collectable-category, telemetry and weapon-type natives among them. Parameters where the
  constants are flags (driving modes, combat flags, blackboard values) stay `int`.
- Three parameters the scripts give float constants are `float`: `CREATE_SCENARIO_POINT_HASH`'s
  unread cell 6, `_BLIP_SET_ATTACHED_ENTITY`'s third and `_SET_INTENSITY_OF_PED_REACTION`'s
  second.

Many outfit, kit and collectable natives still have placeholder `int` parameters that may take
hashes; each needs its handler read.

### Batch 4: the likely groups

The rows whose names are likely but not confirmed (`vise:named`, `inferred-*`,
`cross-title-identity`, `guide-order-conflict`): 604 natives. 579 agree cell for cell with their
handler after the rules above. Their parameters are fixed the same way, but a row keeps its
group unless its name already carries the `_` of a proposed name (then it is `traced`): reading
a handler proves the arguments, not the name. Natives that read none of their arguments:
`SET_ENTITY_CAN_ONLY_BE_DAMAGED_BY_SCRIPT_PARTICIPANTS`, `SET_ENTITY_RECORDS_COLLISIONS`,
`DISABLE_VEHICLE_DISTANTLIGHTS`, `NETWORK_BAIL`, `NETWORK_SET_VEHICLE_DRIVEN_LOCATION`,
`REMOVE_OBJECT_HIGH_DETAIL_MODEL`, `SET_COVER_TASK_TARGET`, `DETACH_VEHICLE_FROM_ANY_TOW_TRUCK`.

### Out-pointers sized by what the game writes

A typed pointer (`int*`, `float*`, `Hash*`, `Vector3*`) makes a script give one cell or one
vector. The sweep now records each access's offset: eight pointers the game reads or writes
past that size are `Any*` (the script gives `Native.Out(cells)` for the size):
`_ITEMDATABASE_FILLOUT_AWARD_ITEM_INFO`'s and `_ITEMDATABASE_GET_HAS_SLOT_INFO`'s third (12 bytes
written), `_NETWORK_SPAWN_SEARCH_GET_RESULT`'s third (28 bytes written: give 4 cells), and
inputs read past 4 bytes: `DATABINDING_ADD_DATA_BOOL_FROM_PATH`'s first (to +44),
`INVENTORY_IS_INVENTORY_ITEM_EQUIPPED`'s second, `_INVENTORY_GET_FULL_INVENTORY_ITEM_DATA`'s
second and `GET_PED_WEAPONTYPE_IN_SLOT`'s second (16 bytes each), and
`_FILL_OUTFIT_COLLECTION_ASYNC`'s three filters (read at +8).

### Batch 5: the proposed names

The `vise:proposed` rows not in a batch yet: 4,275 natives. 3,912 agree cell for cell with their
handler and are `traced` (their `_` names stay proposed). 37 door natives hand their first cell
to the door lookup: `door:Hash64`, as `IS_DOOR_CLOSED`. 15 take a task-type token (the
`_..._ASYNC` creators and lookups): callable only with a token the game gave; not refused, as
the existing `CREATE_OBJECT` is not. Natives that read none of their arguments:
`_ADD_ENTITY_CLEANUP_HANDLE`, `_REMOVE_COP_BLIP_FROM_PED`, `_BLOCK_LAW_RESPONSE_FOR_ENTITY`,
`_EXCLUDE_WEATHER_TYPE`, `_FORCE_ENTITY_COP_BLIP_ALERT`, `_FORCE_ENTITY_COP_BLIP_SEARCH`,
`_INSERT_POP_MULTIPLIER_SPHERE`, `_GET_LOCAL_ID_OF_REPLICATED_OBJECT`,
`_GET_PHYSICAL_ENTITY_OWNER_PLAYER`, `_HAS_CONTROL_OF_REPLICATED_OBJECT`,
`_IS_REPLICATED_OBJECT_LOCAL`, `_IS_REPLICATED_OBJECT_REGISTERED`,
`_NETWORK_SET_REPLICATED_OBJECT_FLAGS`, `_SET_LOCAL_PED_NETWORK_VISIBLE`,
`_UNREGISTER_REPLICATED_OBJECT`, `_ADD_OBJECT_CLEANUP_HANDLE`, `_SET_ENTITY_GHOSTED_FOR_TEAM`,
`_REGISTER_GENERIC_MODEL_ACTIVE`, `_REGISTER_INTERACTION_GROUP_FROM_STRUCT`,
`_RELAY_TRACKED_STATE_CHANGE`, `_SET_LOCAL_PLAYER_CONTROL_OVERRIDE`, `_REGISTER_GLOBAL_SAVE_DATA`,
`_SET_GAME_MODE_UI_STATE`, `_SUBMIT_SCRIPT_EVENT`, `_TAG_INIT`, `_STAT_SET_GOAL_CONTEXT_ACTIVE`,
`_CLEAR_FORCED_INTERIOR`, `_FENCE_STOLEN_VEHICLES_METRIC`, `_WAS_PLAYER_SPEAKING`,
`_GET_IS_VEHICLE_STUCK`.

### Batch 6: rows with an unknown 64-bit cell

Rows where a cell is read whole but only stored or handed on, so neither a value nor an address
is proven (the sweep followed them six calls deep for this): that cell stays `Any`, a 32-bit
number the framework checks against memory. The rest of each such row is fixed as above: 43
rows, among them pointers sized by their accesses, unread cells named, and the door handles
`_GET_DOOR_IS_FLAG_SET` and others hand to the door lookup further down. Those rows keep their
group.

### Batch 7: placeholder ints that reach a hash lookup

The sweep followed every 4-byte argument three calls down and noted the functions it reaches.
Where a placeholder `int` reaches the same lookup as parameters already known to be hashes, and
only that kind of lookup, it is a `Hash` named for the lookup: 38 parameters.

- `weapon`: the weapon-info lookup `+0x81790` (and `+0x11FFE60`, `+0xFA3040`), which 20 known
  weapon hashes reach: `CAN_USE_WEAPON_ON_PARACHUTE`, `_GET_DEFAULT_AMMO_ITEM_FOR_WEAPON`,
  `_GET_MAX_AMMO_IN_CLIP_WITH_COMPONENTS`, `_SHOULD_WEAPON_HIDE_AMMO_DISPLAY` and the
  `_IS_WEAPON_*` tests.
- `perschar`: the persistent-character lookup `+0x4FCD1C0` (16 known hashes): the `_PERSCHAR_*`
  and `_PERSISTENT_CHARACTER_*` natives that take one (not the two `_INDEXED_` ones, whose first
  argument may be an index).
- `kit`: the kit lookups `+0x3E24460` / `+0x65FB0` that `_GET_KIT_TYPE`'s and
  `_IS_KIT_MANAGED`'s kits reach: `_GET_EXPANDED_KIT_HASHES`'s and
  `_REQUEST_OUTFIT_FOR_BODY_TYPE_FROM_KIT`'s second.
- `effect`: the screen-effect lookups `+0x28DFD70` / `+0x28DFCD0`, for the `ANIMPOSTFX` natives
  only (a toggle reaches the same function elsewhere).

Lookups that player indexes or toggles reach as well (`+0x1B36C20`, `+0xFE7230`) prove nothing
and were left.

### Batch 8: entity parameters named by their type

A placeholder named for its type and position (`ped0`, `entity1`, `vehicle2`, `object0`) whose
type the handler proves (the cell goes to the ped, entity, vehicle or object lookup) is named
`ped`, `entity`, `vehicle` or `object` (then `ped2`... for a second one): 1,900 rows. Other
placeholders (`i1`, `b2`, `f3`, `any4`) keep their names until something shows what they are.

### Batch 9: the vehicle creation block, and what ports need

`VI_CREATE_VEHICLE_ASYNC` (`0xE964952958DEF7B3`, handler `+0x4A80260`) copies cells 0-11 as a
96-byte block, hands it with cell 12 (a qword, the cancel token) and cell 13 (a dword, the task
type's token) to `+0x4AB82C0`, and returns a script task. The block, as `+0x4AB91F0`,
`+0x4AB8720`, `+0x4AB8800` and `+0x4AB8920` read it (offsets from the block's start; cell =
offset / 8):

| Block | Type | What the code does with it | Parameter |
|---|---|---|---|
| `+0x00` | u64 | the model key, looked up by `+0xBF810` (as `CREATE_OBJECT`'s). When `+0x46` or `+0x47` is 1, its low dword is instead a hash searched in one of two sorted tables (and the model taken from the entry) | `modelKey:Hash64` |
| `+0x08` | u32 | when not 0: looked up in the metadata store `0xA9EC8E0` as type 2, the store `GET_NUM_MODELS_IN_POPULATION_SET` and `_PICK_VEHICLE_MODEL_FROM_POPULATION_SET` use. With a model, the model must be in the set (`+0x4A2380`) or the creation fails; without one, a model is picked from the set (`+0x115ABC0`) | `populationSet:Hash` |
| `+0x10` | pointer | a script array (count `u32` at `+0x08`, item size at `+0x10`, items from `+0x28`): up to 7 dwords copied into the creation's `+0xE8` ... `+0x118`; null or empty skips it | `hashList:Any*` (what the dwords are is not known) |
| `+0x18`, `+0x1C` | u32, u32 | `+0x18` to the creation's `+0xE0` when not 0; `+0x1C` to `+0xDC` (the game's calls give -1) | `values18And1C:Hash64` (both halves kept) |
| `+0x20` | Vector3 | the position; refused unless \|x\|, \|y\| < 32768 and \|z\| < 2700. At z <= -100 the ground's height is found there (`+0xFDBA70`) and the model's lower bound taken off | `coords:Vector3` |
| `+0x30` | f32 | the heading in radians, brought into one turn | `headingRadians:float` |
| `+0x34` | f32 | with `+0x3A`: to the creation's `+0x620` (left 0 by the float cell) | (high half of `heading`'s cell) |
| `+0x38` | u8 | to `+0x6C4`; when 0, `+0x39` is cleared first | `flags38:Hash64`, byte 0 |
| `+0x39` | u8 | handed with the calling script to `+0xC16810`, which asks the script's network handler (`+0x378` of the script) and, when the byte is 1, a method of it: owned by the script's host | byte 1 |
| `+0x3A`, `+0x3B` | u8 | `+0x3A` = 1 sets `+0x270` and takes `+0x34`; `+0x3B` = 1 then sets `+0x27C` to 9 | bytes 2, 3 |
| `+0x3C` | u32 | to `+0x2DC` | bytes 4-7 |
| `+0x45` | u8 | when 1: `+0x6C8` set and `+0x6CC` from `+0x126CDA0(position)` | `flags40:Hash64`, byte 5 |
| `+0x46`, `+0x47` | u8 | the model's low dword is a set's hash (see `+0x00`); it also goes to the creation's `+0x120` / `+0xD8` | bytes 6, 7 |
| `+0x48` | u8 | to the creation's `+0x693` and `+0x694` | `flags48:Hash64`, byte 0 |
| `+0x49` | u32 | to `+0x98` (four bytes, unaligned) | bytes 1-4 |
| `+0x4D`, `+0x4E` | u8 | to `+0x6D6`, `+0x6D7` | bytes 5, 6 |
| `+0x50` | f32 | to `+0x6D8` | `f50:float` |
| `+0x54` | f32 | to `+0x278` only when above 0 (the game's calls give -1.0; the float cell leaves 0, the same) | (high half of `f50`'s cell) |
| `+0x58` | 8 bytes | not read | `unused58:Any` |

The game's scripts build the block with a library function and then set `+0x30`, `+0x34`
(0.2 in one call), the bytes `+0x38`, `+0x39`, `+0x3A`, `+0x3B`, `+0x45`, `+0x46`, `+0x47`,
`+0x48`, `+0x4B`, `+0x4C`, `+0x10` (an array of the caller's) and `+0x18`; one script sets
`+0x38`, `+0x39`, `+0x3A`, `+0x45`, `+0x3B` from bits 1, 2 (inverted), 4 (inverted), 6 and 8
(inverted) of its own flags. The framework's vehicles are made with model, position, heading,
`+0x1C` = -1, the flag bytes `0x10100` and `+0x54` = -1.0 (`romevi_game::spawn::vehicle_cells`).
A resource does not need the native: the server's entities make vehicles for every player.

`VI_CREATE_PED_ASYNC` (`0x84FAC91ED5FE7B56`, handler `+0x4BC8CF0`) reads its cells one by one
and hands them to `+0x4BEDAB0`: cell 0 a qword (the model key the framework gives it, as for
vehicles), 1-2 the position, 3 the heading (float), 4-6 tested as BOOLs, 7 not read, 8 a qword
and 9 a dword handed together as a 12-byte pair (stored, not proven a value: `any8` stays
`Any`), 10 a BOOL, 11-12 sixteen bytes handed on (an entity), 13 the task type's token.

What the ports of other platforms' resources looked for, and what this build has:

| Wanted | In this build |
|---|---|
| Weather setters | `SET_WEATHER_TYPE` (verified-high), `SET_CURR_WEATHER_STATE`, `_SET_WEATHER_TYPE_FROZEN`, `CLEAR_OVERRIDE_WEATHER` (traced) |
| Clock setters | `SET_CLOCK_TIME` (verified-high), `PAUSE_CLOCK`, `ADVANCE_CLOCK_TIME_TO`, `ADD_TO_CLOCK_TIME` (traced) |
| Street names | `GET_STREET_NAME_AT_COORD` (traced): writes two hashes (the street and the crossing road), not text |
| Playing an animation | `PLAY_ENTITY_SCRIPTED_ANIM` with its block ([The animation block](#the-animation-block)) |
| Vehicle parts | `VI_APPLY_VEHICLE_LOOK_RECIPE` / `VI_REMOVE_VEHICLE_LOOK_RECIPE` (a part key) |
| Network id of an entity | none: `NETWORK_HAS_CONTROL_OF_NETWORK_ID`, `NETWORK_REQUEST_CONTROL_OF_NETWORK_ID`, `SET_NETWORK_ID_EXISTS_ON_ALL_MACHINES` and `_NETWORK_GET_PLAYER_OWNER_OF_NETWORK_ID` read none of their cells in this build |
| Plate text | no native: the text is read and written in memory (`romevi_game::entities::number_plate`; see [Plate text, dirt and the engine](#plate-text-dirt-and-the-engine)) |
| Hiding the radar or HUD parts | none found by name or reach; the framework takes HUD parts off through the HUD manager's rules (`romevi_game::hud`) |
| A frontend sound | the sound-set natives: `_AUDIO_SOUND_SET_CREATE(soundSetName)` gives a set slot, `_AUDIO_SOUND_SET_SOUND_CREATE(soundSet, soundName)` a sound slot, `_AUDIO_SOUND_SET_SOUND_PLAY_FRONTEND(sound)` plays it (batch 51). Each first records the running game script as the owner; whether a resource's call plays is not known yet (no sound set or sound names are known either) |

### Batch 10: the player action block

The eleven `_ALTER_PLAYER_ACTION_*` natives (handlers `+0x44FC...`) copy their first six cells
as a 48-byte block and hand it to a worker (`+0x451C2D0` ... `+0x451CCC0`), each of which
resolves it with `+0x451C630`: `+0x00` a dword that must not be 0 (the action), `+0x04` a
16-byte entity handle (unaligned, resolved by `+0x350170`), `+0x18` not read, `+0x20` a position
used when there is no entity. The cells are `actionIdAndEntity`, `actionEntity`,
`actionEntityEnd` (`Hash64`, so no half is cut), `unused3` and `actionCoords` (a Vector3). After
the block: `_SET_COORDS` a Vector3, `_SET_FLAG` a dword and a BOOL, `_CLEAR_FLAG` a dword,
`_SET_LINKED_ENTITY` a 64-byte second block (`+0x00` and `+0x10` sixteen bytes each, `+0x20` a
position, `+0x30` a byte and `+0x34` a dword, `+0x38` a byte). `_SET_CONTEXT`, `_SET_HELP_TEXT`
and `_SET_LABEL` keep their last cells as they were (a qword handed on).

### Batch 11: the train creation block

`_CREATE_TRAIN_ASYNC` (`0xD726B338CE1546BF`, handler `+0x4A801F0`) copies cells 0-5 as a
48-byte block and hands it with cell 6 (a qword, the cancel token) and cell 7 (a dword, the task
type's token) to `+0x4AB94C0`, which returns a script task. In the block: `+0x00` a dword looked
up by `+0x7957A0` (the train configuration: `_GET_NUM_CARS_FROM_TRAIN_CONFIG`, `_GET_TRAIN_MODEL_FROM_TRAIN_CONFIG_BY_CAR_INDEX` and `_HAS_SPACE_FOR_MISSION_TRAIN` reach the same lookup), `+0x10` the position (put into a vehicle block and
checked by the vehicle creation's position check `+0x4AB8720`), `+0x20` and `+0x24` floats
(`+0x24` to the train's `+0x790`), `+0x28` and `+0x29` bytes as the vehicle block's `+0x38` and
`+0x39` (`+0x29` cleared when `+0x28` is 0), `+0x2A`, `+0x2B` bytes to the train's `+0x770` to
`+0x773`. `+0x08` is kept `Any` (not seen read).

`_GET_PAUSE_STATE_FLAGS` (`0x720E1FEEB8C2F549`, `+0x3E86BE0`) returns a byte of flags from
`+0x3EB0870`, not a BOOL: bit 0 from `+0x4F7B6A0`, bit 1 from `+0x523C900`, bit 2 from
`+0x523C910`, bit 7 from `+0x4EEC1E0`. Which of them is the pause menu is not known yet.

### Batch 12: tag filters, 64-bit flag masks, and parameter names in bulk

- **The tag filter** of the nine `_TAG_*_WITH_FILTER` natives: the handler copies four cells as a
  32-byte block; the filter test (`+0x1817DD0`, reached through the workers' callbacks
  `+0x44729D0`, `+0x4477660`, `+0x4477C40`, `+0x4478460`) reads `+0x00` a pointer to dwords (tags
  of which an entry needs one) with their count at `+0x08`, and `+0x10` a pointer to dwords (tags
  that exclude an entry) with their count at `+0x18`. The cells are `includeTags:Any*`,
  `includeTagCount:int`, `excludeTags:Any*`, `excludeTagCount:int`.
  `_TAG_CLEANUP_SCOPE_LIST_WITH_FILTER`'s third cell is read as 7 bytes; it stays `int`.
- **`_TRANSFORM_WITH_SCALE_POINT` / `_MULTIPLY`**: a transform is 48 bytes: a rotation quaternion
  (`+0x00`, its w at `+0x0C`), a translation (`+0x10`) and a scale (`+0x20`); the point is
  `translation + rotate(rotation, scale * point)` (`+0x4D02F30`). Typed as three `Vector3`s, as
  the `_QUATERNION_*` natives are.
- **64-bit cells proven values**: the streamed texture dictionary natives (`DOES_STREAMED_TXD_EXIST`,
  `HAS_STREAMED_TXD_LOADED`, `REQUEST_STREAMED_TXD`, `SET_STREAMED_TXD_AS_NO_LONGER_NEEDED`)
  divide and compare their key as 64 bits (`txdKey:Hash64`); `_GET_ENTITY_CARRYING_FLAG` /
  `_SET_ENTITY_CARRYING_FLAG` take a 64-bit mask (`andn`, `bzhi` over bits 0-61);
  `CLEAR_AREA`, `_CLEAR_VOLUME_AREA` and the flags of `TASK_FLEE_COORD` / `TASK_FLEE_PED` get
  constants above 32 bits from the game's scripts (`flags:Hash64`, `fleeFlags:Hash64`; the flee
  natives' cell before is an enum the scripts give 1-20, `fleeType`, not a duration).
  `_DOOR_SYSTEM_CHECK_ACTION_FLAG` hands its first cell to the door lookup (`door:Hash64`).
  `GET_ENTITY_ROTATION_VELOCITY`, `GET_ENTITY_QUATERNION` and `_GET_ENTITY_FORWARD_VECTOR_YX` hand
  their first 16 bytes to the entity lookups (`+0x7BA630`, `+0xC51680`): `entity:Entity`.
- **Names**: about 3,900 placeholder parameters (`i1`, `b2`, `any3`) were named from evidence
  gathered per parameter: how the handler reads the cell, the names of known parameters that
  reach the same game functions, the constants the game's scripts pass, and where the scripts'
  values come from (which native produced a variable, and which named parameters the same
  variable is passed to). Where nothing supported a meaning the placeholder stays. 67 `int`
  parameters that get hash constants, or that the native's name says are hashes, became `Hash`.
- **`_ANIMSCRIPT_SET_*`**: the four `_LIMITS` natives read their three cells as listed (the
  context's address, read through twice to its `+0x28`, then two floats): `traced`.
  `_ANIMSCRIPT_SET_VECTOR_PARAMS` / `_VECTOR2_PARAMS` copy cells 1-2 as a script array view (a
  pointer to entries, `+0x08` their count; each entry a vector with two bytes after it,
  `+0x4E58610` / `+0x3182B00`): `params:Any*`, `paramCount:int`, not an entity.

### Batch 13: shared fields, the compound map, flag masks

New evidence, read statically from the handlers and the functions they call (a symbolic read
that follows each argument cell up to five calls deep and records where it is stored, what a
getter's result is loaded from, what the cell is compared or tested with, and the constants a
float is scaled by; functions that are byte-identical copies are treated as one):

- **Stored in the same field as a named parameter, or the field a getter returns**:
  `POINT_CAM_AT_ENTITY`'s BOOL goes to the camera's `+0x358`, as `ATTACH_CAM_TO_ENTITY`'s
  `isRelative`; `SHAKE_SCRIPT_GLOBAL`'s float to the shake's `+0x30`, as
  `SHAKE_GAMEPLAY_CAM`'s `intensity`; `_HIT_POOL_CUE_BALL`'s first float to the pool game's
  `+0xBD0A4`, as `_SET_POOL_CUE_HEADING`'s `heading`; `FORCE_PED_AI_AND_ANIMATION_UPDATE`'s
  second BOOL sets the same bit (`0x10` at `+0xE60` of the ped's component) as
  `FORCE_PED_MOTION_STATE`'s `forceAIPreCameraUpdate`; `_SET_STORY_CHARACTER_TEMPERAMENT_CONDITION`
  stores where `_GET_STORY_CHARACTER_TEMPERAMENT_CONDITION` reads (`condition`);
  `_SET_ESCALATION_TIME` / `_CHARACTERS` / `_AREA` store at `+0x04` / `+0x08` (a byte the getter
  returns as a BOOL: `toggle:BOOL`) / `+0x0C` of the entry the `_GET_ESCALATION_*` getters look
  up with their `escalation` (the same lookup: `escalation`, `area`); the junction natives'
  last int goes where `_STOP_ROAD_TRAFFIC_AT_JUNCTION_FOR_TIME`'s `durationMs` does, and their
  first int is the same lookup's `junction`; `TASK_GO_TO_COORD_WHILE_AIMING_AT_ENTITY` and
  `TASK_GO_TO_ENTITY_WHILE_AIMING_AT_ENTITY` store their first float at the task's `+0x214`, as the
  two named `WHILE_AIMING` natives' `targetRadius` (same task, same cell layout: `slowDistance`,
  `instantBlendToAim`, `firingPattern` after it; the int between them stays: the named siblings
  disagree, `navFlags` / `useNavMesh`); `_TASK_VEHICLE_TEMP_ACTION_ADVANCED`'s int goes to the
  task's `+0x124`, as `TASK_VEHICLE_TEMP_ACTION`'s `time`; `_CLEAR_HANDOFF_PARKED_VEHICLE`'s
  first int is looked up as `_GET_LOT_INDEX_OF_ESTATE`'s `estate`; the two
  `_GET_WANTED_INCIDENT_*_RADIUS` natives look their int up as `GET_WANTED_LEVEL_THRESHOLD`'s
  `wantedLevel`; `_BLIP_ADD_FOR_MAP_AREA(_AT_COORDS)` store their first cell at the blip's
  `+0x88`, as `BLIP_ADD_FOR_RADIUS`'s `blipHash` (`Hash`).
- **Milliseconds**: `TASK_ANIMAL_UNALERTED`, `_TASK_BOARD_VEHICLE` and `_TASK_DISEMBARK_VEHICLE`
  convert their first int to float and multiply it by 0.001 (`durationMs`).
- **The compound map**: `+0x2ACE490` (find) and `+0x2AF9690` (find or add) look up one map (its
  count at `+0x7BD1C78`) whose key is split into its low 7 bits and the rest, the way the
  game's maps keyed by name hashes are; the game's scripts give that key only hash constants
  (`_IS_STATE_FLAG_OF_COMPOUND_SET` 34 calls, `_GET_TOTAL_OF_TERRITORY_STAT`,
  `_SET_TOTAL_OF_TERRITORY_STAT`). Every `int` cell that reaches it as the key is `Hash`: the
  compound natives' `compound` (40 natives), the `_TERRITORY_STAT` and `_TURF_TASK` natives'
  first cell (`compound:Hash`) and `_ADJUST_COMPOUND_SNAPSHOT_FLAGS`'s. `CLEAR_TV_CHANNEL_PLAYLIST`
  and `GET_CARRIABLE_FROM_ENTITY` also hand their first cell to this map: typed `Hash`, their
  names (`vise:named`) do not fit what the handler does and are kept as they are. Maps of the same
  kind with small keys exist (wanted levels, players), so this kind of lookup alone does not make a
  cell a hash; only maps whose keys the scripts give as hashes were taken.
- **Flags**: 13 `int` cells tested against two or more bit masks (scripts give combinations such as
  7, 72, 2112, 48) are `flags` (`categoryMask` in the two `_DOES_WEAPON_ITEM*_HAVE_ANY_CATEGORY`).
- **Handle types**: `GET_CAM_FAR_CLIP`, `_CLEAR_CAM_DOF_PARAMS` and `_SET_SCRIPTED_CAM_FLAG` look
  their first cell up with the camera lookup (`+0x5855030`) the `Cam` natives use: `cam:Cam`.
  `SET_BLIP_SCALE_2D`, `_SET_BLIP_NAME_TO_PED_NAME` (`+0x15446D0`), `_SET_VERTICAL_INDICATOR_ON_BLIP`
  and `_SET_MISSION_HUD_OFFSET_FOR_BLIP` (the handle pool lookup `+0x548F2D0` with type `0x10`)
  look theirs up as the `Blip` natives do: `blip:Blip`. `GET_CAM_SPLINE_NODE_INDEX` /
  `_PHASE` do not use the camera lookup (a table of eight ids; an index -1..7): left `int`.
- Read and not changed: `SET_PLAYER_ANGRY`'s second cell is refused when 7 or more (an enum, not a
  BOOL; it stays `toggle:int`, scripts give 0 and 1); `_PIN_MAP_ENTITY_BY_GUID`'s second cell is
  16 bytes handed to the pin lookup with the entity (left `Vector3`: no 16-byte id type).

### Batch 14: the lead block, the pickup block, the interaction block, type notes

Read field by field from the workers, with the layouts the game's scripts give the blocks
(offsets from a block's start; a cell is 8 bytes, and where a cell holds two fields it is a
`Hash64` named after both, as in batches 9-11).

**The lead block** (`_TASK_LEAD_PED`, `_TASK_LEAD_PED_WITH_SPEED`, `TASK_LEAD_AND_CONVERSE`: cells
4-19 after the entity and the ped; `_UPDATE_TASK_LEAD_AND_CONVERSE_DATA`: cells 2-17). 128 bytes,
copied whole and read by `+0x4B78880` (into the task's record) and the workers `+0x44E2400`,
`+0x44E2BF0`, `+0x44D1DA0`:

| Block | Type | What the code does with it | Parameter |
|---|---|---|---|
| `+0x00` | u32 | to the task's `+0x240` (`+0x2D6E080`); the scripts put the same hash here as at `+0x20` | `routeHashAndMode:Hash64`, low half |
| `+0x04` | u32 | the route's mode, to the record's `+0x40`; 2 = follow a waypoint recording (the scripts give 0 with a position, 2 with a recording) | high half |
| `+0x08` | 8 bytes | not read | `unused08:Any` |
| `+0x10` | Vector3 | to the record's `+0x60`; the scripts put a position here (from `_TAG_GET_TRANSFORM`) | `coords:Vector3` |
| `+0x20` | u32 | in mode 2: the waypoint recording, refused unless loaded (`+0x1CA4790` -> `+0x294EF80`, the lookup `REQUEST_WAYPOINT_RECORDING` and the other recording natives reach) | `waypointRecordingAnd24:Hash64`, low half |
| `+0x24` | u32 | to `+0x98` (scripts: 2, `0x8002`) | high half |
| `+0x28`, `+0x2C` | u32, f32 | to `+0xB0` (scripts: 4) and `+0xCC` | `value28AndFloat2C:Hash64` |
| `+0x30`, `+0x34` | u8, u32 | to `+0x108` and `+0x120` (scripts: 2 at `+0x34`) | `flag30AndValue34:Hash64` |
| `+0x38` ... `+0x3D` | six u8 | to `+0x138`, `+0x150`, `+0x168`, `+0x180`, `+0x198`, `+0x1B0` (scripts set `+0x39` to 1) | `flags38:Hash64` |
| `+0x40` | f32 | the record's `+0xEC` takes the larger of it and 2.0 | `float40AndEntity44:Hash64`, low half |
| `+0x44` | 16 bytes, unaligned | an entity, resolved by `+0x350170` and set on the task (`+0x4B786A0`) | the high half, then `entity48:Hash64` and the low half of `entity50:Hash64` |
| `+0x58` | 8 bytes | not read | `unused58:Any` |
| `+0x60` | Vector3 | to the record's `+0x1E0` | `vector60:Vector3` |
| `+0x70` | f32 | to `+0x204` | `f70:float` |
| `+0x78` | 8 bytes | not read | `unused78:Any` |

After the block, `_TASK_LEAD_PED` copies 24 bytes, five floats and a byte, that
`+0x4B789B0` puts where `TASK_LEAD_AND_CONVERSE`'s five floats and BOOL go (task `+0x4F4`,
`+0x554`, `+0x534`, `+0x514`, `+0x574`; the byte to the record's `+0x1C8`, as
`TASK_LEAD_AND_CONVERSE`'s BOOL): they were typed `entity2:Entity` and `ref19:Any*`, and are now
`floats00And04:Hash64`, `angle08AndFloat0C:Hash64`, `float10AndFlag14:Hash64` (the game's
script gives 10.0, 100.0, pi, 5.0, 0 and 1). The third float is an angle in radians: the workers
keep it when it is between 0 and pi and use -1 otherwise (`+0x44E26B1`, `+0x4B789F0`); the third
float of `TASK_LEAD_AND_CONVERSE` and of `_UPDATE_TASK_LEAD_AND_CONVERSE_SPEEDS` (the same task
fields, in the same order) is now `angle`. `_TASK_LEAD_PED_WITH_SPEED`'s last cell is the address
of a 16-byte block (two floats, two dwords, to task `+0x590` ... `+0x59C`; `_TASK_LEAD_PED` hands a
default of its own there): `speedSettings:Any*`.

**The pickup block** (`_CREATE_PICKUP_OBJECT_ASYNC` cells 0-13, then the cancel token and the task
type's token; `_APPLY_PICKUP_DATA_TO_OBJECT` cells 2-15 after the object). 112 bytes, read by
`+0x4C20EE0` and by `+0x5870980`, which both natives reach (apply reads only the fields from
`+0x20` and `+0x44` on):

| Block | Type | What the code does with it | Parameter |
|---|---|---|---|
| `+0x00` | u32 | the pickup definition, looked up by `+0x17896E0` (as `VI_SET_DYNAMIC_ENTITY_PICKUP_DEFINITION_KEY`'s `pickupDefinitionKey`, `CREATE_PICKUP`'s `pickupHash`) | `pickupDefinitionKey:Hash` |
| `+0x08` | 8 bytes | not read | `unused08:Any` |
| `+0x10` | Vector3 | the position of the object's matrix (scripts: `GET_ENTITY_COORDS`) | `coords:Vector3` |
| `+0x20` | i32 | to the pickup's `+0x34` when 0 or more (scripts: 50) | `i20:int` |
| `+0x28` | 8 bytes | not seen read | `unused28:Any` |
| `+0x30` | Vector3 | turned into the matrix's rotation with the order at `+0x40` (`+0x5F33EA0`; scripts: `GET_ENTITY_ROTATION`) | `rotation:Vector3` |
| `+0x40`, `+0x44` | u32, u32 | the rotation order (1-5; others the default); flags for the object (`0x898` added when `+0x5D` is set, bit 20 tested) | `rotationOrderAndFlags44:Hash64` |
| `+0x48` | u64 | used instead of the definition's own key (`+0x10` of it) when not 0; the scripts give a 64-bit hash constant (not proven to reach the model lookup) | `key48:Hash64` |
| `+0x50`, `+0x54` | u32, f32 | when not 0 handed to `+0x1891660`; the float to the creation's `+0x18` | `value50AndFloat54:Hash64` |
| `+0x58` ... `+0x5F` | u32, four u8 | `+0x58` to the pickup's `+0x17C` when not 0; `+0x5C` = 1 sets bit 7 of `+0x94`; `+0x5D` adds flags; `+0x5E` = 1 (scripts: 1) and `+0x60` tie it to a player; `+0x5F` inverted to the creation's `+0x40` | `value58AndFlags5C:Hash64` |
| `+0x60` ... `+0x62` | u8 | `+0x61` = 1 takes another path (`+0x3AF9EF0`); `+0x62` to the creation's `+0x12` | `flags60:Hash64` |
| `+0x68` | 8 bytes | not seen read | `unused68:Any` |

**The standalone interaction block** (`_REGISTER_STANDALONE_INTERACTION_FROM_STRUCT`, 22 cells,
`+0x4513AD0`): the first 64 bytes are `_REGISTER_STANDALONE_INTERACTION`'s arguments in a block
(`+0x00` the position, `+0x10` the entity (resolved by `+0x350170`; the position is used without
one), `+0x20` the vector handed with it, `+0x30` and `+0x31` its two BOOLs, `+0x34` its int, which
goes with the entity to `+0x1FD3110`, `+0x38` its last BOOL); `+0x48` is the plain native's first
int (when 0 it is found from `+0x44` through the table `+0x1AEF380` that
`_REGISTER_INTERACTION_GROUP_FROM_STRUCT` also reads); the 112 bytes from `+0x40` go to
`+0x59ED7C0`, which reads dwords at `+0x4C`, `+0x58`, `+0x68`, `+0x78` and `+0xA8` and addresses
of script objects at `+0x50`, `+0x60` (a script array), `+0x70` and `+0x80` ... `+0xA0` (the game's
scripts store references there). Typed so: `coords`, `entity`, `vec3`, `flags30AndValue34:Hash64`,
`b7`, `value40And44:Hash64`, `value48And4C:Hash64`, then `ref50:Any*`, `i58:int`, `ref60:Any*`,
`i68:int`, `ref70:Any*`, `i78:int`, `ref80` ... `refA0:Any*`, `iA8:int`.

**Type notes:**
- `_TRY_START_COOLDOWN`: the second cell is added to the game timer (`+0x5F2EF0`, what
  `GET_GAME_TIMER` returns) as the cooldown's end; the scripts give 30000 to 600000:
  `durationMs:int` (was `hash1:Hash`).
- `GET_CAM_SPLINE_NODE_PHASE` takes an index -1..7 into the table of eight ids that
  `GET_CAM_SPLINE_NODE_INDEX` searches (`0xAB42E40`), not a camera: `index:int`.
  `GET_CAM_SPLINE_NODE_INDEX` returns the index of its id in that table (-1 when not there); what
  the ids are is not known (`cam` kept, typed `int`).
- `SET_PLAYER_CONTROL`: the second cell indexes an array of 16-byte entries (maps) in the
  player's record (`+0x1A33B30`: `movsxd`, `shl 4`), with no bound check: `index:int`, not a
  BOOL.
- `DOES_SCRIPTED_COVER_POINT_EXIST_AT_COORDS`: cells 0-1 go to the ped lookup and 2-3 to the
  vehicle lookup (`+0xD35050`), then two BOOLs: the types were right (`ped:Ped`,
  `vehicle:Vehicle`); what it does fits the other name the sources give it,
  `_DOES_VEHICLE_ALLOW_PED`, more than its own.
- `SET_PLAYER_ANGRY`: the second cell is stored as a dword at `+0x258` of a component of the ped
  (found by hash `0xE41402CA`) when it is below 7 (negative values pass): `state:int`, valid 0-6;
  nothing else in the game reads or writes that field with this component's hash, so what the
  states are is not known (the scripts give 0 and 1).
- `_PIN_MAP_ENTITY_BY_GUID`: unchanged (the second 16 bytes are copied beside the entity into a
  pin record, `+0x29EA310` -> `+0x2762EE0`; nothing shows what they are).

### Batch 15: rows whose types disagreed with their handlers

Each handler read again, with the functions its cells reach:

- **Two floats in one cell**: `_SET_ANIMPOSTFX_TRANSITION_PARAMS` (cells 1 and 2),
  `_HIT_POOL_CUE_BALL` (cell 3), `_SET_POOL_BALL_POSITION` (cell 2), `_SET_POOL_CUE_STRIKE_OFFSET`
  (cell 1), `_SET_WATER_GRID_CENTRE_COORDS` (cell 0), `_OPEN_LIST_MENU_AT_COORDS` (cell 2) and
  `_SET_PED_MELEE_ATTACK_TIMER` (cell 2) read the cell with `vmovsd` and spread it as x, y
  (`vshufps … 4`): a pair of floats, x in the low half. The table has no two-float type, so they
  are `Hash64` (`floats1`, `positionXY`, `offsetXY`, `coordsXY`, `timer`): a float cell would
  leave y at 0.
- **64-bit values**: `_ADD_PROP_TO_MINIMAP` / `_REMOVE_PROP_FROM_MINIMAP` compare their first cell
  whole with the minimap's entries and use it as a hash-map key (`+0x1B63720`, `+0x1B628E0`):
  `minimapProp:Hash64`. `DOES_OBJECT_OF_TYPE_EXIST_AT_COORDS` hands its fourth cell to the model
  lookup `+0xBF810` (through `+0x26720A0`): `modelKey:Hash64`. `_SET_FISHING_BAIT`'s last cell is
  compared whole with the 64-bit values the fishing state keeps (`+0x2555040`, its `+0x40`):
  `bait:Hash64` (was `instantly:BOOL`).
- **Addresses**: `REMOVE_VEG_MODIFIER_SPHERE` reads the handle through its first cell and writes
  it back (`vegModifierHandle:int*`). `STAT_ID_SET_BOOL`'s first cell is the stat id's address
  (three dwords read, as the other `STAT_ID_*` natives' `statId:Any*`), then `value:BOOL`.
  `REPORT_CRIME` and `TASK_PUT_PED_DIRECTLY_INTO_MELEE` take one cell, the address of a block the
  worker reads at many offsets (`ref0:Any*`, `args:Any*`). `TASK_FOLLOW_NAV_MESH_TO_COORD` and
  `TASK_ENTER_ANIM_SCENE` take the ped and the address of a script object (the handler marks its
  heap card, as `PLAY_ENTITY_SCRIPTED_ANIM` does): `args:Any*` (the nav mesh block: `+0x08` a
  position, `+0x18` a float, `+0x20` a dword that must be -1 or more and not 0, `+0x2C` a float,
  `+0x70` an address) and `animScene:Any*`. `GIVE_PLAYER_RAGDOLL_CONTROL`'s second cell is an
  address the worker (`+0x3EAEF00`) fills from the ped's witness record (`outData:Any*`; what it
  does fits its other name, `_GET_WITNESS_INFO_FOR_PED`). The inventory listener natives take
  script references (heap cards marked): `_INVENTORY_LISTENER_CREATE` two, `_INVENTORY_CHANGE_LISTENER_CREATE`
  six after the inventory id; `_INVENTORY_USE_MISSION_INVENTORY`'s last two cells are addresses
  read through (`ref1`, `ref2:Any*`).
- **`SET_AMMO_IN_CLIP`**: the second cell is the address of a weapon's 16-byte inventory GUID,
  read as `_REMOVE_WEAPON_FROM_PED_BY_GUID` reads its `weaponGuid` (`+0x50E1440`, `+0x10FF7B0`):
  `weaponGuid:InventoryGuid*`, not a weapon hash. A resource cannot pass a GUID into a native yet
  (a `*` parameter takes a text or an out buffer), so its example was removed, as was
  `TASK_FOLLOW_NAV_MESH_TO_COORD`'s (it passed a float where the game reads an address).
- Read and left: `_STATSTRACKER_LOG_VEHICLE(_ITEMS)`, `_LOAD_GUID_ASSET` and
  `_REMOVE_LOADED_GUID_ASSET` take the address of 16 bytes (`Any*` is right);
  `GET_SHAPE_TEST_RESULT_INCLUDING_MATERIAL`'s last two cells are its two out-addresses handed on
  together. Still open: `GET_MATCHING_ENTITIES` (cells 4-5), `_ITEMDATABASE_GET_BUNDLE_ITEM_INFO`
  (cell 2), `_NETWORK_CAN_USE_ONLINE_PRIVILEGE` (cells 0-1) and
  `GET_NTH_CLOSEST_VEHICLE_NODE_FAVOUR_DIRECTION` (cell 5).

### Batch 16: script references, a time difference, and natives that take a script string

- **Script references**: 36 one-cell `Any` parameters whose handler marks the heap card of the
  slot holding them (the game's scripts pass the address of a script object there: listeners,
  callbacks, HUD messages, list menu items, localized text objects) are `Any*`, not 32-bit
  numbers: the five `_CREATE_BLACKBOARD_*_LISTENER`, the two radio overrides, `_REGISTER_TYPE`,
  `_CREATE_MARKER`, `_IS_LOCALIZED_TEXT_EMPTY`, the ten `_PLAY_HUD_MESSAGE_*`,
  `_RECORD_MESSAGE_HISTORY_ENTRY`, `_SET_MISSION_HUD_ITEM_TEXT_STRING`, `_SET_PAUSEMAP_MESSAGE`,
  `_UPDATE_LIST_MENU_ITEM_LABEL` / `_TEXT`, `_BUILD_DATA_FIELD_ARRAY`, the persistent character's
  two outfit callbacks, `_ALTER_PLAYER_ACTION_SET_HELP_TEXT` / `_LABEL`, `_UNREGISTER_TRACKED_CLIENT`,
  `_REGISTER_SAVE_DATA_CALLBACK`, `_EVENTS_UI_NOTIFY_OBJECT_CHANGED`, `UILOG_SET_CACHED_OBJECTIVE`,
  `_SET_ACTIVITY_CALLBACK`, `_SET_INSTANCE_CALLBACK`.
- **`_GET_DIFFERENCE_BETWEEN_TIMESTAMPS`**: the two ints are subtracted (absolute value) and the
  seconds broken into a date by `+0x51ACFB0`; cells 2-7 are six addresses the worker
  (`+0x13D9CB0`) writes dwords to, the last one the year less 1970 (`outYears:int*`) and the one
  before it the month less 1. The others stay placeholders (`int*`).
- **Natives that take a script string object**: 29 handlers read their text cell as the
  address of the game's script string object, not of characters (`PRINTSTRING` `+0x3CCFDD0`).
  Settled: the table types that cell `ScriptString`, and the call layer builds the object in the
  call's scratch (see "The script string object" below for the layout, the 29 and the rule that
  finds them). The six other `const char*` cells take no text and were retyped there.

### Batch 17: the last mismatches and the argument blocks

Each handler read with the functions its cells reach. Where a block cell holds fields the code
reads as separate 32-bit or 8-bit values, it is a `Hash64` named after its offset in the block
(`fields28`, `value40AndFloat44`): the cell's 64 bits go to the game whole, as the game's scripts
lay them out. Where a block field could not be tied to a meaning, the name only gives its offset.

**The four open mismatches (batch 15):**
- `GET_MATCHING_ENTITIES`: cell 4 is compared whole with the 64-bit model key of each entity's
  model (`+0x5B81710`: `[entity+0x20]` -> `+0x4E929D0(dword [+0x5C])` -> `[+0x60]`, the value
  `GET_ENTITY_MODEL` returns through `+0xC51630`); 0 matches any model. It is a model key
  (`Hash64`), not a 32-bit `Hash`. Cell 3 is a flag word (bit 0: use the entity set, bit 1:
  filter by `+0x30`), cell 2 the entity type (1-3, through a table of three type masks). The
  row is **not changed**: the native is one of the 29 that read a script string (batch 16), and
  its row waits for that work; that work should also make cell 4 `modelKey:Hash64`.
- `_ITEMDATABASE_GET_BUNDLE_ITEM_INFO`: cell 2 is the address of a script array the worker
  (`+0x3E9C100`) resizes (`+0x14A2360`) and fills with 16-byte entries (a 64-bit key, a byte, a
  dword per item of the bundle): `outItems:Any*` (was `index:int`). Cell 1 is an optional address
  of a script array of keys the items are matched against (`+0x3E9C3D0`). Cell 3 is not read:
  `unused3`.
- `_NETWORK_CAN_USE_ONLINE_PRIVILEGE`: cell 0 is not read (`unused0`); cell 1 is the address of
  16 bytes (dwords at `+0x00` and `+0x08` compared, `+0x220DC80`); cell 2 a mode (0 or 1).
- `GET_NTH_CLOSEST_VEHICLE_NODE_FAVOUR_DIRECTION`: cell 5 is the address the found node's position
  is written to (16 bytes, `+0x18101B0`: `vmovaps [rbx], xmm0`), cell 6 the address its heading is
  written to (a float), cell 7 the optional address of a node filter block (`+0x1A2E970` reads a
  position, a float, two 64-bit masks and flag bytes from it), cell 8 the search flags (`bt` 8 and
  9, `| 0x300`). So `outPosition:Vector3*`, `outHeading:float*`, `nodeFilter:Any*`, `nodeFlags:int`
  (were `nodetype:int`, `p10:Entity`, `p11:int`), as `GET_CLOSEST_VEHICLE_NODE_WITH_HEADING`.

**Argument blocks:**

| Native | Block | Read by | Fields |
|---|---|---|---|
| `_ADD_POPULATION_BLOCKING_AREA` | 64 bytes, cells 0-7 | `+0x5C202A0` | `+0x00` the area type: 8 and the jump table's 0, 2, 3, 10, 11 block without an area; 4/6/12 a sphere (`+0x10` its centre, `+0x30` its radius, both must not be 0); 5/7/13 a box (`+0x10` and `+0x20` its corners: the area keeps a min/max pair, `+0x2866810`); 1, 9 and above 13 a key at `+0x38`, looked up in a hash set (`+0x2864C80`). `+0x34` a duration in seconds (times 1000, added to the game time; 0 = no end). Returns the area's index, -1 when none is free |
| `TASK_ENTER_COVER` | 128 bytes, cells 0-15 | `+0x4BFC4A0`, `+0x4BFC5D0`, `+0x4BFC730` | `+0x00` the ped; `+0x10` a ped (`+0x526E340`) or `+0x20` a vehicle (`+0xD35050`) to take cover from, else the position at `+0x50`; `+0x30` a cover point id (0 = none, `+0x29E1180`), `+0x34` to the task's `+0x304` (scripts: 1, 2); `+0x38` a time in ms (times 0.001; -1 = no limit, 0 refuses the task), `+0x3C`, `+0x3E` flag bytes; `+0x44` a float (-1 = unset), `+0x48` a float to the task's `+0x1E8`; `+0x60` the cover position (task `+0x200`, `+0x220`); `+0x70` a dword (1 = another mode), `+0x75` ... `+0x7A` flag bytes |
| `_NETWORK_RESURRECT_LOCAL_PLAYER_2` | 96 bytes, cells 0-11 | `+0x4C1DB30` | `+0x00` the position, `+0x10` a second vector (copied beside it), `+0x20` a heading in radians (brought into -pi..pi), `+0x24` flags (bit 0 set by the game), `+0x28` an entity (16 bytes, `+0x350170`), `+0x38` a dword (> 0 sets a flag), `+0x3C` a vehicle (16 bytes, unaligned, `+0xD35050`), `+0x4C` a dword, `+0x50` a qword and `+0x58`, `+0x59` two bytes, copied into the request (`+0x2940880`) |
| `_TAG_ACQUIRE_PED_ASYNC`, `_TAG_ACQUIRE_VEHICLE_ASYNC` | 48 bytes, cells 0-5, then the cancel token and the task type's token | `+0x447A390`, `+0x44795E0` -> `+0x2A00040` | `+0x00` the scope and `+0x04` the name, the two hashes `_TAG_GET_PED_DATA` takes (the same lookup `+0x29F3BE0`); `+0x08` not read; `+0x10` the position (w set by the game); `+0x20` a rotation (only z used) |
| `TASK_FOLLOW_PAVEMENT_TO_COORD` | 32 bytes, cells 2-5 | `+0x44E80A0` | `+0x00` the target position, `+0x10` a float (to `+0x1A846F0` with 0.5), `+0x14` a time in ms (-1 = none, 0 refuses), `+0x18`, `+0x1C` two floats |
| `TASK_FOLLOW_POINT_ROUTE` | 48 bytes, cells 4-9 (after the ped and the ped to follow, `+0x526E340`, 0 = none) | `+0x44E8010` -> `+0x44D4B10` | `+0x00` a dword (to `+0x4B34870`), `+0x08` a 64-bit flag word (bit 1 added by the game; scripts: bit 8), `+0x10` ... `+0x1C` four floats (scripts: 1.5, 0, 2.0, 1.0) to the task's `+0x5AC` ... `+0x60C`, `+0x20` a vector (task `+0x630` when flags `0x70` are set) |
| `TASK_FOLLOW_WAYPOINT_RECORDING_ADVANCED` | 96 bytes, cells 2-13 | `+0x4A9A220` -> `+0x4B52D10` | dwords at `+0x00` ... `+0x0C`, four bytes at `+0x10`, a dword at `+0x14`, floats at `+0x18`, `+0x2C`/`+0x30`, `+0x34` (>= 0: a time, as above), `+0x3C`, `+0x50`; an entity at `+0x1C` (16 bytes, unaligned, `+0x7BA630`); a byte at `+0x38`; a vector at `+0x40`; `+0x58` not read |
| `_TASK_VEHICLE_FOLLOW_WAYPOINT_RECORDING_ADVANCED` | 96 bytes, cells 4-15 | `+0x59B17D0` -> `+0x1CA47E0` | dwords or floats at every 4 bytes from `+0x00` to `+0x5C` except `+0x10`, `+0x1C`, `+0x38`, `+0x50`; bytes at `+0x18`, `+0x19`, `+0x50` |
| `_GET_RADAR_BLIPS_BY_CATEGORY` | eight cells | `+0x44F5130` | each the address of a script array the blips of one category are written to (`+0x226C9C0` with categories 0-6 and 12, resized by `+0x14A2360`) |
| `_ADD_VEHICLE_CONTROL_INPUT_MODIFIER` | 52 bytes, cells 2-8 | `+0x3808500` -> `+0x38085A0` | `+0x00` the modifier's id (not 0; one already added with that id is ignored), then dwords and floats copied to the vehicle's list (72-byte entries), `+0x30` a byte |
| `_SET_RUBBER_BANDING_PARAMS` | 96 bytes, cells 2-13 | `+0x4AA03C0` -> `+0x2E506E0` | copied whole to the vehicle's record (`+0x2C` of a 0x88-byte entry); scripts set `+0x00` and `+0x14` to 1 and `+0x18` ... `+0x24` to the floats -15, 20, 30, 7. Returns FALSE when the vehicle has no record |

Also: `_PLAY_AMBIENT_SPEECH_WITH_PARAMS`'s first cell is the address of a script object (its heap
card is marked): `speechParams:Any*`. `_ITEMDATABASE_CREATE_ITEM_COLLECTION`'s first 48 bytes are
a filter copied whole (`+0x3E9F480`; the game's script fills it with dwords), cells 6-7 nine
BOOL bytes folded into a flag mask (`flags30`, `flag38`), cell 8 the address the collection's
size is written to. `TASK_GO_STRAIGHT_TO_COORD` and `VI_GIVE_ITEM_TO_PED_ASYNC` keep their
batch 2 and 9 rows.

### Batch 18: the remaining `Any` cells by the function they reach

The one-cell `Any` parameters left (305 before this batch) were grouped by the first function
each reaches (the analyzer's `deeper` record), and each group's function read once.

- **Model keys compared whole.** `_GET_RENDERTARGET_NUM_OF_MODEL`, `_GET_RENDERTARGET_HASH_OF_MODEL`,
  `_UPDATE_BINK_MOVIE_ON_MODEL` (the render target map, `+0x171F5C0` / `+0x260DDB0`: the 64-bit
  key compared with `cmp qword`, its own bits used as the map's hash), `_REMOVE_PARTICLE_FX_FROM_MODEL`
  (`+0x29E6C10`, a sorted list searched by the 64-bit key), `_REGISTER_ENTITY_VISUAL_STATE_MODEL`
  (`+0x2617F00`, stored as a map key), `_GET_MODEL_PART_OFFSET` / `_GET_MODEL_PART_SCALE`
  (`+0x24E8790`, a binary search on the 64-bit key), and the item database's model records
  (`cmp qword [record+0x20], key`: `_GET_MODEL_ITEMS`, `_GET_MODEL_ITEM_KEYS`,
  `_GET_ALL_VEHICLE_MODEL_TAGS`, and the eight `_GET_VEHICLE_*_FROM_MODEL`): `model:Hash64`. They
  are not shown to reach the model lookup itself, so their names stay `model`.
- **Model keys through the model lookup.** `GET_RANDOM_VEHICLE_IN_SPHERE` and its front and back
  bumper variants hand cell 4 to `+0xBF810` (`+0x4AAD680`; 0 = any model): `modelKey:Hash64`.
- **Scenario points are 16-byte handles.** The scenario map (`+0x74A300`, `+0x1930A50`) is keyed
  by the handle's first 8 bytes, compared whole; the natives that already took a scenario point as
  `entity:Entity` (`DOES_SCENARIO_POINT_EXIST` and others) read the same two cells. So
  `_GET_PED_USING_SCENARIO_POINT`, `_GET_SCENARIO_POINT_TIME_TILL_PED_LEAVES`,
  `_GET_SCENARIO_POINT_TYPE`, `_IS_SCENARIO_POINT_FLAG_SET`, `_SET_SCENARIO_POINT_RADIUS` and
  `_CLEAR_HANDOFF_OBJECT_FOR_POINT` take `scenarioPoint:Entity` (their `scenario:int` /
  `unused1:int` was the handle's second half).
- **Vehicle control inputs.** The five `_SET_VEHICLE_CONTROL_INPUT_*` / `_TRY_GET_VEHICLE_CONTROL_INPUT_*`
  natives take the input as one 64-bit cell whose halves are swapped (`rorx … 0x20`) and used as
  two keys (`+0x5D96B10`, `+0x3826E60`); the game's scripts write an input hash to its low half
  and 0 to its high half: `input:Hash64`. `_TRY_GET_VEHICLE_CONTROL_INPUT_INT` writes a dword to
  its last cell's address: `outValue:int*`.
- **Script references.** Cells whose callee marks the heap card of the address (the pattern of
  batch 16) or that the game's scripts fill with a delegate (`new_builtin`) right before the call:
  the five `_CREATE_BLACKBOARD_*_LISTENER`s' second cell (`+0x81B9B0`: `callback:Any*`; the first
  cell is the blackboard object), the nine `_EVENTS_UI_NOTIFY_ARRAY_*` (`+0x1C294F0`: the address
  of an array field inside a script object, `array:Any*`), and the callbacks of
  `_UNREGISTER_SCRIPTED_AUDIO(_SCENE)_CALLBACK`, `_SYNC_TRY_REGISTER_SCREENSHOT_CALLBACK`,
  `_REGISTER_DIALOG_CALLBACK`, `_REGISTER_UI_MESSAGE_CALLBACK`, the four law record callbacks,
  `_REGISTER_ON_ANY_DOOR_EVENT`, the four `_REGISTER_ON_DOOR_*`, `_REGISTER_GAMEMODE_CALLBACK`,
  `_UNREGISTER_CALLBACK_FOR_THIS_SCRIPT` and `_REGISTER_PAGE_CALLBACK`: `callback:Any*`.
  (`_REGISTER_SCRIPTED_AUDIO(_SCENE)_CALLBACK`, `_REGISTER_HASH_CALLBACK` and
  `_SET_UIAPP_EVENT_HANDLER` stay `Any`: their call sites do not show what the cell holds.)
- **Two string natives (coordinator's reading, rows left for the script string work):**
  `GET_LENGTH_OF_LITERAL_STRING`'s worker is the same hash dispatcher as
  `_GET_ARBITRARY_STRING_HASH`'s (`+0x4F66800`, kind `0xF` against kind 5): it returns a hash
  of the text, not its length. `GET_HASH_KEY`'s worker (`+0x4FC2180`) picks the hash function by
  kind from a table (kind 0). Their parameter types are left to that work, as are the six other
  `const char*` parameters it changes (`GET_INTERIOR_AT_COORDS_WITH_TYPE`, the three
  `_NAVMESH_*_SWAP`, `REQUEST_STREAMED_TEXTURE_DICT`,
  `_DATABINDING_ADD_DATA_CONTAINER_FROM_PATH_BY_HASH`).

### Batch 19: task tokens, 64-bit keys, location slots

- **Task tokens.** Every native that reaches one of the six script task token routines
  (`+0x192D3C0`, `+0x1ACDB30`, `+0x1C17700`, `+0x5D53770`, `+0x5DC2E70`, `+0x5E51CE0`: the same
  code, which takes the address of a 64-bit cell and a dword, finds the running thread's task
  table and binary-searches it by the dword) was listed with the two cells it hands them. In each
  the qword cell is the one before last and the dword the last one. 27 natives whose pair still had
  placeholder names now take `cancelToken:Any, taskTypeToken:int`, the names `CREATE_OBJECT` uses
  (among them `GIVE_LOADOUT_TO_PED`, `_CLONE_PED_ASYNC`, `_REQUEST_MODEL_ASYNC`,
  `_TEXTURE_REQUEST_ASYNC`, `_LOAD_STREAMING_GROUP_ASYNC`, `_TAG_UPDATE_SCOPE_ASYNC`, the two
  `_FORCE_POPULATION_REFRESH_*TASK`s and the save-game waits); `_REQUEST_OUTFIT_FROM_PED` takes
  `wait`/`waitSlot` like the other outfit requests that reach `+0x5DC2E70`. Names only: a
  resource cannot make a token, so these natives are still not for resources.
  `VI_CREATE_PED_ASYNC`/`_CREATE_PED_OUTFIT` keep their rows (the token's cell comes from the
  stack after a 12-byte pair, batch 9).
- **Texture requests.** `_TEXTURE_REQUEST_HAS_LOADED`/`_HAS_FAILED` hand cell 0 whole to
  `+0x274D8B0`, which divides it by the map size and compares it with each entry's qword:
  `request:Hash64`. (0 in either cell gives TRUE without a lookup.)
- **Deeplink arguments.** The four `_GET_DEEPLINK_ARG_*` parse the argument's text into their
  second cell's address: `_INT` writes a dword (`+0x221F4C0`, `outValue:int*`), `_GUID` 16 bytes
  (`+0x114D230` clears 16 then fills them: `outGuid:Any*`, give two cells).
- **Gamer handles.** `_NETWORK_CHECK_PRIVILEGE_FOR_GAMER_HANDLE`, `_NETWORK_GET_DISPLAY_NAME_FROM_HANDLE`
  and `_NETWORK_GET_PROFILE_DATA_FROM_HANDLE` hand cell 0 to `+0x17592B0` -> `+0x1A373B0`, which
  reads 12 bytes from that address as a bit stream: `gamerHandle:Any*`, as
  `NETWORK_GET_PLAYER_FROM_GAMER_HANDLE` already had.
- **Script references at the call sites.** `_CREATE_PROPERTY_LISTENER`'s second cell is a delegate
  the game's scripts build right before the call (`callback:Any*`); `_GET_SCRIPT_GAME_MODE_PARAMS`'s
  and `_GET_ALL_MATCHING_VOLUMES`'s second cells get a local's address (`Any*`). Left `Any` (the
  call sites push a local's value, not an address, and the callee only marks it):
  `CREATE_ANIM_SCENE.any1`, `_CREATE_LOCALIZED_TEXT_FROM_LABEL_WITH_ARG.arg`,
  `_CREATE_LOCALIZED_TEXT_WITH_ARGS.any2`.
- **Model and asset keys compared whole.** `_IS_ESTATE_ENTRY_ENTITY_MODEL` and
  `_SYNC_GET_DATA_FOR_MODEL` (`+0x447B030`: the key compared with `cmp qword` at `+0x1D8` and in
  the 48-byte list at `+0x40`; the second writes the matching entry's id, a dword:
  `outData:int*`), `_ADD_INTERACTION_ENTITY_MODEL` / `_REQUEST_INTERACTION_ENTITY_MODEL_RELEASE`
  (`+0x17B81F0` / `+0x1626660`: a hash map keyed by the whole qword), `_UNMARK_ACTIVE_MODEL`
  (`+0x2870210`, likewise): `model:Hash64`. `_LOAD_GUID_ASSET_WITH_KEY` /
  `_REMOVE_LOADED_GUID_ASSET_WITH_KEY` compare their key with `cmp qword`: `key:Hash64`.
- **64-bit values.** `_COLLECTABLE_SET_TIME_FOUND` stores its time whole and keeps the largest
  (`+0x2F637E0`, an unsigned qword compare); `_TELEMETRY_EVENT_SET_INT64` writes its value whole
  into the event's 64-bit field (field type 3): both `Hash64`.
- **Location slots.** The natives that take a `locationSlot` (`_CLEAR_POSITION_OVERRIDE_FOR_LOCATION_SLOT`,
  `_OVERRIDE_LOCATION_SLOT_COORDS`, `_SET_ENTITY_FOR_CONTENT_LOCATION_SLOT`,
  `_GET_PERSCHAR_OF_CONTENT_LOCATION_SLOT`) and `_GET_ELEMENT_ENTITY_OF_LOCATION` /
  `_GET_ELEMENT_ENTRY_HASHES_OF_LOCATION` read one 64-bit cell: the low dword is the location's id
  (the location map `+0x2F04FE0`, keyed by a dword, as `_GET_HIDDEN_FLAG_OF_LOCATION`'s
  `location:int`), the high dword (`shr …, 0x20`) the slot's index, checked against the
  location's slot count. `Hash64`, given packed (`location | slot << 32`).
- Not concluded: `_EVICT_IPL_HASH` / `_UNLOAD_IPL_HASH` (`+0x23D72A0` only stores the cell),
  `_TEXTURE_REQUEST_ASYNC`'s first two cells (stored in the task at `+0x14C`/`+0x154`).

### Batch 20: 64-bit flag masks read past the entity lookup

The Any-left grouping names the first function a cell reaches; for these the cell only rides
along through the entity lookup (`+0x7BA630`) or a task builder, and is used later:

- `_GET_ENTITY_ITEM_HAS_FLAGS` (`+0x2084D30`: `andn` of the entity's flags with the cell, the low
  60 bits tested) and `_SET_ALL_ENTITY_CARRYING_FLAGS` (`+0x3C28920`: the cell cut to its low bits
  with `bzhi` and compared with the stored qword): `flags:Hash64`.
- `_GET_DOOR_IS_FLAG_SET` (`+0x3CE2990` -> `+0x30AA960`): the cell is compared whole with
  single-bit 64-bit constants (`+0x30AA6B0` maps each to a bit index below 29): `flag:Hash64`.
- `_TASK_FLEE_PED_ADVANCED` / `_TASK_FLEE_COORD_ADVANCED`: the qword cell 5 goes to the flee task
  builder (`+0x5B4DBC0`), which tests and shifts it as a 64-bit mask (`bt`, `shl …, 0x1E`,
  `andn`): `fleeFlags:Hash64` (the coord variant's `any3` had no name).
- `_SET_ENTITY_WEAPON_STORAGE`'s third cell is an address the game reads through (`+0x44EF440`:
  tested for null, then `+0x8`, `+0x10` and entries from `+0x28`): `storage:Any*`.
- Read, nothing to change: `UI_PROMPT_SET_TAG.tag` and `_SET_PLAYER_ACTION_PROMPT_PROFILE.profile`
  (the first function they reach only looks the prompt or action up; the cell is used later and
  was not followed; batch 21 follows them).

### Batch 21: cells followed past the lookup, by hand

- `UI_PROMPT_SET_TAG.tag`: after the prompt lookup (`+0x29E8D30`) the worker hands the cell to
  `+0x508DB0`, which compares it whole with the prompt's `+0xBD0`, stores it there and marks the
  prompt changed (`+0x124` bit 1). Nothing else in the game was seen reading `+0xBD0`, and the one
  call site in the game's scripts passes a 64-bit field it first checks against 0: a value or a
  reference, not proven which. **Left `Any`.**
- `_SET_PLAYER_ACTION_PROMPT_PROFILE.profile`: refused when 0; stored at `+0x08` of a deferred
  command (vtable `0x6625A80`, applied by `+0x36CC560` to `+0x40` of the action's component). The
  game's scripts box a 64-bit hash constant in a script value and pass its address (12 call
  sites): `profile:Any*`.
- `_GET_INCLUDED_ITEMS_OF_KIT` and `_GET_IDENTIFIERS_OF_KIT_ATTRIBUTE`: the first cell is refused
  unless both halves are non-zero; the low dword is the kit, looked up in item store 0
  (`+0x65FB0` -> `+0x3E24460`), the high dword is searched for among the kit's 0xB8-byte entries
  (`+0x3E49430`, the kit's parent at `+0x04` searched next). The script builds the cell with two
  dword stores: `kitAndEntry:Hash64` (`kit | entry << 32`).
- 64-bit item keys searched whole: `_GET_OVERRIDE_ITEM_ID` (`+0x24BCCA0` -> `+0xFF550`, a binary
  search of 16-byte key/record pairs; the result is the record's `+0xB0`, or 0 when it is the key
  itself): `item:Hash64`, returns `Hash64`. `_CAN_PED_PICK_UP_ITEM` (`+0xA35100`, the same kind
  of search) and `_NETWORK_SPAWN_CONFIG_SET_UNIT_SIZE_FROM_ITEM` (`+0x3243BD0`: `cmp qword
  [record+0x20]`, the field batch 18's item records are keyed by; the unit size is the record's
  model bounds): `item:Hash64`.
- Ropes: `_ROPE_ADD_ATTACHMENT`'s second cell is the address of the attachment's description
  (`attachment:Any*`); its third is an address the worker (`+0x4480F40`) writes the new
  attachment's key to: a byte 1 at `+0x00`, the id at `+0x04`, its kind at `+0x08`
  (`outKey:Any*`). `_ROPE_RELEASE_ATTACHMENT_BY_KEY` reads that same 12-byte key through its cell
  (`+0x447FB00`: `+0x00` set, `+0x04` the id, `+0x08` the kind 1 or 2): `key:Any*`.
  `_ROPE_GET_ENTITY_ROPES` / `_ROPE_GET_WORLD_ROPES` fill a script array through their last cell
  (`+0x447FC70`, resized by `+0x14A2360`): `outRopes:Any*`. `_ROPE_SET_LENGTH` / `_ROPE_BREAK`'s
  address cells are another block (an anchor: `+0x00` a dword, `+0x04` a set byte, `+0x10` its
  kind 1-3, `+0x20` a selector 1-4): names left.
- `_TASK_FLEE_PED_ADVANCED.i2` and `_TASK_FLEE_COORD_ADVANCED.duration` go to the flee task builder
  (`+0x5B4DBC0`) in the stack slot where `TASK_FLEE_PED` / `TASK_FLEE_COORD` put their `fleeType`
  (`[rsp+0x20]`): `fleeType:int`. Their float and int after `fleeFlags` take the place of the
  -1.0 and -1 the plain natives pass (names left).
- Left: `_EVICT_IPL_HASH` / `_UNLOAD_IPL_HASH` (only stored), `_TEXTURE_REQUEST_ASYNC`'s first
  two cells (stored in the task).

### Batch 22: every cell followed several calls deep

A new reading follows every argument cell, 32-bit ones too, from the handler through the
functions it reaches, five calls deep: kept in callee-saved registers across lookups, through
stack arguments, and into leaf functions with code after their first `ret`. A register only
counts as handed on when the callee reads it. For each cell it records the functions and
registers it reaches past the first one, the fields it is stored to and compared with, and the
constants and masks it is tested against.

- **Names from shared functions.** A placeholder that reaches, past the first function, the
  same function and register (or the same field store or compare) as a named parameter of
  another native, where no more than eight to sixteen natives reach that place and every named
  parameter there has the same name, took that name (and `Hash` where those parameters are
  `Hash`): 143 parameters, repeated until no new names came. Examples: `_TASK_VEHICLE_DRIVE_TO_COORD_2`'s
  cells reach `TASK_VEHICLE_DRIVE_TO_COORD`'s task builder in the same stack slots
  (`drivingStyle`, `drivingMode`, `stopRange`, `straightLineDist`); the law natives' second cell
  reaches `_IS_WANTED_BY_FACTION`'s faction lookup (`faction`); `_SET_ENCODED_DATE_TIME`'s cells reach
  `SET_CLOCK_DATE`'s date setter (`day`, `month`, `year`); the robbery natives reach
  `_TRIGGER_ROBBERY_ITEM_EVENT_WITH_ENTITY`'s site lookup (`siteHash`); the sprite natives reach
  `DRAW_BINK_MOVIE`'s draw call in the same stack slots (`height`, `rotation`, `r`, `g`, `b`, `a`);
  the estate natives reach `_GET_ESTATE_GUID`'s lookup (`estate`). `SET_ANIM_RATE`'s first cell
  reaches the ambient emitter lookup (`emitter`): the native sits among the audio handlers and its
  name does not fit what it does. Not taken: places where the named parameters disagree, and
  matches whose name the native already gives another cell (below).
- **Names given to the wrong cell.** `_UNLOCK_IS_NEW`, `_UNLOCK_IS_LOOTABLE`,
  `_ITEMDATABASE_GET_AWARD_ITEM_COUNT`, `_ITEMDATABASE_GET_AWARD_UNLOCK_FLAG_COUNT`,
  `_ITEMDATABASE_GET_PRIORITY_ACCESS_AWARD` and `ITEMDATABASE_IS_BUYABLE_AWARD_VALID`: the worker
  reads only the first cell, which goes where `UNLOCK_IS_UNLOCKED`'s `unlockHash` and the award
  natives' `award` go; the second cell is never read. So the first is `unlockHash` / `award` and the
  second `unused1`. The two count natives return a 16-bit count (`movzx … word`): `int`, not `Hash`.
- **Cells nothing reads** (`unusedN`, 28): the handler hands the cell to its worker in a register that
  neither the worker nor anything it hands the register on to reads (read conservatively: the
  whole function, calls not clearing it), and the handler does nothing else with it; or the handler
  does not read the cell at all. Most are the last int of the item database natives (22, among
  them `_ITEMDATABASE_GET_BUNDLE_ITEM_COUNT`, `_ITEMDATABASE_GET_ITEM_SUBSETS`,
  `_ITEMDATABASE_LOCALIZATION_GET_VALUE`), and `_UNLOCK_SET_NEW`'s third,
  `_SET_ATMOSPHERE_TIMECYCLE_PARAM`'s second, `REMOVE_VEHICLE_CREW_EMBLEM`'s and
  `_GET_DEFAULT_ITEM_SLOT_INFO`'s int, `_TELEMETRY_FAST_TRAVEL`'s first, `_REMOVE_PED_WEAPONS_OF_TYPE`'s
  last.
- **Types from the same places.** `ADD_COVER_POINT`'s first cell and
  `_TASK_PUT_PED_DIRECTLY_INTO_COVER_FROM_COORDS`'s `p14` reach the scripted cover point lookup
  (`+0x29E1180`): `coverpoint:ScrHandle`. Four law natives' item set cells reach the item set
  lookup (`+0x8BC520`): `itemset:ItemSet`. `_REMOVE_MAP_ENTITY_EXTENSION` hands its qword where
  `_SET_TRACKABLE_MAP_ENTITY_GROUP_ENABLED`'s `group` goes (`group:Hash64`);
  `_DOOR_SYSTEM_CLEAR_FORCED_OPEN_PLAYER` hands its cell, never read through, to the door request
  lookup the other door natives' `door:Hash64` reach. `_GET_RANDOM_WATER_NODE`'s `any5` is
  `GET_RANDOM_VEHICLE_NODE`'s `outPosition:Vector3*` in the same call; `_DRAW_SCRIPT_SPRITE_WITH_UV`'s
  first cell goes where `_IS_TEXTURE_IN_DICT`'s `textureName:Any*` goes; `_REGISTER_TYPE_FIELD`'s
  third reaches the script array notifier `+0x133BDA0` (`array:Any*`).
- Read, not taken (the evidence names a cell the native already names, or the place is not
  specific): `_GET_GROUND_Z_AND_MATERIAL_FOR_3D_COORD.i2`, `_COUNT_PEDS_IN_COMBAT_WITH_TARGET_OF_FACTION.i1`,
  `_ADD_TO_SECONDS_SINCE_BASE_YEAR.i1`, `_GET_DEFAULT_OUTFIT_COLLECTION_FOR_PERSCHAR.i1`;
  `_CREATE_PED_OUTFIT` / `_CREATE_PED_VARIANT` keep their rows (batch 19). Batch 23 settles
  `_COUNT_PEDS_IN_COMBAT_WITH_TARGET_OF_FACTION` and `_ADD_TO_SECONDS_SINCE_BASE_YEAR`.

### Batch 23: the scripts' own variables, and the date workers

95 parameters in 67 natives.

- **Script data flow, run again on the current table.** A placeholder whose script variable is
  also handed, at other call sites, to named parameters that agree (at least two uses and four
  in five of them) takes that name when the types agree: conversation and scripted speech ids,
  `itemset`, `faction` for the law recognition natives, content `location`s, ambient spawn
  `spawnGroup` / `entry`, elevator `floor`s (`_MOVE_STORED_CHARACTER_ITEM`'s two slots are
  `fromSlot`, `toSlot`), faction `compound`s, `scriptArea`, door `ratio`s,
  `CLEAR_PED_TASKS`'s `resetCrouch` and others (57 rows). Where the types disagreed the handler
  was read instead: `_GET_DOOR_ENTITY_HEALTH`'s cell goes to the door request lookup
  (`door:Hash64`), `SET_PED_OWNS_ANIMAL`'s third is a `volume:Volume`, `_IS_STORED_ROUTE_TO_BLIP`'s
  second a `blip:Blip`, `_EQUIP_VEHICLE_SETUP_IF_VALID`'s third the `presetHash`.
- **The date workers.** `_TRANSLATE_SECONDS_SINCE_BASE_YEAR` (`+0x13D9CB0`) fills a date
  (`+0x51ACFB0`) and copies its fields out in order: second `+0x18`, minute `+0x14`, hour `+0x10`,
  day `+4` (less one), month `+8`, year `+0xC` (less 1970). `_GET_DIFFERENCE_BETWEEN_TIMESTAMPS`
  and `_GET_DIFFERENCE_BETWEEN_NOW_AND_TIMESTAMP` hand the same six addresses on in the same order
  (`outSeconds` … `outYears`). `_ADD_TO_SECONDS_SINCE_BASE_YEAR` (`+0x208E0D0`) adds its cells to
  the date read from its first cell's address (`timestamp:int*`): seconds, minutes, hours as the
  time adder's last three (`+0x51AD0E0`), then days `+4`, months `+8`, years `+0xC`, and writes
  the timestamp back; `_SUBTRACT_FROM_SECONDS_SINCE_BASE_YEAR` (`+0x5DAD050`) is the same with the
  values negated.
- **One name on the wrong cell.** `_COUNT_PEDS_IN_COMBAT_WITH_TARGET_OF_FACTION`'s second int is
  the one looked up as a faction (`+0xC5F790`); the third, named `faction` before, is or'd with
  `0x200000` and handed on as search flags (`flags:int`).
- Propagation names from batch 22's matching after these: `_GET_ENTITY_INTERACTION_ACTIVE.slot`,
  `_ADD_CONTENT_LOCATION_TAG.nameHash`, `_SET_POOL_AIMING_ENABLED.table`, `_TAG_GET_TRANSFORM.nameHash`.
- Not taken: `_GET_GROUND_Z_AND_MATERIAL_FOR_3D_COORD`'s two ints both reach the same flag tests
  (`+0x56C3510`), so which one is `flags` stays open; `_GET_DEFAULT_OUTFIT_COLLECTION_FOR_PERSCHAR`'s
  two ints are compared alike; `_ITEMDATABASE_GET_FITS_SLOT_INFO.i3`; and the flow names of
  `_GET_COP_POPULATION_SET_FOR_JURISDICTION`, `_GET_DIFFERENCE_BETWEEN_TIMES`,
  `_ADD_CHILD_GOAL_CONTEXT`, `_ADD_RELATIONSHIP_SCRIPT_EVENT`, `_REMOVE_INVENTORY_GUID_FOR_MOVE`,
  where the agreeing uses were few and the native's subject differs.

### Batch 24: two cells taken for one, names that disagreed, the flow's type rows

54 rows.

- **Two cells that were one 16-byte parameter.** A handler that loads two cells with one 16-byte
  move and stores them as the callee's two stack arguments (no address taken) hands over two
  separate values; the table had typed such a pair as one `entity:Entity` (a placeholder name the
  counts did not see), so the framework would have handed a ROME VI entity handle where the game
  writes through an address. A scan of every handler for the pattern (`guidstack.py`) found 15;
  each was read:
  - `_GET_GROUND_Z_AND_MATERIAL_FOR_3D_COORD` (`+0x3EB1B70`): both ints go through the script
    flag converter `+0x56C3510`; the first is the probe's include mask (`desc+0x470`, tested
    against each object's type flags `+0x411B60`, and its bit 31 adds a water test), the second
    goes to `desc+0x480`, which `+0xFECCE` tests against the object's flags to **skip** it:
    `excludeFlags`. Out cells: the ground height (`outGroundZ:float*`, the probe's hit z), the
    hit material's name hash (`+0x4FC21D0` finishes a joaat: `outMaterialHash:Hash*`), and the
    hit's flags back in script form (`+0x4488530`, the converter's inverse; `0x80` when water is
    higher: `outHitFlags:int*`).
  - `_GET_DIFFERENCE_BETWEEN_TIMES` (`+0x3CE2C10`): `|a - b|` in seconds, then divided by 60,
    3600, 86400 and 31536000 into five addresses: `timestampA`, `timestampB`, `outSeconds`,
    `outMinutes`, `outHours`, `outDays`, `outYears`.
  - `_DOES_RAY_INTERSECT_SPHERE` (`+0x3EB6110`): ray `origin` + t `direction` against a sphere
    (`centre`, `radius`); writes the hit position (origin + t·direction), the unit vector from the
    centre to it, and t: `outHitPosition:Vector3*`, `outHitNormal:Vector3*`, `outDistance:float*`.
  - `_LINE_INTERSECTS_TRIANGLE` (`+0x3E9A780`), `_LINE_INTERSECTS_BOX` (`+0x3E9AAB0`, six calls of
    the same face test) and `_LINE_INTERSECTS_CAPSULE` (`+0x3E9A8D0`): the line's two ends are the
    two vectors before the outs (`lineStart`, `lineEnd`; the triangle's three corners are
    `vertexA..C`); the outs are the hit position (start + t·(end − start)), for box and capsule a
    second vector (the face axis of the box face hit; the capsule test's own vector out), and the
    distance along the line: `outHitPosition`, `outHitNormal`, `outDistance`.
  - `_GET_WEATHER_FORECAST` (`+0x3EAEF80`): `+0x2370E40` gives two weather indices and a blend;
    the two weather types' hashes (table stride 0x38) go to the first two outs (the scripts hand
    the first to the weather name natives: `outWeatherType`, `outNextWeatherType`), the blend to
    `outBlend:float*`, and two floats computed per weather (`+0x4344310`) to the two cells that
    were `entity`: `ref4:float*`, `ref5:float*`.
  - `GET_CLOSEST_ROAD` (`+0x4485E80`): two vectors (`p6`, `p7`: `p7` was `Any*`, too small for
    the 16-byte store), two ints from bytes `+0x1A`/`+0x1B` of the link found and a float from
    `+0xC`: `p8:int*`, `p9:int*`, `p10:float*`.
  - `GET_POSIX_TIME`: six addresses handed to one virtual call; the last two are `ref4:int*`,
    `ref5:int*` like the first four (the order of the fields is not shown by the image: the
    names of the first four are kept).
  - `HAS_BULLET_IMPACTED_IN_BOX` (`+0x4C08520`): four int outs (three start at -1, one at 0);
    `_INVENTORY_IS_ITEM_KIT_ENTRY_AT_INDEX` (`+0x3EA7230`): the 12-byte entry's three dwords;
    `_GET_ANIM_ITEM_CLIP_DATA` (`+0x584C1B0`): two dwords, three floats, one int (the cell named
    `outCoords` gets a float); `_TRY_GET_MATCHING_DISPLAY_MEDIA_WITH_FILTER` (`+0x3E94670`): a
    third array like the first two and an out block written at `+0x18..+0x24` (`Any*`).
  - `VI_CREATE_PED_ASYNC` and `_CREATE_PED_OUTFIT` (both into `+0x115B2F0`): the last three cells
    are a qword, the cancel token (`+0x192D3C0(&cell, taskTypeToken)`) and the task-type token:
    `any11`/`any10`, `cancelToken:Any`, `taskTypeToken:int`.
- **A packed block.** `_SET_NITROUS_AI_ENABLED` copies 28 bytes from its fourth cell into the
  vehicle's component (`+0x4AA0F70`, `+0x5DC`): the cells are `values18And1C:Hash64`,
  `values20And24:Hash64`, `values28And2C:Hash64`, `value30:int` (was `entity2:Entity`).
- **The 18 "conflict" rows** (two names reached the same place), each handler read:
  - `_COPY_OUTFIT_COLLECTION_TO_PERSCHAR_OUTFIT` had its first two names swapped: the first cell
    is compared with the persistent character table (stride 0x948) and the second refused at
    `0xFFFF` as a collection handle (`+0x27C4BB0`): `perschar:Hash, collection:int, outfit:Hash`.
  - `_RESET_STORED_PERSCHAR_OUTFIT` and `_GET_DEFAULT_OUTFIT_COLLECTION_FOR_PERSCHAR` share
    `+0x27C3000`, which writes the last **active condition** of the player model's list
    (`+0xFCE80` is `_CONDITION_IS_ACTIVE`'s worker; fallback `0xE4DF46D5`) to the third cell:
    `outCondition:Hash*` (the default collection's cell had been named `outCollection`; the
    collection is the return). The second int is the outfit `+0x27C4BB0` takes: `outfit:Hash`.
  - `_GET_HANDLE_OF_PERSCHAR_OUTFIT.outfit` (`+0x1143180`, checked by the outfit test
    `+0x2778150`), `_DOES_PERSCHAR_MATCH_OUTFIT_CONDITION` (`perschar` by the lookup
    `+0x5168730`, `condition` searched in the condition table), `_GET_PLAYER_PERSCHAR_INCLUDED_KIT`
    (`perschar`, the cell `+0x27C2F60` takes), `_REQUEST_OUTFIT_HASH_FOR_BODY_TYPE.kit` (checked
    by `+0x1A67880`, the kit test `_DOES_KIT_EXIST` uses), `_GET_RECOGNITION_BY_LAW_OF_PED_WITH_OUTFIT.collection`
    (refused at `0xFFFF`, handed to `+0x30212C0`), `SHAKE_SCRIPT_GLOBAL.shakeName`
    (`+0x4166C40`'s name, as `SHAKE_GAMEPLAY_CAM`), `_UNLINK_TRACKED_VEHICLE_TYPE.trackedType`
    (searched by `+0x3B2BE40`, the register native's list), `_CLAIM_FORCED_EVENT_PERSCHAR.model`
    (put into the map `HAS_COLLISION_FOR_MODEL_LOADED` reads, `+0x2DE6770`),
    `_COLLECTABLE_GET_CATEGORY_NAME.category` (the `_COLLECTABLE_CATEGORY_GET_DATA_*` lookup
    `+0x2F654A0`), `_HAS_NAMED_VEHICLE_CONTROL_INPUT.group` (the same part-group list as
    `_ARE_ALL_VEHICLE_PARTS_INTACT_IN_GROUP`), `_REGISTER_INTERACTION_DISPLAY_TARGET.interaction`
    (`+0x2822BF0`, as the unregister native).
  - The route-node natives: `_GET_ROUTE_NODE_LINK_ENTRY_COUNT`/`_VALUES` and
    `_TRY_GET_LOCATION_VALUE_SUBENTRY_KEY` search the same two-level table (`+0x2B325D0`: a node
    key, then a link key); the second key is `link`, the third cell an `index` checked against the
    entry's count. `_TRY_GET_LOCATION_VALUE_SUBENTRY_KEY`'s second cell, named `routeNode` before,
    is that `link`; its out is one dword (`outKey:int*`).
  - Not taken: `_UNLOAD_PED_ITEM_INTERACTION.i1` and `_HAS_WEAPON_ASSETS_LOADED_FOR_PED.i1` are
    keys of generic hash maps (`+0x504440`) of the ped's inventory component; the category name
    came only from the shared map search.
- **The flow's type rows**, handlers read: `GET_MAX_AMMO_BY_TYPE` writes the maximum into its
  second cell (`outMaxAmmo:int*`, the scripts hand it on as `SET_PED_AMMO_BY_TYPE`'s count);
  `_TRY_GET_STATE_FOR_GUID` writes a dword and two bytes (`outLocation:int*`, the scripts' location
  variable; `ref2`/`ref3` `BOOL*`); `_GET_POSITION_BY_SIDE_OF_ROAD_USING_HEADING` writes a 16-byte
  position and a float (`outCoords:Vector3*`, `outHeading:float*`). Left: the BOOLs of
  `_SET_HIDDEN_CONTENT_LOCATION`, `_REMOVE_FOLLOWER_FROM_PED`, `_ACTIVATE_VEHICLE_FLAG_OVERRIDE` and
  `PAUSE_SCRIPTED_CONVERSATION` (each is tested as a BOOL), `_INVENTORY_CREATE_ITEM_COLLECTION_BY_REQUEST.ref1`
  (a script object handed on by address), `_FIND_CLOSEST_LOCATION_OF_TYPE_WITH_FLAGS.i3` (a dword,
  not the entity the flow suggested).

### Batch 25: addresses the game writes one value through; state setters' BOOL

An `Any*` parameter whose every use in the handler (and the workers it is handed to) is a store
at offset 0 of one width, with no other field touched, is an address the game writes one value
through: a dword stored by `mov` is `int*`, a byte `BOOL*`, a 16-byte `vmovups`/`vmovaps` pair
`Vector3*` (scratch out-buffers are 16-byte aligned), and the one whose store is an entity handle
`Entity*`. Found with the deeper data flow (`handlers-deep.jsonl`), a sample read again by hand; a
row whose name says remove or delete, whose stores land in a script object (`GUID` values,
focus info, item interaction data, `_INVENTORY_TRANSFER_ITEM`) or whose single store was a
float or an 8-byte value was left. Names were kept; only the types changed.

- `int*` (64): `_CONVERT_DAY_FRACTION_TO_TIME.outMinutes`, `_CONVERT_DAY_FRACTION_TO_TIME.outSeconds`, `_SET_ENCODED_DATE_TIME.ref0`, `_COLLECTABLE_CATEGORY_GET_DATA_ARRAY_SIZE.outData`, `_COLLECTABLE_CATEGORY_GET_DATA_HASH.outData`, `_COLLECTABLE_CATEGORY_GET_DATA_HASH_ARRAY_ELEMENT.outData`, `_COLLECTABLE_CATEGORY_GET_DATA_INT.outData`, `_COLLECTABLE_CATEGORY_GET_DATA_STRING.outData`, `_COLLECTABLE_GET_DATA_ARRAY_SIZE.outData`, `_COLLECTABLE_GET_DATA_HASH.outData`, `_COLLECTABLE_GET_DATA_HASH_AT_INDEX.outData`, `_COLLECTABLE_GET_DATA_INT.outData`, `_COLLECTABLE_GET_DATA_STRING.outData`, `_PARSEDDATA_FIND_CHILD.ref2`, `_PARSEDDATA_TRY_GET_HASH.outValue`, `_GET_HELD_ITEM_USES.outUses`, `_GET_INFO_FOR_ITEM_ON_ENTITY.ref1`, `_GET_LAST_AMOUNT_OF_DAMAGE_FROM_ENTITY.ref2`, `_GET_HOOKED_FISH_STATE.outState`, `_GET_AREA_DATA_INT.outValue`, `_GET_CURRENT_GAME_CONFIG_ID.outConfigId`, `_GET_CURRENT_GAME_MODE_HASH.outHash`, `_GET_CURRENT_GAME_MODE_VARIANT.outVariant`, `_GET_DEEPLINK_CONTEXT.outContext`, `_GET_DEEPLINK_CONTEXT.ref1`, `_GET_GARMENT_CATEGORY_AND_CONFLICTS.outCategory`, `_IS_OBJECT_GUID_CONDITION_MET_WITH_REASON.outReason`, `_TRACK_GET_NUM_ROUTES.outCount`, `_TRACK_GET_PRIORITY_OF_ROUTE.outPriority`, `_TRACK_GET_ROUTE_AT_INDEX.outRoute`, `_TRACK_GET_ROUTE_PRIORITY_AT_INDEX.outPriority`, `_TRY_GET_LOCATION_ENTRY_COUNT.outCount`, `_TRY_GET_LOCATION_NAME_HASH.outNameHash`, `_TRY_GET_SPAWN_POINT_FOR_GUID.ref2`, `_TRY_GET_SPAWN_POINT_FOR_GUID.ref4`, `_NETWORK_CAN_ACCESS_AREA.ref1`, `_NETWORK_IS_SIGNED_IN_FOR_ACCESS_AREA.ref1`, `_GET_CURRENT_LOCAL_PATH_NODE_TYPE.outType`, `_GET_JUNCTION_ID_CLOSEST_TO_COORDS.outJunctionId`, `_GET_VEHICLE_NODE_TYPE.outType`, `GET_GROUP_SIZE.p1`, `_GET_OWNING_THREAD_OF_PERSCHAR.ref1`, `_GET_PLAYER_IDEAL_AIM_TARGET_BONE.outBone`, `_TRY_GET_INSTANCE_ATTRIBUTE_HASH.outValue`, `_TRY_GET_INSTANCE_ATTRIBUTE_INT.outValue`, `_TRY_GET_LOCATION_ATTRIBUTE_HASH.outValue`, `_TRY_GET_LOCATION_ATTRIBUTE_INT.outValue`, `_TRY_GET_LOCATION_LINK_FROM_AT_INDEX.outLink`, `_TRY_GET_LOCATION_LINK_TO_AT_INDEX.outLink`, `_TRY_GET_LOCATION_TRAIT_AT_INDEX.outTrait`, `_TRY_GET_LOCATION_VALUE_AT_INDEX.outValue`, `_TRY_GET_LOCATION_VALUE_PAIR_FIRST.outValue`, `_TRY_GET_LOCATION_VALUE_PAIR_SECOND.outValue`, `_FIND_AMBIENT_SPAWN_GROUP_OF_VEHICLE.outSpawnGroup`, `_SAVEGAME_IS_RESTORE_PENDING.ref0`, `_SAVEGAME_IS_RESTORE_PENDING.ref1`, `_SYNC_GET_SCRIPT_INSTANCE_ID.outInstanceId`, `_TRY_BEGIN_SCRIPT_INSTANCE_FOR_GUID.ref1`, `_ASSISTED_MOVEMENT_GET_ROUTE_PROGRESS.ref0`, `_GET_ANIM_ITEM_MOTION_CLIP.ref1`, `_GET_ANIM_ITEM_MOTION_CLIP.ref2`, `IS_VEHICLE_WHEEL_DESTROYED.ref1`, `_FIND_VEHICLE_PART.outPart`, `_PICK_VEHICLE_MODEL_FROM_POPULATION_SET.ref2`.
- `BOOL*` (17): `_GET_TRANSPORT_ACCESS_FOR_SEAT.any2`, `_GET_TRANSPORT_ACCESS_FOR_SEAT.any3`, `_COLLECTABLE_CATEGORY_GET_DATA_BOOL.outData`, `_COLLECTABLE_GET_DATA_BOOL.outData`, `_PARSEDDATA_TRY_GET_BOOL.outValue`, `_GET_AREA_DATA_BOOL.outValue`, `_GET_DEEPLINK_ARG_BOOL.outValue`, `_GET_MESSAGE_THREAD_DATA.outData`, `_STRING_TO_TEXT_LABEL.ref1`, `_TRY_GET_LOCATION_ENTRIES.outEntries`, `_GET_OWNING_THREAD_OF_PERSCHAR.ref2`, `_TRY_GET_INSTANCE_ATTRIBUTE_BOOL.outValue`, `_TRY_GET_LOCATION_ATTRIBUTE_BOOL.outValue`, `_TRY_GET_LOCATION_TAG_FLAG.outFlag`, `_IS_ROUTE_VEHICLE_GOING_WRONG_WAY.any1`, `_IS_ROUTE_VEHICLE_GOING_WRONG_WAY.any2`, `_CAN_ENABLE_PED_WEAPON_GUID.ref2`.
- `Vector3*` (16): `_COLLECTABLE_CATEGORY_GET_DATA_VECTOR.outData`, `_COLLECTABLE_GET_DATA_VECTOR.outData`, `_GET_ENTITY_LOCAL_BOUNDING_BOX.outMin`, `_GET_ENTITY_LOCAL_BOUNDING_BOX.outMax`, `_GET_AREA_DATA_VECTOR.outValue`, `_GET_BOUNDING_BOX_OF_SCRIPT_AREA.outMin`, `_GET_BOUNDING_BOX_OF_SCRIPT_AREA.outMax`, `_GET_POCKET_POSITION_ON_POOL_TABLE.outCoords`, `_GET_RANDOM_POINT_NEAR_COORDS.outCoords`, `_TRY_GET_SPAWN_POINT_FOR_GUID.ref3`, `_GET_POINT_OF_ROUTE_IN_GPS_SLOT.any2`, `_GET_POINT_FOR_PED_ITEM_INTERACTION.outPoint`, `_TRY_GET_INSTANCE_ATTRIBUTE_VECTOR.outValue`, `_TRY_GET_LOCATION_ATTRIBUTE_VECTOR.outValue`, `_GET_POSITION_ALONG_ROUTE.outCoords`, `_GET_SCENARIO_OVERRIDE_ROTATION.outRotation`.
- `Entity*` (1): `IS_PED_EVASIVE_DIVING.evadingEntity`.

- **State setters' BOOL** (`b1` → `toggle`, 14): `_SET_ACTIVE_CONTENT_LOCATION`,
  `_SET_DISCOVERED_CONTENT_LOCATION`, `_SET_HIDDEN_CONTENT_LOCATION`, `_SET_INACTIVE_CONTENT_LOCATION`,
  `_SET_UNAVAILABLE_CONTENT_LOCATION`, `_SET_HELD_LOCATION_CATEGORY`,
  `_SET_ELEVATOR_INTERACTABLE_WHILE_DISABLED`, `_SET_ELEVATOR_USED_BY_SCRIPT`,
  `_SET_POOL_TABLE_CUE_ACTIVE`, `_SET_USE_DISPATCH_RESPONSE`, `_SET_WANTED_ACTION_INHIBITED_BY_SCRIPT`,
  `_SET_WANTED_ACTIVE_PURSUIT`, `_SET_WANTED_ALERT_SUPPRESSION_BLOCKED`,
  `_SET_WANTED_DISPATCH_RESPONSE_FLAG`. Each handler takes the cell as `setne dl` and hands it to
  the one worker as the state's new value (the wanted workers `and`/`or` it into the incident's
  flags; the content location workers branch on it to add or remove). Two-parameter setters whose
  BOOL is not the state (`_SET_CLOCK_TIME_FROM_DAY_FRACTION`, the multipliers, the targeting mode,
  `SET_ANIMAL_MOOD`) were left.

### Batch 26: batch 25's typed addresses checked access by access; aligned stores into struct addresses

Batch 25 typed 98 `Any*` cells from a sample read by hand. Each was checked again mechanically:
the cell is followed from the handler's load of it through register copies, stack spills and
reloads, offsets added to it (`lea`, `add`), the four argument registers and stack arguments of
every call, six calls deep, and every access through it is recorded with its width, its offset
from the address and the instruction. The type fits when every access lies inside the type's
bytes: `int*`/`BOOL*` 4, `Vector3*` and the entity types 16 (the table's vector is x, y, z as
three floats from offset 0; an entity is the 16-byte reference). A copy into memory other than the
stack, an indexed access, an indirect call or jump with the address live, or a call left at the
depth limit leaves the cell unproven.

- 96 fit: the 64 `int*` are one dword store at offset 0 (some written on two paths), the 16
  `BOOL*` one byte store at 0, the 15 `Vector3*` one 16-byte store at 0, and
  `IS_PED_EVASIVE_DIVING.evadingEntity` is cleared with one 16-byte store and filled by the copy of
  a 16-byte reference (four dwords) at 0 to 12.
- `_GET_RANDOM_POINT_NEAR_COORDS.outCoords` does not: the worker `+0x3C1BBF0` writes a 16-byte
  `vmovaps` at offset 8 and a float at 24 (28 bytes, nothing at 0); back to `Any*`.
- `_STRING_TO_TEXT_LABEL.ref1` does not: `+0x3E94F90` copies the script string `text` (the
  object's `+0x14` flag, characters at `+0x28`) into it with the length capped at the third cell
  minus one (`+0x5F407F0` the length, `+0x5F40560` the copy) and ends it with a NUL at that index.
  It is a character buffer of `bufferSize` bytes: `text:Any*, outText:Any*, bufferSize:int`.

Every pointer parameter of the table was then checked for an aligned 16-byte access (`vmovaps`,
`vmovdqa`) at an offset that is not a multiple of 16. The call layer's buffers start on a 16-byte
boundary, so such an access faults: the game expects a struct of the script heap whose first field
sits 8 bytes off that boundary (`TASK_FOLLOW_NAV_MESH_TO_COORD` checks its address against the
script heap's range and marks its card). These natives now carry `deny` (none can be called with
a buffer the framework makes):

| Native | Parameter | Aligned accesses (offset) |
|---|---|---|
| `ATTACH_ENTITY_TO_ENTITY_PHYSICALLY` | `p18` | reads at 24, 40, 56 (`+0x5DAB3EA`, `+0x5DAB60E`, `+0x5DAB626`) |
| `_REPORT_PED_CRIME_WITH_ID` | `any1` | 40 (`+0x3C1B9EB`) |
| `_CREATE_SCRIPT_AREA`, `_SET_SCRIPT_AREA_SHAPE` | `shape` | 8, 24, 88 (`+0x3C1C640`, `+0x1DDD8DD`, `+0x3C1C728`) |
| `GIVE_PLAYER_RAGDOLL_CONTROL` | `outData` | write at 24 (`+0x301448E`) |
| `REPORT_CRIME` | `ref0` | 24 (`+0x5BB2ED8`) |
| `TASK_FOLLOW_NAV_MESH_TO_COORD` | `args` | 8, 72 (`+0x56DD013`, `+0x56DD0DE`) |
| `_GET_RANDOM_POINT_NEAR_COORDS` | `outCoords` | write at 8 (`+0x3C1BDD2`) |

`_STRING_TO_TEXT_LABEL` is `deny` too: it writes as many bytes as the script's `bufferSize` asks
(up to the source's length, which a text argument puts at up to 4,096 bytes), past the call
layer's 512-byte buffer. No access of any other pointer parameter reached past 512 bytes at a
fixed offset.

### Batch 27: the follow walks past early returns; the other setters' BOOL

The access follow of batch 26 now goes on past a `ret` that has more of the function after it
(code reached by a jump) and keeps the address through the epilogue's `pop`s. Batch 25's 96
still fit. Two more natives fault on any buffer and carry `deny`: `_MAKE_PED_REPORT_CRIME` (the
same reader as `REPORT_CRIME`, `vmovaps` at 24, `+0x5BB2ED8`) and `_CONSTRAIN_ENTITY_TO_ENTITY`
(`+0x3C35CF0` reads a pointer from offset 0 of `any1` and dereferences it, then `vmovaps` at 24
and 40). `_GET_ENTITY_COLLIDING_ENTITY.ref1` is `outEntity:Entity*`: cleared with one 16-byte
store, filled by the reference copy `+0x2A6520` (four dwords, 0 to 12); its `ref2` gets an 8-byte
value of the collision record (`[[record +0x20] +0x60]`) and stays `Any*`.

The setters with a BOOL placeholder that batch 25 left (three or more parameters, and the
two-parameter ones it did not take) were read. Named where the BOOL is the state the setter
changes:

| Native | Now | Evidence |
|---|---|---|
| `_SET_MAP_LOCATION_FLAG_OF_COMPOUND` | `flagIndex:int, toggle:BOOL` | `+0x2AFA960`: bit `flagIndex` of the compound's bit set (`[+0x20 + (index >> 5) * 4]`) cleared with `btr`, then set when the BOOL is true |
| `_SET_LOCAL_PLAYER_STATE_FLAGS` | `flags:int, toggle:BOOL` | `+0x4512270`: the byte at `+0x27F8` gets `flags` or-ed in when true, and-ed out (`not`/`and`) when false |
| `_SET_SUPPRESSED_ESTATE_FLAGS` | `flags:int, toggle:BOOL` | `+0x2B23B80`: `flags & 3` or-ed into the global word when true, `andn` out when false |
| `_SET_SAVED_BITS_OF_COMPOUND` | `toggle:BOOL` | `+0x2AFB280`: the compound's `+0x60` becomes `-toggle` (all bits set or none) |
| `_SET_ALLOW_WEAPON_FOR_PED` | `toggle:BOOL` | `+0x4AA4200`: true removes `weaponHash` from the ped's hash set at `+0x1458`, false inserts it |
| `ALLOW_MOTION_BLUR_DECAY` | `toggle:BOOL` | `+0x3CEAFE0`: bit 2 of the camera's byte `+0x29C` set to it |
| `SET_OBJECT_SPEED_BOOST_AMOUNT` | `toggle:BOOL` | `+0x4118960` → `+0x12B3C60` with flag index 11: true makes the object's extension if needed and sets the flag, false clears it |

Read and left (the BOOL modifies the change; what it does is not shown): `SET_CAM_COORD` (bit 2 of
the camera's `+0xC4` after the move), `SET_CAM_ROT` (bit 3 of the same byte),
`SET_ENTITY_ROTATION` and `_SET_ENTITY_ROTATION_PARALLEL_TO_LINE` (the fifth argument of the
entity's matrix setter, vtable `+0x170`), `SET_CLOCK_TIME` (chooses between two paths of
`+0x3CDE5E0`), `_SET_TENSION_OVERRIDE` (byte `+0x180` beside the clamped tension at `+0x17C`),
`_SET_ELEVATOR_FLOOR_OVERRIDE` (byte `+0xA8` beside the floor at `+0xA4`), `_SET_WANTED_AREA_RADIUS`
and `_SET_WANTED_ESCAPE_TIME` (a branch after the incident lookup), `_SET_TIME_OF_LAST_ARREST_OR_DEATH`
(picks which of two globals gets the time; which one is which is not shown),
`SET_VEHICLE_LIGHT_MULTIPLIER` (bit 1 of the vehicle's byte `+0x63`), `_SET_PAUSEMAP_COORDS_WITH_RADIUS`
(byte `+0x485` of the map state), `_SET_MODEL_EXTENSION_HASH` (a branch in `+0x1CB3070`); and the
two-parameter setters batch 25 left. Not followed far enough to say:
`_SET_ENTITY_INTERACTION_VARIANT`, `SET_BLIP_SPRITE`, `_SET_ENTITY_BINK_MOVIE_AUDIO`, `_SET_ENTITY_THREAT_TIER`,
`_SET_VOLUME_RENDER_SETTINGS`, `SET_PED_AS_GROUP_LEADER`, `SET_PED_CAPSULE`,
`SET_PED_DEFENSIVE_AREA_DIRECTION`, `_SET_EFFECT_LEVEL_FOR_PED`, `_SET_PED_MODE_TYPE`,
`_SET_ACTIVE_PERSCHAR_OUTFIT_HASH`, `SET_PLAYER_MODEL`, `SET_ANIM_RATE`,
`_SET_DESIRED_ITEM_INTERACTION_MODE`, `SET_PICKUP_ROPE_LENGTH_FOR_CARGOBOB`,
`SET_PLANE_TURBULENCE_MULTIPLIER`, `SET_VEHICLE_FORWARD_SPEED`, `_SET_FORCED_FACING_ANGLE`,
`_SET_VOLUME_OWNER_PED`.

`Any*` cells whose only access is one 8-byte store at offset 0 (`anyptr_scan.py`) stay `Any*`:
the call layer has no 64-bit pointee, and `Any*` with a cell count gives the whole word back.
Among them `_PARSEDDATA_TRY_GET_INT64.outValue`, the `..._GET_DATA_ANY` outs,
`_GET_PLAYER_PERSCHAR_INCLUDED_KIT.ref1`-`ref3` and `_IS_PERSCHAR_TIMESTAMP_VALID.ref1`/`ref2`
(64-bit values from `+0x27C8B10` / `+0x27C8A10`, and a 32-bit time minus one of them), and
`_GET_NORMALIZED_SCREEN_SIZE_OF_ENTITY.outSize` (two floats in one `vmovsd`). The others of that
list are script arrays: the count word at 0, the items after it.

LAW: the wanted-incident lookup `+0x52FB8A0` (incident id in `ecx`, a BOOL in `dl`) checks the
id against the incident pool and, when the BOOL is false, returns nothing for an incident whose
state check says so (the incident's virtual `+0x80`; its default tests bit 1 of `+0xB244`). With
the BOOL true the incident is returned whatever that check says. Eight natives hand their third
cell to it unchanged (`setne` into the worker's argument, then `mov edx` before the call), so it
is `anyIncidentState` in all of them: `IS_LAW_INCIDENT_ACTIVE`, `_GET_CRIME_DISPATCH_TYPE_FOR_PLAYER`
(`+0x3EB2E10`), `_GET_WANTED_INCIDENT_FOR_PED` (`+0x20A16F0`), `_IS_WANTED_BY_FACTION`
(`+0x3E9F8F0`), `_IS_WANTED_BY_FACTION_TYPE` (`+0x3E9F920`), and through `+0x135A840`
`_GET_LAW_PED_THAT_LAST_SAW_PED`, `_GET_TIME_SINCE_LAST_SEEN_BY_LAW` and
`_HAS_PLAYER_BEEN_FOUND_BY_LAW_ACTIVE_SEARCH`. What the state bit means (an incident that has
ended, or one not yet active) is not shown, so the name says only what the BOOL does.

### Batch 28: scenario point handles, the incident state switch everywhere, crime filters

**Scenario points.** The 24 rows whose handler reads only the first of an entity parameter's two
cells are all scenario point natives: each hands that 8-byte cell to the scenario map
(`+0x74A300`, checked in every one of the 24, at most three calls deep) and reads its next
parameter from cell 2, so the handle is the 16-byte value the producers write
(`FIND_SCENARIO_OF_TYPE_HASH` stores 16 bytes from `+0x4486D90`) and its second half is unused by
design. The 18 that still called it `entity` now say `scenarioPoint` (`DOES_SCENARIO_POINT_EXIST`,
`IS_PED_USING_THIS_SCENARIO`, `TASK_USE_SCENARIO_POINT`, `GET_PROP_FOR_SCENARIO_POINT`, the
`_GET_SCENARIO_*`, `_IS_SCENARIO_*` and `_SET_SCENARIO_POINT_*` natives). The BOOL of
`_GET_SCENARIO_POINT_COORDS` and `_GET_SCENARIO_POINT_HEADING` is `worldSpace`: when true the
point's stored position (`+0x0`) or heading (`+0xC`) is carried through the matrix of the entity
the point is attached to (`+0x4F92180` finds it from `+0x1C`/`+0x20`; `+0x4F92060` multiplies by
the matrix rows at `+0x40`..`+0x70`, `+0x75E560` adds the matrix's yaw); when false the stored
value comes back as it is. `GET_PROP_FOR_SCENARIO_POINT.any1` is compared whole with
`[[pool entry +0x20] +0x60]` of the props near the point (`+0x1DC3540`); what that field is was not
shown, so it stays `Any`.

**The incident state switch.** Batch 27's lookup (`+0x52FB8A0`) is one of two ways to the
incident pool; the other, `+0x1397390`, searches the same pool (`+0xA02CEB8`) by the incident id
at `+0x2C2C`. Natives that use it call the incident's virtual `+0x88` when their BOOL is false
and act as if there were no incident when it says so; the incident class's only vtable has
`+0x88` = `+0x5478BC0`, which calls `+0x80` (by default bit 1 of `+0xB244`, the check of batch 27).
With the BOOL true the check is skipped. So the BOOL is `anyIncidentState` in eleven more:
`_ARE_LAW_AWARE_OF_INCIDENT_SUSPECT`, `_ESCALATE_INCIDENT_RESPONSE`,
`_GET_WANTED_LAW_INCIDENT_OWNER_THREAD`, `_GET_WANTED_LAW_INCIDENT_POSITION`,
`_GET_WANTED_LAW_INCIDENT_RADIUS_FLAG`, `_GET_RESPONSE_POSITION_OF_INCIDENT`,
`_GET_WANTED_INCIDENT_INFO`, `IS_INCIDENT_VALID`, `_RESET_WANTED_ESCAPE_TIME` (its first cell
goes to the same search: `incidentId`), and `_SET_WANTED_AREA_RADIUS` and
`_SET_WANTED_ESCAPE_TIME`, which batch 27 left as "a branch after the incident lookup".

Also in LAW:

| Native | Now | Evidence |
|---|---|---|
| `_GET_RESPONSE_POSITION_OF_INCIDENT` | `outCoords:Vector3*` | one `vmovaps` store of 16 bytes at offset 0 (`+0x3EAFDC5`, the dispatch record's `+0x7F0`); `verify_outs.py`: extent 16 |
| `_HAS_LAW_WANTED_INCIDENT_LOCATION`, `_REMOVE_INCIDENT_LOCATION` | `locationId:int` | matched against `+0x108` of each of the incident's location records (`+0x2F42A50`, `+0x2F42870`; stride `0x110`, count `+0x174`); 0 matches none |
| `_ABSOLVE_PED_CRIMES`, `_GET_PED_CRIMES_FOR_FACTION` | `filterPed:Entity` | the second entity is turned into a ped (`+0x526E340`) and, when there is one, only the first entity's crime entries kept under that ped are used (`+0x2AF0420`, `+0x5DAA150`); with none, all entries |
| `_GET_WANTED_INCIDENT_INFO` | `outInfo:Any` (type unchanged) | the cell is the address of a script struct: `+0x20A1600` writes it from offset 8 on, with `vmovaps` at its offsets 0x18 and 0x28 and fields up to 0x6D. Those stores need the struct's 16-byte fields at 8 mod 16, the case batch 26 refused; the type is left for the call-layer work, only the name says what it is |

Read and left: the other `entity, iN, entity2` LAW rows (`_ABSOLVE_PED_RECOGNITION`,
`_GET_PED_CRIMES_AT_POSITION_BY_FACTION_TYPE`, `_GET_PED_CRIMES_BY_FACTION_TYPE`,
`_HAS_ENTITY_CRIMES_FOR_FACTION_TYPE`, `_SET_RECOGNITION_FOR_PED`, `_SET_FACTION_STANDING_FOR_ENTITY`)
each have their own worker; two of them return early without the second ped
(`+0x2082660`, `+0x1DCCDE0`), so it is not a filter there and the name waits for their workers.
`SET_PLANE_TURBULENCE_MULTIPLIER.b2` also writes the multiplier to a second component (`+0x5057780`,
`+0x334`) whose kind is not shown.

### Batch 29: the law record's ped map, faction keys and the crime filters

The first entity's law record is reached the same way in all of these: its relationship group
(`+0x9C`, the value `_SET_ENTITY_FACTION` and `SET_PED_RELATIONSHIP_GROUP_DEFAULT_HASH` reach
through `+0xC7FF90`) gives a record whose map (`+0xDDC560`) is keyed by ped (pool index, `0x1FFFF`
= none; `+0x2AEFC80` / `+0x573C0E0`). Each ped's entry holds a second map keyed by a dword. That
key is a faction: `_CLEAR_PED_CRIMES_FOR_FACTION` (`+0x2AF4E00` → `+0x2AEFCC0`) looks its
`faction` up there, and also hands it to the faction table (`+0xC5F790`) to repeat the lookup for
each of that faction's child factions (`+0x40`, count `+0x48`).

Batch 28 said that two of the workers return early without the second ped; read again, none
does: when the second entity is not a ped, every worker takes a second path that walks every ped
entry of the map instead of one. So the second entity is a filter in all of them:

| Native | Now | Evidence |
|---|---|---|
| `_ABSOLVE_PED_RECOGNITION` | `faction:int, filterPed:Entity` | `+0x3C395B0` → `+0x2AF5650`: the ped's entry (or each entry, `+0x2AF5776`) has its inner map searched for `faction`; the items found go to `+0x5AB5180` |
| `_SET_RECOGNITION_FOR_PED` | `faction:int, filterPed:Entity` | `+0x3C1B600` → `+0x2AF52B0`: the same two paths (`+0x2AF53EF` walks every entry) |
| `_ABSOLVE_PED_CRIMES` | `factionType:int` | `+0x2AF4EE0` → `+0x2AF0420`: each inner key is passed with the cell to `+0x2EB220`, which compares the faction record's first dword with it; `+0x2EB220` is the test `_GET_PED_CRIMES_BY_FACTION_TYPE`, `_GET_PED_CRIMES_AT_POSITION_BY_FACTION_TYPE` and `_IS_WANTED_BY_FACTION_TYPE` use for their `factionType` |
| `_GET_PED_CRIMES_BY_FACTION_TYPE` | `filterPed:Entity` | `+0x1DCCDE0`: not a ped → `+0x1DCD05F`, which walks every ped entry |
| `_GET_PED_CRIMES_AT_POSITION_BY_FACTION_TYPE` | `filterPed:Entity` | `+0x2082660`: not a ped → `+0x2082999`, the same walk |
| `_HAS_ENTITY_CRIMES_FOR_FACTION_TYPE` | `filterPed:Entity` | `+0xD36890` passes the ped's index or `0x1FFFF`; `+0x51AC800` → `+0x51AC8E0` walks every entry when there is no ped |
| `_SET_FACTION_STANDING_FOR_ENTITY` | `otherPed:Entity`, `durationMinutes:float` | `+0x3C250A0`: returns at once unless the second entity is a ped (`+0x37C0820`); it is stored beside the first in the standing record (`+0x1C`, the first at `+0x18`, `faction` at `+0x20`, `i3` at `+0x24`). The float is `-1.0` for none, otherwise multiplied by 60000 and divided by the clock's milliseconds per game minute (`+0x10344A0`), stored at `+0x38` |

Read and left: `_HAS_ENTITY_CRIMES_FOR_FACTION_TYPE.b3` (true hands the entity's position to each
entry's test `+0x51ACAA0`, false a zero vector; what the test does with it was not followed), the
BOOLs of `_SET_RECOGNITION_FOR_PED` and `_SET_FACTION_STANDING_FOR_ENTITY` (bytes `+0x3D`..`+0x3F`
of the record), `_SET_FACTION_STANDING_FOR_ENTITY.i3`, `_GIVE_FACTION_NOTORIETY.i1` (queued into
an event beside the faction, `+0x332E580`, read later), `_SET_PED_TIMED_LAW_EXEMPTION.i1` (0 is
replaced by an id the game takes from the ped, `+0xB43950` → `+0x40B12E0`). The setters batch 27
could not follow were traced again with `booltrace.py`; the BOOLs of `SET_VEHICLE_FORWARD_SPEED`
(`+0x1E38C0`: picks a 0 or a constant passed to `+0x1E4C00`, and skips a later check) and
`SET_BLIP_SPRITE` (byte `+0x14` of the blip's sprite record, `+0xC1BA00`) still show no meaning.

### Batch 30: the cell follow across branches and spills; faction defaults; elevators

Batch 22's follow read each function in a straight line: a value that a branch jumped around was
lost where the branches joined, and so was one parked in a stack slot and read back. The common
shape `test edx, edx; jne L; mov edx, <default>; L:` (zero means "the ped's own") hid the cell
from everything after it. The follow now carries the registers it holds along every forward jump
inside a function and joins them at the target, clears them after a `ret` or an unconditional
jump, keeps a cell stored to `[rsp+d]` and reloaded from there, and records the address of such
a slot handed to a call (a cell passed by reference). Batch 22's rule then gave 45 parameters
(a place reached by at most sixteen natives, all named parameters there agreeing), and two more
from shared first workers:

| Native | Now | Shared place |
|---|---|---|
| `_GET_LAW_ALERT_VEHICLE`, `_GET_CRIME_DISPATCH_TYPE_FOR_PLAYER`, `_CREATE_LAW_DISPATCH_RESPONSE_FOR_COORDS`, `_GET_RECOGNITION_VALUE_FOR_PED_KIT` | `faction` | the per-faction law slot `+0x81740(record, faction)` (faction table `+0xC5F790`, index `+0x74`, stride `0x1E0` at `+0x56F0`); `0` is replaced by the record's own faction (`+0xCC00`) |
| `_ENABLE_VEHICLE_PART_BREAKING`, `_DISABLE_VEHICLE_PART_BREAKING` | `part` | `_FIND_VEHICLE_PART`'s part lookup `+0x14498F0` |
| `_TASK_PED_REMOVE_HELMET`, `_REQUEST_OUTFIT_FOR_PED_FROM_KIT` | `kit:Hash` | the kit lookups `_DOES_KIT_EXIST` and `_REQUEST_OUTFIT_FOR_BODY_TYPE_FROM_KIT` use (`+0x1A67880`, `+0x3E479C0`) |
| `_EQUIP_VEHICLE_SETUP_FORCED`, `_CLEANUP_BAKED_VEHICLE_SETUP` | `presetHash:Hash` | `_EQUIP_VEHICLE_SETUP_IF_VALID`'s preset lookup `+0x32E87B0` |
| `_DOES_OUTFIT_EXIST` | `bodyType` | `_REQUEST_OUTFIT_HASH_FOR_BODY_TYPE`'s `+0x3E479C0` |
| `TASK_COWER` | `emotionalPreset:Hash` | compared where `_HAS_PED_EMOTIONAL_PRESET_LOADED`'s preset is (`+0x19E6220`) |
| `_CLEAR_PLAYER_CHARACTER_STATE_REQUEST_FOR_ALL` | `flags` | `_CLEAR_PLAYER_CHARACTER_STATE_REQUEST`'s `+0x1171280` |
| `DRAW_SPRITE_ARX_WITH_UV` | `textureDict`, `height`, `rotation`, `r`, `g`, `b`, `a` | `_DRAW_SPRITE_WITH_UV`'s and `DRAW_BINK_MOVIE`'s draw call `+0x3C34710`, same stack slots |
| `CREATE_PICKUP_ROTATE` | `modelHash:Hash64` | `CREATE_PICKUP`'s model key slot of `+0x3341CA0` |
| `_CREATE_PED_OUTFIT` | `modelKey:Hash64` | `VI_CREATE_PED_ASYNC`'s model lookup `+0x115B2F0` |
| `TASK_GO_TO_COORD_ANY_MEANS` | `maxRangeToShootTargets` | stored at `+0x1A0` of the task by `+0xE048C0`, as the `_EXTRA_PARAMS` natives' |
| `_ITEMDATABASE_GET_FITS_SLOT_INFO` | `key:Hash` | `_ITEMDATABASE_GET_HAS_SLOT_INFO`'s `+0x138C5C0` |
| `_DECREASE_PERSCHAR_DIRT_LEVELS` | `perschar` | the perschar lookup `+0x27C2F60` of the other dirt natives |
| `_CREATE_LOCALIZED_TEXT_WITH_ARGS`, `_CREATE_LOCALIZED_TEXT` | `textBlock`, `text` | the text block lookup `+0x3758D90` (`DOES_TEXT_BLOCK_EXIST`) and `UI_PROMPT_SET_TEXT`'s text; the plain native shares the first worker `+0x3758B00` |
| `TASK_START_SCENARIO_AT_POSITION` | `conditionalAnim:Hash` | `TASK_USE_SCENARIO_POINT`'s `+0x1C87010` |
| `_CREATE_PED_VARIANT`, `_CREATE_PED_POPULATION_SET`, `_CREATE_PED_WITH_FLAGS` | `taskTypeToken` | the token slot of the ped creation `+0x115B2F0` / `+0x4BEC380` (`_FORCE_SPAWN_PERSCHAR_ASYNC`) |
| `GET_VEHICLE_ACCELERATION` | `joint` | below 3, handed to the articulated joint reader `+0x682120` as `_SET_VEHICLE_ARTICULATED_JOINT_ANGLE`'s joint |
| `_STUFF_ROBBERY_ITEM_FROM_OBJECT` | `siteHash:Hash` | the robbery site lookup `+0x17AC7D0` |
| `_QUEUE_BINK_MOVIE_DISPLAY_MEDIA` | `movieHash` | `_SET_BINK_MOVIE_FROM_HASH`'s `+0x3A15F00` |
| `_SET_USE_NULL_CONV_PED_FOR_VOICE` | `nameHash:Hash` | the null conversation ped's `+0x2AA6C00` (`SET_ENTITY_FOR_NULL_CONV_PED`) |
| `_GET_KIT_PROPERTY_VALUES`, `_GET_IDENTIFIERS_OF_KIT_ATTRIBUTE` | `tag` | `_REMOVE_OUTFIT_COLLECTION_ITEMS_WITH_TAG`'s tag compare `+0x6A9C0` |
| `TASK_ANIMAL_UNALERTED` | `volume` | the volume lookup `+0x15A98F0` of the volume natives |

Not taken: `_REQUEST_SCRIPT_TAG_ENTRY.i1` (would be a second `tag` beside the one the row has),
`_REMOVE_AMBIENT_PEDS_IN_VOLUME.i5` (a second `volume`), `_INVENTORY_CREATE_ITEM_COLLECTION_BY_SLOT.i1`,
`INVENTORY_GET_GUID_FROM_ITEMID.p2`, `_CREATE_COMBAT_GROUP.any0`, `_EVENTS_UI_NOTIFY_FIELD_CHANGED_BY_HASH.any1`
and `_REGISTER_SCRIPT_ENTITY_EVENT_HANDLER.any1` (the types disagree, or the names do).

Read by hand:

| Native | Now | Evidence |
|---|---|---|
| `_CLEAR_PED_LAW_JURISDICTION` | `faction` | `+0x3EB86D0`: `0` becomes the record's `+0xCC00`; `+0x2DC4890` hands it to `+0x81740` and `+0x1BA2A00` → `+0xE6B1C0` (the faction table's `+0x74`) |
| `_ARE_ANY_LAW_PEDS_INVESTIGATING` | `toggle` | `+0x3E94EE0`: bit 23 of the ped's law record word `+0x10` set to the BOOL (the native returns nothing: a setter despite its name) |
| `SET_PED_AS_GROUP_LEADER` | `replaceLeader` | `+0x59283F0`: when false and the group already has a leader (`[group +0xE80]` resolves, `+0x4F3A220`), nothing changes; when true the ped is made leader (`+0x1817330`, which compares it with the leader at that field) |
| `_INSTRUCT_ELEVATOR_TO_GO_TO_FLOOR`, `_TO_HOLD`, `_TO_OPEN_DOORS`, `_TO_CLOSE_DOORS` | `floor`, `callFirst`, `callFloor` | all four hand `+0x2C11320` the elevator, the address of their second cell (the floor of the instruction, read as `[rdx]`), an instruction kind (3, 2, 0, 1), the BOOL and the last int. With the BOOL true it first calls the elevator through `+0x2C0FFC0`, the call `_CALL_ELEVATOR_TO_FLOOR` makes, to the last int (a negative one picks the floor nearest a position, `+0x4F8C5C0`); false skips that |

Read and left: `_SET_ENTITY_THREAT_TIER.p2` (the tier is written to `+0x84` only when it is
true: `+0x50A060`), `SET_PED_CAPSULE.b2` (bit 5 of `+0xB79` beside the value at `+0x900`),
`_SET_EFFECT_LEVEL_FOR_PED.b2` (or-ed into a flag word with `0xC`, `+0x123A7A0`),
`_SET_PED_MODE_TYPE.b2` (handed on to `+0xA00F00`), `_IS_GUARD_PED_INVESTIGATING.b1` (also counts a
component flag `+0x2C` bit 3), `_APPLY_APPEARANCE_HEAT.i0`/`i1`/`b2` (a small table keyed by `i1`,
`+0x2637350`, sent on as an event), `_SET_PED_TIMED_LAW_EXEMPTION.i1` (`0` becomes the id of the
area around the ped, `+0xB43950` → `+0x40B12E0`, which walks a parent chain of hashed records;
what the area is was not shown), `_GET_JURISDICTION_ENTRY_COUNT` (its first cell is a key of the
hashed record store `+0x4F1F810`, its second at most 2).

### Batch 31: float and BOOL cells in the follow

The follow of batches 22 and 30 started from the handler's calls as the first analysis had
recorded them, which named only the general registers: a float handed on in `xmm1`..`xmm3` and a
BOOL made by `cmp [cell], 0; setne r8b` inside a worker were never followed. The follow now also
reads the handler itself (every load of an argument cell, float loads included, and the `setne`
after a test of a cell), carries `xmm0`..`xmm3` as argument registers and float register copies
(`vmovaps`, `vmovss`), records float compares (`vcomiss`) as compares, and turns a `test`/`cmp`
of a followed register followed by `setne`/`sete` into the BOOL it makes. The same rule as
batch 22 (a place reached by at most sixteen natives, every named parameter there agreeing, past
the first function or in a first function two natives share) gave:

| Native | Now | Shared place |
|---|---|---|
| `_TASK_VEHICLE_DRIVE_TO_COORD_2` | `speed` | `TASK_VEHICLE_DRIVE_TO_COORD`'s task builder `+0x44DA850`, `xmm3` |
| `_TASK_VEHICLE_SEARCH_AREA`, `_TASK_VEHICLE_SEARCH_SCRIPT_AREA`, `_TASK_VEHICLE_SAIL_WANDER`, `_TASK_VEHICLE_SAIL_TO_COORD`, `_TASK_VEHICLE_SAIL_AROUND` | `speed` | `_TASK_VEHICLE_CRUISE`'s `+0x53E5F00`, `xmm1` |
| `_TASK_VEHICLE_GO_TO_LOCATION` | `speed` | `TASK_VEHICLE_DRIVE_TO_DESTINATION`'s `+0x5C3A5D0`, `xmm3` |
| `_BRING_VEHICLE_TO_HALT_FOR_PED` | `distance` | `BRING_VEHICLE_TO_HALT`'s `+0x2E15380` (stored at `+0x38`) |
| `_TASK_WANDER_WITH_SPEED`, `_TASK_WANDER_WITH_FLAGS` | `heading` | `TASK_WANDER_STANDARD`'s `+0x18B5BC0`, `xmm2` |
| `_EVALUATE_EASING_CURVE_LERP` | `time` | `_EVALUATE_EASING_CURVE`'s `+0x5210E10` |
| `_GET_WEATHER_FORECAST` | `hours` | `_GET_RAINFALL_FORECAST_IN_HOURS`'s `+0x1581280` |
| `_SET_WEATHER_OVERRIDE_OVERTIME_PERSIST` | `transitionTime` | `SET_WEATHER_TYPE`'s `+0x2370EB0`, `xmm1` |
| `_ADD_PREFETCH_FRUSTUM_TIMED`, `_ADD_PREFETCH_FRUSTUM`, `_UPDATE_SCRIPTED_PREFETCH_FRUSTUM` | `radius` | `NEW_LOAD_SCENE_START`'s `+0x51D15D0` (stored at `+0x6D4`, `+0x6E4`) |
| `CREATE_SCENARIO_POINT_HASH_ATTACHED_TO_ENTITY`, `CREATE_SCENARIO_POINT_HASH` | `radius` | `_SET_SCENARIO_POINT_RADIUS`'s store `+0x33E6310` (`+0x4`); the plain native shares the attached one's builder `+0x4487380` |
| `STOP_ENTITY_ANIM` | `blendDelta` | `STOP_ANIM_TASK`'s `+0xE28390` (stored at `+0xA98`) |
| `DRAW_SPRITE_ARX_WITH_UV`, `_DRAW_SPRITE_WITH_UV`, `_DRAW_SCRIPT_SPRITE_WITH_UV` | `x`, `y`, `width` | `DRAW_BINK_MOVIE`'s draw call `+0x3C34710`, `xmm1`..`xmm3` |
| `_SET_ENTITY_COORDS_AND_HEADING_NO_OFFSET` | `xAxis` | `SET_ENTITY_COORDS_NO_OFFSET`'s `+0x1B74440`, `r8` (the next BOOL does not reach a named one) |
| `_STOP_RENDERING_SCRIPT_CAMS_USING_BLEND` | `render` | `STOP_RENDERING_SCRIPT_CAMS_USING_CATCH_UP`'s `+0x3CDBFD0`, `rcx` |
| `HAS_BULLET_IMPACTED_ENTITY`, `_GET_EVASION_STATE_FOR_PED` | `anyIncidentState` | the incident lookups `+0x52FB8A0` / `+0x135A840` of batches 27 and 28 |
| `_SET_CUSTOM_LAW_DISPATCH_RESPONSE` | `faction` | the faction law slot `+0x81740` (batch 30) |
| `_GET_RENDERTARGET_HASH_OF_ENTITY`, `_UPDATE_RENDER_TARGET_ON_ENTITY`, `_UPDATE_BINK_MOVIE_ON_MODEL` | `renderTargetIndex` | `_GET_RENDERTARGET_HASH_OF_MODEL`'s `index` at `+0x260DDB0`, `r8` |
| `_SET_CONVERSATION_SINGLE_LINE` | `mode` | `_SET_AI_PED_TASK_MODE`'s store `+0x2AA4240` (`+0x1C8`) |

Not taken: `APPLY_PED_BLOOD_DAMAGE_BY_ZONE.p1` (reaches the hair wetness setter `+0x6CF720`, but
a blood native whose first float is a wetness is not shown by one shared call),
`SET_ANIM_FILTER.i1` (the projectile range lookup `+0xF6200`, likely a general map),
`_ROPE_GET_ENTITY_ROPES.i1`, `_GET_MESSAGE_FOR_CHARACTER.i0`, and the rows batch 30 left. A first
run joined a `sete` to a test of an earlier register (`_CALL_ELEVATOR_TO_FLOOR.b2` matched the
elevator instructions' `callFloor`); the test is now forgotten at the next compare, and that
match went away.

**Places many natives reach.** The rule above leaves out places more than sixteen natives reach
(a general function could be one). Where such a place is a lookup of one kind and the named
parameters reaching it nearly all share one name, the placeholders that reach it took that name
too (read per place; at least three quarters of the named parameters agreeing, base types equal):

| Place | Name | Natives |
|---|---|---|
| `+0xB44D50`, `rdx`: the inventory manager's map by id (lock at `+0x7800`, hashed key); 43 of 47 named `inventoryId` | `inventoryId` | `_WEAPON_GET_OBJECT_FROM_INVENTORY_ITEM`, `_GET_MODIFIER_KEYS_OF_WEAPON`, `_INVENTORY_FIND_GUID_FROM_ITEMID`, `_INVENTORY_GET_ALL_KIT_INFO`, `_INVENTORY_GET_FULL_INVENTORY_ITEM_DATA`, `_INVENTORY_GET_INVENTORY_ITEM_CATEGORY`, `_INVENTORY_IS_ITEM_KIT_ENTRY_AT_INDEX`, `_INVENTORY_SET_TRANSACTION_INFO`, `_INVENTORY_TRY_GET_ITEMS_BY_PATHSET`(`_DEEP`), `_RESET_LONGARM_CARRY_LIMIT`, `_SET_LONGARM_CARRY_LIMIT`, `_SET_ITEM_FOR_ENTITY`, `_ITEMDATABASE_DOES_PRICE_MODIFIER_APPLY`, `_TASK_VEHICLE_TRANSFER_INVENTORY_ITEM`, `_SET_INTERACTION_ITEM_FOR_PED`, `_CAN_WEAPON_GUID_ACCEPT_COMPONENT`, `_GET_MAX_AMMO_IN_CLIP_BY_GUID`, `_GET_WEAPON_CATEGORY_FROM_GUID`, `_GET_WEAPON_GUID_EQUIPPED_IN_INVENTORY` |
| `+0x4B0330`, `rcx`: the player lookup (195 named `player`) | `player` | `_SET_ALLOW_PLAYER_MODE_BIT_2`/`_3`/`_4`, `_SET_ALLOW_PLAYER_MODE_FLAG_1`, `_SET_PLAYER_GREET_DISABLED_FOR_PED`, `_IS_PLAYER_AIMING_AT_PED` |
| `+0x9C7A60`, `xmm1`: clamps a float to the move range and sorts it into the gait bands (named `moveBlendRatio` and close names) | `moveBlendRatio` | `TASK_FLYING_CIRCLE`, `TASK_FOLLOW_ENTITY_WHILE_AIMING_AT_ENTITY`, `TASK_PLACE_CARRIED_ENTITY_ON_MOUNT`, `TASK_SHARK_CIRCLE_COORD`, `_TASK_SHARK_CIRCLE_PED`, `_STUFF_ROBBERY_ITEM_FOR_PED` |
| `+0xDC57F0`, `rdx` (11 of 12 `binkMovie`) | `binkMovie` | `_UPDATE_BINK_MOVIE_ON_MODEL`, `_UPDATE_BINK_MOVIE_ON_MAP_ENTITY` |
| `+0x2772490`, `rcx` (27 of 28 `collection`) | `collection` | `_SET_DIRT_PRESET_ON_OUTFIT_COLLECTION` |
| `+0x1663B90`, `r8` (`fileHandle`) | `fileHandle` | the eight `_PARSEDDATA_TRY_GET_*` and `_PARSEDDATA_FIND_CHILD` |
| `+0x4EBB720` (`SET_CLOCK_TIME`'s setter) | `hour`, `minute`, `second` | `_SET_ENCODED_DATE_TIME` (its date cells were named in batch 22) |
| `+0x1397390`, `rcx`: the incident search of batch 28 | `incidentId` | `_SET_MISSION_DISPATCH_ENABLED` |
| `+0x2F04FE0`, `rcx` (16 of 19 `location`) | `location` | `_GET_BLIP_NAME_FOR_LOCATION_SLOT`, `_DOOR_SYSTEM_IS_LOCATION_OF_TYPE` |
| `+0x65FB0`, `rcx` | `bodyType` | `_GET_EXPANDED_KIT_HASHES` |
| `+0x14A2270`, `rcx` (the task token slot) | `taskTypeToken` | `_REGISTER_REPLICATED_OBJECT_ASYNC` |
| `+0x1B36C20`, `rcx` (14 of 18 `storyCharacter`, `Hash`) | `storyCharacter:Hash` | `_CLEAR_PLAYER_CHARACTER_STATE_REQUEST`, `_CLEAR_PLAYER_CHARACTER_STATE_REQUEST_SLOT` |
| `+0x4FCD1C0`, `rcx` (26 of 34 `perschar`) | `perschar` | `_GET_STANDARD_NAME_HASH_FOR_PED_MODEL`, `_GET_CONSTRUCTED_DISCOVERED_CHARACTER_NAME` |
| `+0x5B4DBC0`, fourth stack argument (the flee task builder) | `fleeType` | `TASK_FLEE_COORD_VIA`, `TASK_FLEE_PED_VIA`, `_TASK_FLEE_PED_VIA_ADVANCED` |

Not taken there: `_INVENTORY_TRANSFER_ITEM` (both of its first cells reach the inventory map:
which one is the source is not shown), `_GET_ITEM_ROLE_MAX_LEVEL_COUNT.i0` (the row already has an
`inventoryId`), the data item natives (`+0x1A3430`, one of them `_CREATE_PED_VARIANT`),
`_CLEAR_SCRIPT_TASK.i1`, `HAS_VEHICLE_GOT_PROJECTILE_ATTACHED.p3`,
`_TASK_GO_TO_ENTITY_AND_AIM_AT_HATED_ENTITIES_NEAR_COORD.f3` (three or four votes).

### Batch 32: the area store, defensive areas, rows read by hand

**The area store.** `+0x4F1F810` is one hashed store (a 32-bit key, mixed with the MurmurHash3
finaliser, open addressing in a table of 16-byte slots) whose records carry a list of typed parts:
`+0x4F93D60(record +0x24, record +0x28, kind)` returns the part of one kind. Every native that
reaches it hands it the key of a script area, whatever the row called the key (`area`,
`scriptArea`, `areaId`, `volume`, `robberySite`); what differs between them is the part they then
ask for: `0x67` the jurisdiction (`_GET_JURISDICTION_ENTRY`, `_GET_COP_POPULATION_SET_FOR_JURISDICTION`),
`0x6A` the entries (`_PICK_*_SCRIPT_AREA_ENTRY`), `0x71` the mission outcome
(`_GET_CURRENT_MISSION_AREA_INFO`, `_SET_OUTCOME_COOLDOWN_FOR_AREA`), `0x93` spawn points, `0x95`
the robbery site, `0x9B` the data values (`_GET_AREA_DATA_*`), `0x37` the content entity, `0x1E` the
parent link (`+0x3C` the parent's key). So `area` and `scriptArea` name the same thing; the names
already in the table were kept, and the placeholders that reach the store took `area`:

| Native | Now | Evidence |
|---|---|---|
| `_GET_JURISDICTION_ENTRY_COUNT`, `_GET_JURISDICTION_ENTRY` | `area`, `entryType`, `index` | `+0x20A1820` / `+0x20A1790`: the jurisdiction part (`0x67`) holds lists of `0x18`-byte headers (`+0x5C` count, `+0x60` array); `entryType` (at most 2) is matched against each header's first dword; the count native returns that header's `+0xC`, the other native the `index`-th 48-byte element's 16 bytes at `+0x10` (`index` below that count) |
| `_GET_COP_POPULATION_SET_FOR_JURISDICTION` | `area`, `populationSet:Hash` | `+0x18BE9A0` → `+0x18BE9F0`: the population set is looked up in the jurisdiction's sorted override pairs (`+0x2AF6770`) and returned replaced, or unchanged when there is no override |
| `_SET_PED_TIMED_LAW_EXEMPTION` | `area` | batch 30's default: `0` becomes the key of the topmost area around the ped (`+0xB43950` finds the record, `+0x40B12E0` climbs part `0x1E` to the root and returns its `+0x40`, or the record's own key `+0x14`) |
| `_IS_EXPLOSION_IN_SCRIPT_AREA` | `explosionType` | `+0x2549B80` compares it with each explosion's type (`-1` = any), as `_IS_EXPLOSION_IN_VOLUME`'s `explosionType` in `+0x2549AB0` |
| `_GET_CURRENT_MISSION_AREA_INFO`, `DOES_LATEST_BRIEF_STRING_EXIST` (its proposed title `_DOES_NAVMESH_BLOCKING_AREA_EXIST`: it tests bit 4 of the record's `+0x61`), `_BLIP_ADD_FOR_MAP_AREA`(`_AT_COORDS`), `_STROLL_IN_AREA`, `_TASK_FACTION_PEDS_IN_AREA_WALK_AWAY`, `_TASK_VEHICLE_SEARCH_SCRIPT_AREA` | `area` | the cell is the store's key (`+0x4F1F810`, `rcx`) |

Read and left: `_GIVE_FACTION_NOTORIETY.i1` (copied with the faction into a queued event,
`+0x332E580`, `+0x14`; the event's reader was not found), `_GET_CURRENT_MISSION_AREA_INFO.i1` (a
key searched in the outcome part's sorted table at `+0xC8`, stride `0x50`, and written to `+0x24`
of the out block).

**Defensive areas.** A ped's defensive areas sit at `+0x1B70` of its intelligence (`+0x526F780`):
the primary one inline at `+0x20`, a secondary one behind the pointer at `+0x8` (made on first
use). `+0x9E4B70(areas, which)` picks one: `0` the primary, `1` the secondary. Eight natives pass a
BOOL there; it is now `useSecondaryArea` (in `REMOVE_PED_DEFENSIVE_AREA` it was named `toggle`):
`GET_PED_DEFENSIVE_AREA_POSITION`, `IS_PED_DEFENSIVE_AREA_ACTIVE` (`+0x3CE1090` reads `+0x1B78` or
`+0x1B90` by it), `REMOVE_PED_DEFENSIVE_AREA`, `SET_PED_DEFENSIVE_AREA_DIRECTION`,
`SET_PED_DEFENSIVE_AREA_VOLUME`, `_SET_PED_DEFENSIVE_AREA_SHAPE`, `SET_PED_SPHERE_DEFENSIVE_AREA`
(cell 6, the worker's first stack argument `+0x1C3C6D0`), `_SET_PED_CYLINDER_DEFENSIVE_AREA` (cell 7,
`+0x3CDD4D0`). The sphere's cell 5 and the cylinder's cell 6 are written to the chosen area's
`+0x3C` (`+0x18F83C0`), their last BOOL starts a follow-up on the ped (`+0x4E72530`); no named native
reads either, so they stay.

**Read by hand** (the scalar placeholders of MISC, TASK, PLAYER, PED and VEHICLE were each followed
three calls deep with `celltrace.py`, and the compares and stores they reach were read):

| Native | Now | Evidence |
|---|---|---|
| `IS_PED_IN_ANY_VEHICLE` (cell 1), `IS_PED_IN_VEHICLE` (cell 4), `GET_VEHICLE_PED_IS_USING` (cell 2) | `includeEntering` | when the ped sits in no vehicle, true falls back to the vehicle it is getting into: `+0xA88AC0` / `+0x2146630`, the same reader `GET_VEHICLE_PED_IS_ENTERING` and `IS_PED_GETTING_INTO_A_VEHICLE` use |
| `GET_VEHICLE_PED_IS_ENTERING` | `anyStage` | `+0x4FD7720`: true returns the vehicle at any stage of getting in; false only at the stages in the hash list `+0x4E2E850` (the in-vehicle natives' `atGetIn` passes its inverse to the same check) |
| `IS_VEHICLE_DRIVEABLE` | `isOnFireCheck` | `+0x4AA7C20`: true makes a burning vehicle (`+0x502F040`, `IS_ENTITY_ON_FIRE`'s check) not driveable |
| `CHANGE_PLAYER_PED` | `unused3`, `unused4` | the handler passes cells 3 and 4 on, but `+0x284A940` never reads `r8`/`r9`; only cell 5 is used |
| `GET_PLAYER_GROUP` | `interactionGroup` | `+0xFE7230`, the lookup of the 22 interaction group and action point natives (`interactionGroup` in 11); it returns the group's `+0x170` (the name is an earlier title's, not the player's group) |
| `REMOVE_DISPATCH_SPAWN_BLOCKING_AREA` | `blockingArea` | an index below 16 into the slot table `_ADD_DISPATCH_SPAWN_BLOCKING_AREA` returns (`+0x2F39260` / `+0x2F395F0`) |
| `REMOVE_POP_MULTIPLIER_SPHERE` | `sphere` | the id looked up by `+0x3B2CC50` (a record whose `+0x28` is 1) |
| `GET_BREAKABLE_VEHICLE_LOCK_OBJECT` | `index` | `+0x1C0190`: an index into the vehicle's breakable parts (count `+0x34`, `0x90` bytes each) |
| `TASK_VEHICLE_CHASE` | `behaviorFlags` | `+0x3C73A80` keeps its low 20 bits at `+0x178` of the task, the word `SET_TASK_VEHICLE_CHASE_BEHAVIOR_FLAG` sets bits of (`+0x3C73A90`) |
| `TASK_SET_CROUCH_MOVEMENT` | `mode` | `+0x44DF180`: at most 4, stored at `+0x100` beside the BOOL at `+0x104` (`+0x3049940`) |
| `_SET_SPECIAL_ABILITY_TYPE` | `abilityType`, `slot` (was `type`) | `+0x450FC60`: cell 2 indexes the ability table (`0xF0` bytes each, 8 read as 9, `-1` none, `+0x5EBD1B0`); cell 3, at most 1, picks one of two slots at `+0x70` (`+0x2D9F190`) |
| `_TASK_VEHICLE_AUTOPILOT_TO_COORD` | `mode` | at most 6, branches the task setup and is stored at `+0x254` of the autopilot (`+0x44DB120`) |
| `_REQUEST_AUTOPILOT_DRIVE_FLAG` | `toggle` | bit 1 of the autopilot's flag byte `+0x25C` set to it (`+0x4A0E510`) |

Read and left: `SET_PLAYER_MODEL.p2` (queued at `+0x10` of a 16-entry request ring, `+0x451BDA0`; the
reader was not found), `SET_WEATHER_TYPE.p1`/`p2`/`b5`/`p5` (they choose between four weather
setters, `+0x2371E60`, `+0x2371FA0`, `+0x2370C10` and the blend `+0x2370EB0`, none of them named
elsewhere), `IS_PED_IN_ANY_VEHICLE.b2` / `IS_PED_IN_VEHICLE.b3` (a second vehicle task state,
`+0xA88AF0`, that no other native reads), `IS_PED_IN_GROUP.b1`, `SET_VEHICLE_BRAKE.f1` (a control
value set through the input key `0xE83633C`), `SUPPRESS_CRIME_THIS_FRAME.p2`/`p3` (`p3 <= p2 < 9`,
`p2` sizes an array), the vehicle light and siren state natives (an input slot below 64 and a
priority below 3 handed to the control-input writer `+0x19B8E40`/`+0x6D920`, which no named native
shares), `_SET_PED_COMBAT_STYLE.p2` / `_CLEAR_PED_COMBAT_STYLE.p1` (0, 1, 2 mapped to the levels 1,
4, 6 by `+0x18DA820`).

**For the buffer work:** `_GET_CURRENT_MISSION_AREA_INFO.outData` is an output block written with
aligned 16-byte stores at `+0x0` and `+0x10` (then `+0x20` float, `+0x24` the key, `+0x28`, `+0x30`
qwords); it fits a 16-aligned buffer but not a script struct at 8 mod 16.

### Batch 33: the deep match after batch 32

The match of batches 30 and 31 (`match_deep2.py 16`, `majority2.py` over the same follow) run again
on the table with batch 32's names gave two parameters it had not offered before:

| Native | Now | Shared place |
|---|---|---|
| `_PARSEDDATA_TRY_GET_VECTOR` | `fileHandle` | `+0x3CE0570`, `rcx`, as the other seven `_PARSEDDATA_TRY_GET_*` (7 of 7) |
| `_UPDATE_BINK_MOVIE_ON_MAP_ENTITY` | `renderTargetIndex` | `_UPDATE_RENDER_TARGET_ON_ENTITY`'s `+0x1A01960`, `r9` |

Its other offers are the ones batches 30 and 31 left, for the same reasons.

### Batch "native buffers": structs, placement, sized writes, GUIDs

Read statically on build 1.0.2.1 with a layout audit (each pointer parameter's accesses through
the handler and its callees, each qword loaded through it followed one level further); nothing
here was run in the game.

**Script structs are objects.** The struct a script passes has an 8-byte header (its class) at
offset 0 and its fields from 8, and its address is 8 past a 16-byte boundary, so its vectors at
8, 0x18, 0x28... are 16-aligned and read with `vmovaps` (`TASK_FOLLOW_NAV_MESH_TO_COORD`'s worker
`+0x56DCF50`: vectors at `+8` and `+0x48`). The table's tenth column, `layout`
(`tools/natives/layouts.tsv`), records this per parameter: `at8` the placement, `in<hex>` how
many bytes a resource may fill, `ptr<hex>` an 8-byte field holding an address (kept zero),
`size<hex>` a class whose instance size the native checks (`ATTACH_ENTITY_TO_ENTITY_PHYSICALLY`
`+0x5DAB377`: `cmp word [class+0x70], 0x60`; `_CONSTRAIN_ENTITY_TO_ENTITY` `+0x3C35CFA`: `0x40`),
`class<hash>|...` the class name hashes a native switches on (`_CREATE_SCRIPT_AREA` and
`_SET_SCRIPT_AREA_SHAPE`, `+0x3C1C5D0`: `[class+0x18]`; `0x149E6988`, a script array, is left
out). The call layer places such a buffer, makes the class block, and checks what a resource
fills on both ends.

| Native (parameter) | Layout | Fields (offsets from the struct's start) |
|---|---|---|
| `TASK_FOLLOW_NAV_MESH_TO_COORD` (`args`) | `at8,in78,ptr70` | vector `8`; float `0x18`; int `0x1C`, `0x20` (0 or below -1: nothing); float `0x24`; flags `0x28`; float `0x2C`; entity `0x34`; vector `0x48`; float `0x58`; entity `0x5C`; script array `0x70` (null-tested) |
| `ATTACH_ENTITY_TO_ENTITY_PHYSICALLY` (`p18`) | `at8,in60,size60` | entity `8`; vectors `0x18`, `0x28`, `0x38`; ints `0x48`-`0x50`; 8 bytes `0x54`; float `0x5C` |
| `_CONSTRAIN_ENTITY_TO_ENTITY` (`any1`) | `at8,in48,size40` | entity `8`; vectors `0x18`, `0x28`; ints `0x38`, `0x3C`; floats `0x40`, `0x44` |
| `_REPORT_PED_CRIME_WITH_ID` (`any1`) | `at8,in50,ptr20` | int `8` (0: nothing), entity `0xC`, int `0x1C` (0: nothing), script array `0x20` (null-tested), vector `0x28`, floats `0x38`, `0x3C`, bytes `0x40`-`0x42`, int `0x4C` |
| `REPORT_CRIME` (`ref0`), `_MAKE_PED_REPORT_CRIME` (`ref1`) | `at8,ina0` | vector `0x18`; int `0x28`; 16 bytes `0x2C`; entities `0x3C`, `0x4C`, `0x5C`; ints `0x6C`-`0x78`; word `0x7C`; int `0x8C`; bytes `0x90`-`0x9F` |
| `_CREATE_SCRIPT_AREA`, `_SET_SCRIPT_AREA_SHAPE` (`shape`) | `at8,in70,classD6B16E1E\|2E7790AD\|9227B471\|E62146FC\|CE2030E3\|ED547FD8` | by class (see `structs.toml`) |
| `GIVE_PLAYER_RAGDOLL_CONTROL` (`outData`) | `at8` | written: vector `0x18`, fields `0x28`-`0x9A` |
| `_GET_RANDOM_POINT_NEAR_COORDS` (`outCoords`) | `at8` | written: vector `8`, float `0x18` |
| `_GET_WANTED_INCIDENT_INFO` (`outInfo`, retyped `Any*`) | `at8` | written: int `8`; vectors `0x18`, `0x28`, `0x38`; ints `0x48`-`0x64`; bytes `0x68`-`0x6D` |
| `SET_AMMO_IN_CLIP`, `_CAN_PED_EQUIP_WEAPON_GUID`, `_RELOAD_PED_WEAPON_BY_GUID`, `_REMOVE_WEAPON_FROM_PED_BY_GUID` (the GUID) | `in10` | a weapon GUID, 16 bytes read as four dwords (`+0x10FF7B0`) |

`_RELOAD_PED_WEAPON_BY_GUID` (`+0x4AA5530`) is `SET_AMMO_IN_CLIP`'s worker with the amount
25,000. `_CAN_PED_EQUIP_WEAPON_GUID` and `_RELOAD_PED_WEAPON_BY_GUID` take `guid:InventoryGuid*`,
`_GET_PED_EQUIPPED_WEAPON_GUID` `outGuid:InventoryGuid*` (it writes one, `+0x213C840`).
`_REMOVE_WEAPON_FROM_PED_BY_GUID` was found by the audit beyond the first list (the same GUID
reader).

**`_STRING_TO_TEXT_LABEL`** (`+0x3E94F90`): `text` is a script string object (`test byte
[rcx+0x14], 4`, characters at `+0x28`, no null test), so `ScriptString`; it copies
`min(length, bufferSize - 1)` bytes into `outText` and a NUL; with `bufferSize` 0 the count is
-1. `bufferSize` is limited to 1..512, the call's buffer.

**Refused: reads through a stored address.** A zeroed buffer is dereferenced with no test, in
the handler or a callee: the six `_ANIMSCRIPT_SET_*` (`context`: `[[[context]]+0x28]`),
`_ANIMSCRIPT_APPLY_ENTITY_ANIM_PARAM` (callee `mov rax,[r9]`), `_EVALUATE_NODE_TRANSFORMS`,
`_PARSEDDATA_GET_SUBNODES` (a script array, `[arr+0x20]+0x6C`), `_MODIFY_MARKER`
(`[[params]+0x10]`), ten `_PLAY_HUD_MESSAGE_` natives (`00`-`04`, `06`-`08`, `11`, `12`: callee
`mov r9,[r8+0x20]`), `_INVENTORY_SET_TRANSACTION_ITEM_COLLECTION_INFO` (`cmp [[info]+0x10]`),
`START_NEW_SCRIPT_WITH_NAME_HASH` (`test byte [[boxedArguments]+0x6C]`) and
`_SET_ENTITY_WEAPON_STORAGE` (the first array element dereferenced untested).

Read and left callable: the other seven `_ANIMSCRIPT_GET_*`/`IS_*` (their callee null-tests the
loaded value); `_GET_AREA_DATA_CUSTOM_STRUCT`, `_GET_AREA_DATA_STRUCT_FROM_ARRAY`,
`_GET_FIXTURE_ROBBERY_INFO` and `_SET_FIXTURE_ROBBERY_INFO` read their struct's class name hash
as the script areas do; their branches are not read yet, so they get no layout. The audit could
not settle `_LOG_EVENT_END`, `_START_PLAYER_MULTI_SWITCH`, `TASK_CONFRONT`,
`_DELETE_SCENARIO_POINT` and `_REQUEST_TEXTURE_DICTS_ASYNC` (a callee it did not follow); they
stay as they were.

### Batch 34: interaction slots, the vehicle mission block, tag ped checks, scan of more namespaces

The cell scan of batch 32 (every scalar placeholder followed three calls deep, compares and stores
read) was run again over MISC, TASK, PLAYER, PED and VEHICLE and over thirteen more namespaces
(SCRIPT, ENTITY, AUDIO, GRAPHICS, INVENTORY, WEAPON, OBJECT, STATS, ITEMDATABASE, HUD, STREAMING,
CAM, NETWORK: 1,055 cells). Taken:

| Native | Now | Evidence |
|---|---|---|
| `_SET_ENTITY_INTERACTION_TYPE`, `_MODE`, `_PROMPT`, `_REQUIREMENT`, `_END_ANIM`, `_ENFORCED`, `_TRIGGER_DISTANCE`, `_GET_ENTITY_INTERACTION_ENABLED` | `slot` (was `i1`) | each worker refuses a value above 3 before the entity lookup, as the `_CLEAR_ENTITY_INTERACTION_SLOT_*` natives' `slot` (`+0x3C361C0`, `+0x2084DC0`, `+0x2083310`) |
| `_SET_ENTITY_INTERACTION_MODE`, `_SET_ENTITY_INTERACTION_REQUIREMENT` | `mode`, `requirement` | the slot's value of the setter; `0` clears it (`+0x2FF25E0` jumps to the clear) |
| `_UPDATE_BINK_MOVIE_ON_ENTITY` | `renderTargetIndex`, `binkMovie` | the same worker as `_UPDATE_BINK_MOVIE_ON_MAP_ENTITY` (`+0x13EB740`: the movie id looked up by `+0xDC57F0`, `-1` none; the index handed to `+0x1A01820`) |
| `_ATTACH_BINK_MOVIE_TO_ENTITY_RENDER_TARGET` | `renderTarget:Hash` | compared with name hashes and searched in a sorted table of hashes (`+0x3A17AB9`) |
| `SET_CURRENT_PED_WEAPON_BY_GUID` | `equipNow`, `attachPoint` | the cells take `SET_CURRENT_PED_WEAPON`'s places into the same worker; `+0x4AA2F10` refuses an attach point above `0x11` or outside the mask `0x3C003` |
| `TASK_PLANT_BOMB` | `flags` | its low 21 bits become the task's flag word `+0x280` (`+0x213E740`), to which the builder adds `0x20` |
| `TASK_COMBAT_HATED_TARGETS` | `durationMs` | multiplied by 0.001 into the task's first timer `+0x1F4` (`+0x44EAD90` → `+0x1BFCF10`) |
| `TASK_COMBAT_PED_AT_COORDS` | `extentX`, `extentY` | when both are 0 they become the size of the ped's vehicle model plus 1 (`[info+0x40] + 1 - [info+0x30]`, `+0x4BFCF50`); the task keeps them at `+0x154` / `+0x174` |
| `TASK_LEAVE_VEHICLE` | `floatAndValue:Hash64` (was `any4:Any`) | one whole cell, never an address: its low half is compared as a float with the exit block's `+0x1C0` and its high half as a dword with `+0x1C4`, then both are stored (`+0x44E1F00`) |
| `_IS_ENTITY_INSIDE_VOLUME`, `_IS_ENTITY_IN_BOUNDS_OF_SCRIPT_AREA`, `_IS_ENTITY_INSIDE_SCRIPT_AREA`, `IS_ENTITY_AT_COORD`, `IS_ENTITY_AT_ENTITY`, `IS_ENTITY_IN_AREA` | `inVehicleFilter` | `+0x1BEEBD0` (all six pass the cell there): for a ped, `1` counts only a ped in no vehicle, `2` only a ped in one (bit `0x20` of `+0x10`, the flag behind `+0x4DD7510`'s vehicle), `0` any |
| `_TAG_IS_VALID`, `_TAG_GET_COUNT_OF_PEDS_IN_LIST`, `_TAG_GET_EACH_PED_IN_LIST_ALIVE`, `_TAG_GET_IF_ANY_PED_IN_LIST_ALIVE`, `_TAG_GET_HURT_OR_DEAD_PED_COUNT_IN_LIST` | `excludeIncapacitated` | `+0x4471370`: when set, an entry counts only if it is a ped that `IS_PED_INCAPACITATED`'s check (`+0x3CE1050`) rejects |
| `_HAS_ENTITY_CRIMES_FOR_FACTION_TYPE` | `withinCrimeArea` | true hands the entity's position to each crime's test (`+0x51ACC30` → `+0x2EB290`): the position must lie in the crime's shapes or its sphere (`+0x100`, radius `+0x110`); false skips the test |
| `_TASK_VEHICLE_AUTOPILOT_MISSION_COORS_TARGET`, `_PED_TARGET`, `_TASK_VEHICLE_AUTOPILOT_TO_COORD`, `TASK_VEHICLE_DRIVE_STRAIGHT_TO_POINT`, `_TASK_VEHICLE_DRIVE_TO_POINT_2` | `speed` | stored at `+0xD4` of the vehicle mission block, where `TASK_VEHICLE_DRIVE_WANDER` puts its `speed` |
| the two autopilot mission natives, `_TASK_VEHICLE_SAIL_WANDER`, `_TASK_VEHICLE_SEARCH_SCRIPT_AREA`, `_TASK_VEHICLE_DRIVE_TO_POINT_2` | `drivingStyle:Hash` | stored at `+0x40` of the same block, where `TASK_VEHICLE_DRIVE_WANDER`'s `drivingStyle` goes (`+0x1B7E0E0`, default `0x104083`) |

Read and left: `TASK_COMBAT_HATED_TARGETS.f2` / `i4` / `i5` / `i6`, `TASK_SEEK_CLEAR_LOS_TO_ENTITY.p2`-`p4`,
`TASK_COMBAT_PED_AT_COORDS.f2` (floats kept in the task's 0x20-byte value blocks, read only by the
task's own update), the second float of the drive-straight worker (`+0x44DA3A0`, at least a
constant, then the maximum stored at `+0x5C`; the named natives that fill `+0x5C` were not
followed that far), the player list natives' `any1` (a 64-bit key compared for equality in a
list at player `+0xF8`/`+0x108`, never read as anything else), `_GET_MESSAGE_FOR_CHARACTER.i2`
(1, 2 or 3 picks one of three lookups no other native reaches), `_GIVE_FACTION_NOTORIETY.i1` and
the defensive area flag at `+0x3C` (no reader found, as in batch 32).

### Batch 35: the scan of the remaining namespaces; ints compared with name hashes

The scan was run over the other 41 namespaces (370 cells); ten compare hits, none naming a
parameter. Across all the scans, three placeholder `int`s are compared with 32-bit name hashes, so
they are typed `Hash` (names unknown, kept): `_SHOW_DIALOG_WITH_OPTIONS.i3` (`+0x44CEE80`, eight
hash constants), `_TELEMETRY_SHOP_TV_TOGGLED.i1` (`+0x44D469C`, two), `_ANNOUNCE_ACTIVITY_START.i2`
(`+0x263BC9C`). Read and left: `_SET_PED_SHOULD_IGNORE_AVOIDANCE_VOLUMES.p1` (0 to 2, stored at
`+0x10D0` of the ped's info, no reader found), `GET_POSITION_BY_SIDE_OF_ROAD.p3` (0, 1 or other
choose three searches), `_SET_PED_USE_TRANSPORT_SEAT_PREFERENCE.p3` (bits 4 and `0x18` tested).

### Batch 36: GUID parameters typed, structs documented for resources

Read statically on build 1.0.2.1 with the layout audit's tracer (each field: width, read or
write, instruction); nothing was run in the game (probe `natives-probes/38-structs-and-guids`).

**GUIDs.** Every `Any*` parameter whose only accesses are the inventory GUID reader
(`+0x10FF7B0`: four dwords, the two halves swapped into a GUID) and that the audit lists as
clean read-only is typed `InventoryGuid*` (37 parameters in 35 natives: inventory items, weapon
GUIDs, `SET_CURRENT_PED_WEAPON_BY_GUID`, `_SET_ITEM_FOR_ENTITY`...); the audit then gives each its
`in10` layout, as for `SET_AMMO_IN_CLIP` in the native-buffers batch, so a resource passes the
handle a native gave (`Native.Out('guid')`). Placeholders among them are named `guid`, except the
two-GUID natives `_INVENTORY_TRANSFER_ITEM` and `_TASK_VEHICLE_TRANSFER_INVENTORY_ITEM` (which is
which is not shown). Left: `_INVENTORY_GET_FULL_INVENTORY_ITEM_DATA.outData` (the reader reads it,
but its name says it is written: the parameter order needs reading), and five parameters the
audit does not find clean (`_WEAPON_GET_OBJECT_FROM_INVENTORY_ITEM.any1`,
`_INVENTORY_CREATE_ITEM_COLLECTION_WITH_FILTER.filter`, `_GET_AMMO_IN_CLIP_BY_INVENTORY_UID`, ...).

**Structs** (`structs.toml`; offsets from the buffer's start):

| Native (parameter) | Layout | Evidence |
|---|---|---|
| `PLAY_ENTITY_SCRIPTED_ANIM` (`args`) | `in90` (hand) | the framework's own block (romevi-game `ScriptedAnim`/`anim_field`, read from `+0x44C15B0` → `+0x4A4E870`); the audit's candidate also had `ptr38,ptr40,ptr48`, but those are the 64-bit anim/AI/IK flag words: tested for 0 and stored by value (`+0x4A4F4A4`; `+0xF2130` is `mov [rcx], rdx`), never followed |
| `FIRE_SINGLE_BULLET` (`args`) | `in68` | the worker `+0x3EB3A90`, and the blocks `SHOOT_SINGLE_BULLET_BETWEEN_COORDS` (`+0x3EB4010`) and `_IGNORE_ENTITY_NEW` (`+0x3EB4160`) build from their parameters for it: start `0x00`, end `0x10`, weapon hash `0x20` (`+0x1A1810`, the lookup the weapon natives reach), damage `0x24` (the int parameter as a float; below 0 nothing is fired), speed `0x28`, owner ped `0x2C` (`+0x526E340`), entities `0x3C`/`0x4C`, option bytes `0x5C`-`0x63` (`0x5D` is `isInvisible`: the shot's flag `0x10` is set when it is 0) |
| `TASK_MELEE`, `TASK_GRAPPLE`, `TASK_PUT_PED_DIRECTLY_INTO_MELEE`, `_GRAPPLE` (`settings`/`args`, was `p6`) | `in48` | copied whole into the task's settings (`+0x37C07AC`); the attacker at 0 and the target at `0x10` as ROME VI's stand-ins give them (romevi-client `MeleeSettings`); the rest by width only |
| `_SET_CAM_DOF_PARAMS` (`args`) | `in20` | copied into the camera's depth-of-field settings (`+0x3CDE53C`): floats and 8-byte pairs to `0x17`, bytes `0x18`-`0x1C`; what each sets is not shown |
| `INVENTORY_GET_INVENTORY_ITEM`, `_INVENTORY_GET_INVENTORY_ITEM_CHILD`, `_INVENTORY_GET_INVENTORY_ITEM_EQUIPPED_IN_SLOT` (`outItem`, was `p4`), `_INVENTORY_GET_ITEM_FROM_COLLECTION_INDEX` | none (written) | the same copy of an item record in each (`+0x3EA7F1C`, `+0x3EA8062`, `+0x3EA7B64`...): the item's GUID at 0 (record `+0x20`), a dword of its definition at `0x10`, the GUID of the record's `+0x30` item at `0x14`, then `0x24`, `0x28`, `0x30`, `0x38` (a word), a 0/1 byte at `0x3C` |
| `_QUERY_ENTITY_ATTACHED_AT_SLOT`, `_QUERY_PED_ATTACHED_IN_LEFT_HAND`/`_RIGHT_HAND` (`outInfo`, was `ref1`) | none (written) | `+0x3C2A94F`, `+0x130D450`: a dword at 0, the attached entity at 4 (`+0x2A6520`), a GUID at `0x14` (`+0x130D4B0`), the attachment's `+0x34` at `0x24` |
| `_JUNCTION_GET_ENTRANCE_INFO` (`outInfo`; `i1` → `entrance`) | none (written) | `+0x446C730` zeroes 0x40 bytes, then the entrance record (index times 0x50; a negative junction or index returns false): position `0x00`, `heading` `0x10` (atan2 of the entrance's direction times 57.2958, brought into 0..360), then a word, two qwords, five bytes (`0x29`-`0x2C` bits 0, 1, 2, 4 of a flag byte), a dword and a float |

Not taken: the ten `_TAG_GET_*_DATA` natives copy a record of 0x30-0x60 bytes whole (`ymm`
copies, e.g. `+0x4477B24`): no field is read apart, so their fields stay unnamed. The speech
natives (`PLAY_PED_AMBIENT_SPEECH_NATIVE` and siblings) and the transport tasks hold script strings
inside their block (`ptr` fields the call keeps zero), so a resource cannot give them what they
need yet; left without a layout.

### Batch 37: decals, and three more structs

Read statically on build 1.0.2.1; nothing was run in the game (probe
`natives-probes/39-decals-and-structs`).

**`ADD_DECAL`** (`+0x3C04540`). The handler reads its arguments as cells of 8 bytes: the type
(cell 0), three 16-byte vectors (cells 1-2, 3-4, 5-6, handed by address), eight floats (cells
7-14) and four ints made BOOLs (15-18), and calls the worker `+0x3C38E20`. The worker turns cells
10-13 into one packed colour (each `x * 255 + 0.5`, clamped to 0..255; cell 10 in bits 0-7, 11 in
8-15, 12 in 16-23, 13 in 24-31) and calls the decal function `+0xB6E2C0`, which builds the decal
record: the position (cells 1-2), a third axis that is the negative of cells 3-4, a first axis
from cells 5-6, a second axis that is their cross product, and a size vector (cell 7, cell 8,
cell 9) for those axes; cell 9 at 0 takes the decal kind's default (`+0xF73F40`). Taken:

| Parameter | Was | Now | Evidence |
|---|---|---|---|
| cells 3-4 | `entity:Entity` | `direction:Vector3` | loaded as one 16-byte vector and handed by address (`vmovups [rax+0x18]`), negated into the record; never looked up as an entity |
| cells 5-6 | `vec3` | `side` | the record's first axis; the second is `side × direction` |
| cells 7, 8, 9 | `f4`, `f5`, `f6` | `width`, `height`, `depth` | the sizes along the three axes, in that order |
| cells 10-13 | `f7`-`f10` | `red`, `green`, `blue`, `alpha` | the packed colour's bytes 0-3. The game's packed colour has red in byte 0 and alpha in byte 3: `_GET_COLOR_FROM_NAME` (`+0x44F62B0`) unpacks byte 0 to `red` ... byte 3 to `alpha`, and `DRAW_BINK_MOVIE`'s worker (`+0x3C34710`) packs `r`, `g`, `b`, `a` the same way |

`f11` (into the record's `+0xD4`), `b12`-`b15` (b12, b14 and b15 choose the decal kind with
which `+0xB6E2C0` starts: 6, 8, 10, 11 or 12; b13 is a flag byte of the record) stay unnamed.

**Structs** (`structs.toml`; offsets from the buffer's start; each layout from the audit's clean
read-only list, its fields read by hand: no qword is loaded from any of them, entities are
16-byte handles looked up with `+0x350170`, the game's entity lookup):

| Native (parameter) | Layout | Evidence |
|---|---|---|
| `_ADD_DECAL_WITH_PARAMS` (`params`) | `in80` | `+0x3C390B0` reads the struct into the same `+0xB6E2C0` call as `ADD_DECAL`: type `0x00`, position `0x20`, direction `0x30`, side `0x40`, width/height/depth `0x50`-`0x58`, red/green/blue/alpha `0x5C`-`0x68` (packed as above), `f11` `0x6C`, `0x70` where `ADD_DECAL` passes -1.0, b12/b13/b14/b15 at `0x74`-`0x77`, two bytes `0x79`/`0x7A` where `ADD_DECAL` passes 0. It adds an entity at `0x04` (`ADD_DECAL` passes none): its handle goes into the record, and with an entity b13 and b15 are ignored and b14 counts as set. Aligned loads at `0x20`/`0x30`/`0x40` fit a 16-aligned buffer |
| `TASK_SHOOT_WITH_WEAPON` (`args`) | `in68` | `+0x44DBE60` copies each field into the task's settings entries: an entity at `0x04`, two vectors `0x20`/`0x30` (copied, `+0x51B9CA0`), ints, bytes and a float at `0x50`; an int at `0x40` that is neither -1 nor above 0 gives no task. No field named: no named sibling builds this struct |
| `_CREATE_SHOCKING_EVENT` (`args`) | `in98` | `+0x3C35620`: the event's type `0x00` (`+0x5CC3120`; unknown: 0 returned), entities at `0x04` and `0x14`, position `0x30` ((0,0,0) with an entity: the entity's position) plus the vector at `0x40`, floats `0x50`-`0x77` and ints `0x78`/`0x7C` into the event's settings, bytes `0x80`-`0x86` into flag bits of the event (setters `+0x5EB97B0`, `+0x8726E0`, `+0x872700`), `0x88` read as 8 bytes but kept as two ints (`+0x8726C0` stores the first, `+0x872720` a bit of the second), a float at `0x90`. `ADD_SHOCKING_EVENT_AT_POSITION`/`_FOR_ENTITY` reach the same calls through `+0x3C37EC0`, but their parameters are placeholders too, so no name moves |
| `_INVERSE_KINEMATICS_REQUEST_LOOK_AT` (`args`) | `in78` | `+0x3401950`: a vector at `0x00`, an entity at `0x10`, an int at `0x20` (-1 taken as 0), 8 bytes at `0x24` copied, an int at `0x2C` (below 0: 0xFFFF), the low 16 bits of `0x30`, the low byte of each of the eight ints `0x34`-`0x53`, and one byte from each of `0x54`-`0x70` (stride 4) |

Not taken: `_CREATE_COMBAT_GROUP` / `_GET_COMBAT_GROUP_DEFINITION` (`+0x50`, `+0x58`, `+0x68`
are script arrays: `+0x2E892A2` loads the pointer, tests it, reads its count at `+8` and element
size at `+0x10`) and `_ROPE_CREATE` (`+0x8` the same, `+0x4480223`): real pointers, so no `in`
layout. `_START_ITEM_INTERACTION.any1` (`ptr48`) not read yet.

### Batch 38: keys, option bytes and indexes

Read statically on build 1.0.2.1; nothing was run in the game (probe
`natives-probes/40-keys-options-and-indexes`). Rows whose last placeholder could be named first.

| Natives | Parameter | Evidence |
|---|---|---|
| the eight `_TAG_GET_OR_ADD_*`, `_TAG_UPDATE_SCOPE`, `_TAG_CLEANUP_SCOPE_LIST` (cell 2); `_TAG_CLEANUP_SCOPE_REQUEST`, `_TAG_CLEANUP_SCOPE_ENTITIES`, `_TAG_ACTIVATE_SCOPE` (cell 1) | `options:Hash64` (was `int`) | the handlers copy 7 bytes of the cell (`[cell]` and `[cell+3]`; `_TAG_UPDATE_SCOPE` 6 bytes); `+0x2A064F0` folds bytes 0-4 into one flag byte (bit per byte) and keeps bytes 5 and 6. An `int` set only the first 4 |
| `_DATABINDING_ADD_DATA_BOOL_BY_HASH`, `_ADD_DATA_INT_BY_HASH`, `_ADD_DATA_CONTAINER_BY_HASH`, `DATABINDING_ADD_DATA_FLOAT` | `parentId` (and `nameHash:Hash` for the float one's cell 1) | the binding store `0x9E24970`: the cell is the id `+0x1A2C290` looks up (`+0x15414B0`) to add the new entry under; the name goes where the `_BY_HASH` siblings put their `nameHash` |
| `_DATABINDING_WRITE_DATA_BOOL`/`_INT`/`_FLOAT`, `_DATABINDING_READ_DATA_BOOL`, `DATABINDING_READ_INT` | `entryId` | the same store, the entry looked up by id (`+0x1541500`), as `_DATABINDING_REMOVE_DATA_ENTRY.entryId` |
| the five `_TRY_GET_LOCATION_ATTRIBUTE_*` | `attribute` | `+0x450E5B0` and siblings: the outer sorted table (32-byte records) is searched by this cell, the inner one by `location` |
| the five `_GET_GLOBAL_SETTINGS_INSTANCE_ATTRIBUTE_*_ARRAY` | `record`, `instance`, `attribute` (were `instance`, `attribute`, `i2`) | `+0x4518480`: the outer table is searched by cell 2, as `_GET_GLOBAL_SETTINGS_RECORD_*_ARRAY` search theirs by `attribute`; the inner table by a 64-bit key, cell 0 in the high half and cell 1 in the low half, where the record natives use `record` alone |
| the ten `_COLLECTABLE_GET_DATA_*`, `_COLLECTABLE_CATEGORY_GET_DATA_ARRAY_SIZE` | `field` | `+0x1787C50`: the collectable's field list (`+0x60`, count `+0x68`) is searched for the field whose `+8` equals the cell; its value is read by the field's own virtual `+0x20` |
| `_IS_ANY_SCRIPTED_CONVERSATION_PLAYING`/`_PAUSED`/`_ONGOING`/`_STOPPING`, `_IS_ANY_CONVERSATION_PLAYING` | `thisScriptOnly` | when set, `+0x4F61E80` takes the calling script's id (the thread at `gs:[0x58]` `+0x1478`) and the check is limited to it; 0 checks all |
| `UNLOCK_IS_UNLOCKED`, `UNLOCK_IS_VISIBLE`, `_UNLOCK_IS_VALID`, `_ITEMDATABASE_IS_AWARD_DISABLED` | `unused1` | the handler loads the cell into `edx`, and the worker overwrites `edx` before reading it (`+0x150039F`, `+0x44D251F`, `+0x20F4270`, `+0x20A04C4`) |
| `_REGISTER_VEHICLE_STUCK_TIMEOUT`, `_UNREGISTER_VEHICLE_STUCK_TIMEOUT` | `timeoutIndex`; both now `deny` | the cell indexes a dword array at `+0x230` of the vehicle's object (`+0x5E8BA23`, `+0x4A98F1F`) with no bound: any value writes 4 bytes at a place the script chooses |
| `_CLEAR_AMBIENT_SPAWN_GROUP_ENTRY`, `_GET_COORDS_OF_AMBIENT_SPAWN_GROUP_ENTRY`, `_..._FORWARD_VECTOR` | `pointIndex` | the third index, after `spawnGroup` and `entry`: an element of the entry's list (`+8`, count `+0x10`), bounds-checked (`+0x4519E30`, `+0x451B600`) |
| `_EQUIP_VEHICLE_SETUP_FORCED`, `_EQUIP_VEHICLE_SETUP_IF_VALID` | `setup` | the key `+0x24EF550` searches the vehicle setup list by (`[entry+0x10]`); `presetHash` goes to `+0x32E87B0` afterwards |
| the six stored/slotted character item natives | `character` (and `_REGISTER_STORED_CHARACTER_ITEM_IN_SLOT`'s `item`) | cell 0 searches a sorted table of 0x948-byte records (`+0x27CB3E0`); the slot is checked against 22; the item is compared with the slot's current one |
| `_GET_ROUTE_NODE_LINK_TARGETS`/`_LOOKUP_VALUES`/`_VALUE_PAIRS` | `link` | the 0x40-byte link records of the route node are searched by it (`+0x2B32540`...), as `_GET_ROUTE_NODE_LINK_ENTRY_COUNT.link` |
| the eight `_SC_INBOX_*` natives with an inbox cell | `inbox:Hash` (was `i0:int` or `hash0`) | `+0x32400B0` compares it with the first dword of the inbox kind's static record (`+0x323CF00`); the game's scripts pass `0xF10E895C` |
| `_GET_DESCRIPTOR_ID_FOR_KIND_0`, `_KIND_1` | `id` | the handler returns the cell as it is |
| `_QUEUE_SAVEGAME_OPERATION`, `_GET_STATUS_OF_SAVEGAME_OPERATION` (and `_WITH_PARAM`), `_PLM_QUEUE_SAVEGAME_OPERATION_WITH_PARAM`, `_PLM_QUEUE_SAVEGAME_DELETE` | `operation` | 0 or 1 (above 1: nothing queued, status 2); `+0x193B8B0` maps it to one of two operation records |
| `_SPECIAL_ABILITY_SET_ACTIVATE`, `_SPECIAL_ABILITY_SET_DISABLED` | `abilityType` | the ped's ability array at `+0x70` indexed by it (`+0x450F6E0`), as `IS_SPECIAL_ABILITY_ACTIVE.abilityType`. None of these natives bounds the index (the slot read is a pointer whose virtual function is called): not made `deny` here, listed for the framework |
| `_CAN_RESERVE_SCRIPT_ENTITIES` | `count` | `+0x1642A80`: TRUE when the reserved count plus this stays below 101 |

**Struct**: `_START_ITEM_INTERACTION` (`args`, was `any1`), layout `in60,ptr48` (hand). The worker
`+0x44EC7D0` takes the item from the address at `0x48` when it is not 0 (a script GUID, converted
by `+0x10FF7B0`), else from the 16 bytes at `0x50`: the `ptr48` token keeps the address zero, so
a resource gives the item at `0x50`. `0x18`-`0x27` are 16 bytes copied as a value (both halves 0
skips them); the rest are ints, two floats (`0x28`, `0x2C`) and bytes. No field is named: no
named sibling builds the block.

Read and left: the trailing int of the seven `_START_PTFX_*`/`_START_PARTICLE_FX_*`/`_TRIGGER_PARTICLE_FX_*`
natives (it reaches the effect pool's allocator `+0x58310` as its sixth argument through
`+0x29E84E0` and `+0x2985040`), the script signal natives' cell 1 (the low half of the signal's
64-bit key; `_POST_SCRIPT_SIGNAL` posts with 0), the radio on/off BOOLs (they choose which owner id
`+0x19770A0` files the request under), the elevator natives' `f3`, `_MARK_DISCOVERABLE_*.i1`,
the `_STAT_*` telemetry ints (queued into an event record, never read here),
`_CLEAR_PLAYER_CHARACTER_STATE_REQUEST*.i1`.

### Batch 39: unchecked indexes held to their arrays (safety)

**The scan.** Every scalar cell (`int`, `Hash`, `Any`, `BOOL`) of every native that is not refused
(7,370 cells) was followed from the handler's load through register copies (`lea`/`imul` of the
cell kept) into the callees four deep, and every memory access that uses a register holding the
cell as a scaled index (`[base + reg*N + d]`) was listed, with whether a `cmp` of such a register,
a modulo (`div`), a mask (`and reg, imm`) or a byte/word `movzx` came before it on the way. The
57 accesses with none were read by hand, and so was every "bounded" one whose only compare was an
equality (`cmp reg, -1`), an assert (`setae` into a call) or signed. Hash map lookups (`div` by the
bucket count), swiss tables (`and` with the group mask), loop counters and byte indexes into
`.rdata` tables were not findings. The scan is linear and does not follow pointers: an index read
from a script array (a pointer parameter) is not in it.

Each limit is the array's size as the game's own code shows it (`limits/indexes.rs`, tested in
`index_limit_tests.rs`); a value past it is refused on the server and again in the game. An `int`
limit reads the value as the game does, 32 bits signed (the wire carries `-2` as `4294967294`;
before this batch a limit compared the unsigned form).

| Natives | Index | Unchecked use | Size from | Limit |
|---|---|---|---|---|
| `IS_SPECIAL_ABILITY_ACTIVE`, `IS_SPECIAL_ABILITY_ENABLED`, `VI_CHARGE_SPECIAL_ABILITY`, `VI_FILL_PLAYER_SPECIAL_ABILITY_PART`, `VI_GET_PLAYER_SPECIAL_ABILITY_AMOUNT`, `VI_RESET_PLAYER_SPECIAL_ABILITY`, `_MODIFY_INFINITE_TRAIL_VISION`, `_SET_PLAYER_DEAD_EYE_AURA_BY_HASH`, `_SET_PLAYER_SPECIAL_ABILITY_METER`, `_SET_PLAYER_SPECIAL_ABILITY_PARAMS`, `_SPECIAL_ABILITY_SET_ACTIVATE`, `_SPECIAL_ABILITY_SET_DISABLED` | cell 1, renamed `slot` (was `abilityType`/`i1`: it is the slot, not the type) | `movsxd` then `[component + slot*8 + 0x70]` (component `+0x504FD60`, type 0x41), the object read is called through its vtable (`+0x450F6F4` and the others) | `_SET_SPECIAL_ABILITY_TYPE`'s worker `+0x2D9F190` refuses `slot > 1` (`cmp r8d, 1; ja`) before filling the array; `+0x44EC80` treats 2 as "either of the two" | 0..1 |
| `_REGISTER_VEHICLE_STUCK_TIMEOUT`, `_UNREGISTER_VEHICLE_STUCK_TIMEOUT` (batch 38's `deny` lifted) | `timeoutIndex` | dword write `[component + i*4 + 0x230]` (`+0x5E8BA23`, `+0x4A98F1F`) | `_UNREGISTER_ALL_VEHICLE_STUCK_TIMEOUTS` clears the whole array with one 16-byte store (`+0x4A98F6D`) | 0..3 |
| `_SET_EVENT_TRACKER_FOR_PED` (`p2`), `_EVENT_GET_TIME_SINCE_EVENT` / `_EVENT_GET_SOURCE_ENTITY_FROM_EVENT` (`p3`), `_EVENT_FLUSH_TRACKER_FOR_PED` (`i1`), `_DOES_EVENT_TRACKER_EXIST_FOR_PED` (`eventType`), all renamed `slot` | tracker slot | `[component + slot*8 + 0xBF0]` (`+0x4FDF400`); the setter writes a new tracker's address there (`+0x1BA8E2C`) and a dword at `+0xCA8 + slot*24` | `+0x271498A` copies the slots whole as one 32-byte block; the parallel 24-byte array at `+0xCA8` ends before the next field `+0xD40`; scripts pass 0 and 3 | 0..3 |
| `_EVENT_GET_TIME_SINCE_EVENT`, `_EVENT_GET_SOURCE_ENTITY_FROM_EVENT` (`eventType`, retyped `Hash` → `int`), `_EVENT_HAS_PED_TRACKED_EVENT_WITHIN_TIME` (`eventType`, uses slot 3 `+0xC08`) | event type; and `p2` / `i3` | `+0x271A260` / `+0x271A280` read `tracker + half*0x36D0 + type*20 + 4` | `+0x1BA8DC4` fills two tables of 701 entries of 20 bytes (`+4` to `+0x36D8`, `+0x36D4` to `+0x6DA8`); scripts pass 0xC5-0x224 | type 0..700, half 0..1 |
| `_PED_SET_RECEIVED_EVENT` | `event` | `xchg [component + 0x10 + event*4]` (`+0x5478AF2`, component `+0x4F3AEF0`) | `_GET_HAS_PED_RECEIVED_EVENT` refuses `event > 0x123` (`+0x4BEB42E`) before reading the same array; next field `+0x4A8` | 0..291 |
| `_GET_HAS_PED_EVENT_MEMORY`, `_GET_PED_HAS_EVENT_MEMORY_WITHIN_TIME` | `event` | read `[component + 0x4D0 + event*12]` (`+0x68E100`, `+0x68E110`) | next field of the component at `+0xA50` (117 entries); scripts pass up to 97 | 0..116 |
| `_IS_AI_DECISION_FLAG_SET`, `_SUPPRESS_PED_EVENT_TYPE`, `_UNBLOCK_PED_EVENT_TYPE` | `flag` / `eventType` | `or [rsp + (i>>5)*4 + 0x20]`: a bit set on the handler's own stack (`+0x4BE855A`, `+0x4BDE766`, `+0x4BDDB46`): past it, the return address | the set is the 16 bytes zeroed at `[rsp + 0x20]` (frame `sub rsp, 0x38`); scripts pass up to 94 | 0..127 |
| `_SET_PED_MELEE_ACTION_DISABLE_FLAG`, `_CLEAR_PED_MELEE_ACTION_DISABLE_FLAG` | `flag` | `or`/`and [component + (f>>5)*4 + 0x610]` (component `+0x4EDA700`) | the next indexed set starts at `+0x620`; scripts pass up to 51 | 0..127 |
| `SET_PED_TARGET_ACTION_DISABLE_FLAG`, `CLEAR_PED_TARGET_ACTION_DISABLE_FLAG` | `flag` | `+0x620` | next indexed set at `+0x628`; scripts pass up to 47 | 0..63 |
| `_SET_PED_MELEE_REACTION_FLAG` (via `+0x58A9110`, the same component), `_CLEAR_PED_MELEE_RESPONSE_FLAG`, `_IS_PED_MELEE_FLAG_SET` | `flag` | `+0x628` | next indexed set at `+0x630` | 0..63 |
| `SET_PED_LASSO_HOGTIE_FLAG` | `flagId` | `+0x162C` of `+0x4FA1860` | the next dword field `+0x1630` | 0..31 |
| `_SET_BIT_IN_PED_HEALTH_CONFIG_FLAGS` | `bit` | `+0x1C4` of `+0x4BDD5B0` | next field `+0x1C8` | 0..31 |
| `_SET_AMBIENT_VEHICLE_BEHAVIOUR_FLAG`, `_CLEAR_ALLOW_VEHICLE_FLAG` / `_SET_AMBIENT_VEHICLE_AI_FLAG`, `_CLEAR_AI_VEHICLE_FLAG` | `flag` | `+4` / `+8` of `+0x1755D40`, and the copies `+0x302C` / `+0x3030` (+`0xE88`) of `+0x1155000` | the AI set starts 4 bytes after the behaviour set in both objects; next field `+0xC` | 0..31 |
| `_SET_EXTRA_OBJECT_FLAG`, `_CLEAR_EXTRA_OBJECT_FLAG` | `flag` | `[entry + (f>>5)*4 + 0x18]` in 16-byte map entries (`+0x36E4090`) | a new entry clears one dword at `+0x18` (`+0x36E4126`); the next entry's object pointer is 8 bytes on | 0..31 |
| `_SET_ENTITY_BEHAVIOUR_FLAG` | `flag` | `+0x10` of component `+0x3C27DF0` | the game reads and writes the dword at `+0x10` whole; nothing past it is shown | 0..31 |
| `_SET_SPORTS_PED_FLAG` | `flag` | `+0x5C` of `+0x282F270` | `_GET_SPORTS_PED_FLAG` reads one dword at `+0x5C` and `bt`s it (`+0x4333BEA`) | 0..31 |
| `_SET_PED_GAMEPLAY_FLAG` / `_GET_PED_FLAG`, `_SET_PED_GAMEPLAY_RESPONSE_FLAG` / `_GET_PED_GAMEPLAY_RESPONSE_FLAG` | `flag` | `+0x2F0` / `+0x2F4` and `+0x2F8` / `+0x2FC` of `+0x4EDA820` (`b3` picks the word) | the two sets of each pair interleave one dword apart; next field `+0x300` | 0..31 |
| `_HAS_PED_ROBBERY_SITE_FLAG` (`i2` renamed `flag`) | `flag` | read `+0x18` of the site (`+0x6E5EA0`) | the game reads the dword at `+0x18` whole | 0..31 |
| `_SET_SCENARIO_POINT_FLAG`, `_IS_SCENARIO_POINT_FLAG_SET` / `_IS_SCENARIO_INFO_FLAG_SET` | `flag` | `+0x50` of the point / `+0x28` of its info (`+0x4F1BA00`) | next fields `+0x70` (tested by the setter) / `+0x48`; scripts pass up to 114 / 149 | 0..255 |
| `SET_TRANSPORT_CONFIG_FLAG` | `flagId` | `+0x10` of component `+0xF7490` | `GET_TRANSPORT_CONFIG_FLAG` refuses above 0x60 (`+0x5E8FE77`) on the same set | 0..96 |
| `IS_VEHICLE_WINDOW_INTACT`, `REMOVE_VEHICLE_WINDOW`, `ROLL_DOWN_WINDOW`, `ROLL_UP_WINDOW`, `SMASH_VEHICLE_WINDOW`, `_EJECT_VEHICLE_WINDOW` | `windowIndex` | `movsxd` into the bone table `+0x66CEA70` | the table holds 12 bone ids (0x53-0x5C, 0x51, 0x52) and a hash follows | 0..11 |
| `GET_CURRENT_PED_WEAPON`, `GET_CURRENT_PED_WEAPON_ENTITY_INDEX`, `_IS_PED_HOLDING_WEAPON_AT_ATTACH_POINT` | `attachPoint` | `shrx` of the mask 0x60F by the point (the count wraps at 64), then the point indexes a table and the weapon slot found is read and followed | the mask's width | at most 63 |
| `_UPDATE_BINK_MOVIE_ON_ENTITY`/`_ON_MAP_ENTITY`/`_ON_MODEL` | `binkMovie` | `+0xDC57F0`: `cmp edx, -1; je`, `cmp edx, 7; jg`, then `movsxd` into a table: values below -1 pass | -1 is "none" | at least -1 |

**Refused** (`deny`): `_CLEAR_PED_MELEE_ACTION_DISABLE_FLAGS` (each element of the script array is
`or`ed into a bit set on the stack, `+0x4BE09D9`), `_CLEAR_PED_TARGET_ACTION_DISABLE_MULTIPLE_FLAGS`
and `_SET_PED_TARGET_ACTION_DISABLE_MASK` (both reach `+0x4BE0120`, which writes
`[component + (element>>5)*4 + 0x620]` for every element). No limit on one argument can hold an
array's elements.

**Read and left** (reads with no static bound; the most they do is read where the value points,
which can crash the caller's own game): the volume and item set handles of `_IS_ENTITY_INSIDE_VOLUME`,
`TASK_ANIMAL_UNALERTED`, `_GET_DISPATCHED_LAW_PEDS_FOR_PED` (`+0x8BC570` reads the pool's flag
array at `handle >> 8` with no compare against the pool's size; these are now held to the pool
before the call, see "Pool handles" below); `_ADD_MEMBER_TO_AI_GROUP.i1` (an entry of a group's array, compared with -1 only; the count is run
time); `_ARE_PED_MELEE_ACTION_DISABLE_FLAGS_SET` / `_ARE_PED_TARGET_ACTION_DISABLE_FLAGS_SET` (read
the bit sets with the script array's elements). The tyre natives index their bone tables with a
byte (`movzx sil`): at most 1 KiB into `.rdata`, never past it. For the coordinator: a per-element
limit for script arrays would let the three refused natives back.

### Batch 40: durations, flags, camera activation, two more structs

Read statically on build 1.0.2.1; nothing was run in the game (probe
`natives-probes/42-durations-flags-structs`). The game timer is the dword `0xABBEF40`
(`GET_GAME_TIMER` returns it through `+0x5F2EF0`).

| Natives | Parameter | Evidence |
|---|---|---|
| `_ADD_STORY_CHARACTER_TEMPERAMENT_DELTA`, `_ADD_STORY_CHARACTER_TEMPERAMENT_EVENT` | `temperamentEvent:Hash` (was `i1:int`) | `+0x2848630` searches the character's inner swiss table by it; the fallback entry is keyed `0xE4DF46D5` (the name hash of "default"); `+0x2848910` also builds a stat key from `"temperament"`'s hash and it (`+0x51CCEB0`); 0 returns early (`+0x451CE1A`) |
| `_SET_PLAYER_STATUS_TIMER` | `durationMs:int` (was `status:Hash`), `status:int` (was `i2`) | `+0x45101D0` stores `(cell 1 + game timer) << 32 \| cell 2` in one qword (`+0x67B3E0`); scripts pass 6000 and 3,600,000 in cell 1, 0 and 2 in cell 2 |
| `CREATE_CAMERA`, `CREATE_CAMERA_WITH_PARAMS` | `active` (were `p1`, `p8`) | both reach `+0x5A733A0`, which calls `+0x5A73410` with the new camera when the BOOL is set: the worker `SET_CAM_ACTIVE` and `SET_CAM_ACTIVE_WITH_INTERP` reach |
| `ADD_FLEE_TARGET_PED`, `_ADD_FLEE_TARGET_COORDS` | `durationSeconds` (were `p2`, `p4`) | `+0xD17C50`: `float * 1000.0` (`0x6159C28`) plus the game timer is the target's expiry when the float is above 0, else none; scripts pass -1.0 |
| `NEW_LOAD_SCENE_START`, `NEW_LOAD_SCENE_START_SPHERE` | `flags` (were `p7`, `p4`) | through `+0x1DB28E0` to `+0x2761060`, stored in the dword the scene code tests bit-wise (`+0x12AAFD4` `test 8`, `+0x12AB49A` `and 1`); scripts pass 0, 1 and 6 |
| `_SET_PLAYER_SPECIAL_ABILITY_METER` | `fraction` (was `f2`) | `+0x282FC10` clamps it to 0..1.0 (`0x5FC6ED8`) and multiplies it by the ability's maximum before setting the meter |
| `_SET_PLAYER_SPECIAL_ABILITY_PARAMS` | `params:Any*` (was `any2:Any`) | the cell is an address: `+0x282FB90` reads three floats at 0, 4 and 8 through it (each used when not below 0). As `Any` a number was followed as an address; now the call gives a buffer (zeroed: no field layout, the floats start at offset 0 where a struct's header is) |
| `_GET_PED_DEFENSIVE_VOLUME`, `_GET_PED_DEFENSIVE_SCRIPT_AREA` | `useSecondaryArea` (were `p1`, `b1`) | `+0x3CE1B90` / `+0x3CE1BE0` pick `+0x1B78` (the secondary area) or `+0x1B90` by it, as batch 32's eight natives |

**Structs** (`structs.toml`, layouts by hand):

- `CAN_START_ITEM_INTERACTION.ref1`, `in48`. The worker `+0x44F7E60` reads dwords at `0x0`, `0x4`,
  `0xC`, `0x34` and bytes `0x3E`-`0x41` into a request it only queries (`+0x24AF720`). Its one
  write: `0x4`, when the script left it 0, gets the value found for `0x0` (`+0x24B7390`, a binary
  search). No field is followed. The audit's "in48 but one write" is this; the write is a plain
  int, read back with the struct.
- `_ROPE_ADD_ATTACHMENT.attachment`, `ind8`. `+0x4480F40`, `+0x4480AF0` (from `0x24`) and
  `+0x4480C70` (from `0x80`) read groups of a flag byte (1: given) and a value: dwords, floats
  passed as their bits (`+0x43A42A0`), a 16-byte entity handle at `0x80` (`+0x350170`), vectors at
  `0xB0`/`0xC0` (`vmovaps`, so the buffer stays on a 16-byte boundary), and a kind byte at `0x78`
  bounded 1..4 before its jump table (`+0x447F6FC`). Nothing is written or followed. Fields are
  not named: no named native builds the struct. `outKey` stays (byte 1, two dwords written).

Read and left: the volume restriction natives' `b3` (copied to the request's `+0x3D`, then to the
restriction record's `+0xAB`; no reader found), `_SET_ALL_VEHICLE_GENERATORS_ACTIVE_IN_VOLUME.b3`
(when disabling, generators with bit 26 set are skipped unless it is set, and `+0x919E0` with it
set also acts on the generator's spawned vehicle through `+0x5445330`; not enough for a name),
`_TAG_ARE_*_REQUESTS_COMPLETE`'s BOOL (`+0x2A1CB20`: set, it counts requests in states 0 and 4 as
complete; what the states are is not known), `_TEXTURE_REQUEST_HAS_*.i1` (only tested for 0: 0
returns TRUE), the shark circle natives' `f3` (task `+0x2F4`; no reader in the task's class found),
the three `_SET_PLAYER_*_BOOST_ACTIVE` BOOLs (`b2` is broadcast to listeners through `+0x58FB060`,
which were not found).

### Batch 41: vector math, attributes, cooldowns, HUD message requests, six index limits

Read statically on build 1.0.2.1; nothing was run in the game (probe
`natives-probes/43-math-attributes-cooldowns`). Rows with one or two placeholders left first.

| Natives | Parameter | Evidence |
|---|---|---|
| `_VECTOR_DOT`, `_VECTOR_CROSS`, `_VECTOR_ANGLE`, `_VECTOR_ALMOST_EQUAL` | `vectorA`, `vectorB` | dot `+0x55DB620` (`mulps`, `haddps` of xyz), cross `+0x4D03BA0` (a.yzx*b.zxy - a.zxy*b.yzx, cell 0 first), angle `+0x4D03C40`, equal within `tolerance` per axis `+0x55DB5F0` |
| `_VECTOR_DISTANCE` | `from`, `to` | `+0x55DB640`: length of the difference |
| `_VECTOR_LERP`, `_QUATERNION_NLERP_NEAR`, `_QUATERNION_SLERP_NEAR` | `fraction`, `from`, `to` | `+0x55DB5D0`: `from + fraction * (to - from)`; the nlerp (`+0x4D037C0`) does the same after flipping `to` to `from`'s side, then normalizes |
| `_QUATERNION_MULTIPLY` | `quaternionA`, `quaternionB` | `+0x55DB340`, cell 0 broadcast per component (Hamilton product, cell 0 on the left) |
| `_QUATERNION_BETWEEN_VECTORS` | `vectorA`, `vectorB` | `+0x55DB3B0` normalizes both cells; which one the rotation starts from was not read to the end, so no `from`/`to` |
| the six `_TRANSFORM_*` natives | `rotation`, `translation` (`rotation2`, `translation2`, `point`); `_TRANSFORM_INVERT`'s second cell `translation:Vector3` (was `entity:Entity`, same 16 bytes) | the transform is a quaternion (its `w` at `+0xC` is read) and a translation: `+0x4D031D0` returns `translation + rotate(point)`, `+0x4D03080` `rotate⁻¹(point - translation)`, `+0x4D03230` `t1 + rotate(q1, t2)`, as `_TRANSFORM_WITH_SCALE_*` name theirs |
| `_QUATERNION_LOOK_AT` | `target:Vector3`, `position:Vector3`, `forwardAxis`, `upAxis`, `upPoint:Vector3` (were three `Entity` and two ints); returns `Vector3` (was `Entity`, same 16 bytes) | `+0x2155720`: the up direction is `normalize(upPoint - position)`; `+0x540E410` aims `normalize(target - position)` along the table axis at `forwardAxis` and the up direction along the one at `upAxis`. The axes are bytes into the six-vector table `+0x6727B70` (+X, +Y, +Z, -X, -Y, -Z) |
| `_QUATERNION_LOOK_AT_UP_FROM_QUATERNION` | `target:Vector3`, `quaternion`, `position:Vector3`, `forwardAxis`, `quaternionAxis`, `upAxis` | `+0x540E340`: the up direction is the table axis at `quaternionAxis` rotated by `quaternion` (its `w` read), then the same `+0x540E410` |
| the three `_TRY_GET_LOCATION_ATTRIBUTE_*` left (`BITSET`, `GUID`, `STRING`) | `attribute` | the same two-level search as batch 38's five: the outer sorted table by cell 1 (`+0x450EA7C` ...), the inner by `location` |
| the seven `_TRY_GET_INSTANCE_ATTRIBUTE_*` | `location`, `instance`, `attribute` (were `instance`, `i1`, `i2`) | `+0x450EC40` and siblings: the outer table by cell 2, the inner by a 64-bit key, cell 0 high and cell 1 (sign-extended) low, in the same store (`+0x19F8490`) whose location natives key the inner table by `location` alone; the same shape as batch 38's global settings natives |
| `_GET_NUM_LOCATION_LINKS_FROM`/`_TO`, `_TRY_GET_LOCATION_LINK_FROM`/`_TO_AT_INDEX` | `linkType`, `index` | `+0x2B31B90`: the location's entry (hash search), then its sorted 40-byte groups searched by cell 1; a group holds a count (`+4`) and a dword array (`+8`); the index is checked against the count unsigned (`+0x450DDCE`) |
| the seven cooldown natives (`_TRY_START_COOLDOWN`, `_SET_`/`_TRY_GET_COOLDOWN_EXPIRY_TIME`, `_RECORD_OUTCOME_FOR_COOLDOWN`, `_CONFIGURE_COOLDOWN_*`) | `cooldown`; `expiryTime`, `outcome`, `condition` | one cooldown store: expiry table `0xA922ED8`, configuration table `0xA922F08`, both keyed by cell 0. `_TRY_START_COOLDOWN` passes game time + `durationMs` (`+0x4A98F98`) where `_SET_COOLDOWN_EXPIRY_TIME` passes its cell 1. The configuration holds a map keyed by the outcome (16-byte records, three dwords `_CONFIGURE_COOLDOWN_OUTCOME_DURATION` fills, `+0x4ABACEB`) that `_RECORD_OUTCOME_FOR_COOLDOWN` looks up by its cell 1 (`+0x2B27317`), and a list of (condition, multiplier) pairs (`+0x4ABB583`) |
| `_GET_MESSAGE_REQUEST_STATUS`, `_CLEAR_MESSAGE_REQUEST` | `messageType`, `requestId`; `_CLEAR_MESSAGE_REQUEST`'s cell 0 `unused0` | the HUD message store (`+0x1390610`): `_PLAY_HUD_MESSAGE_NN` give the message type NN (`+0x44F23BB` sets 12) and return the id `+0x1CA1D0D` hands out. The status (`+0x1390620`) compares the id with two per-type dwords at `+0x250`/`+0x288` (6, 4 or 0). The clear queues command 2 with both cells, and the queue's case 2 (`+0x225BFEF`) passes only cell 1 to `+0x225C1B0`, which removes the message whose id matches |

**Limits added** (`limits/indexes.rs`): `_GET_MESSAGE_REQUEST_STATUS.messageType` 0..13 (the
per-type array at `+0x250` ends where the one at `+0x288` begins; read with `movsxd` and no
check); `_QUATERNION_LOOK_AT.forwardAxis`/`upAxis` and
`_QUATERNION_LOOK_AT_UP_FROM_QUATERNION.forwardAxis`/`quaternionAxis`/`upAxis` 0..5 (the six-entry
axis table, indexed by the byte with no check).

Read and left: `IS_PED_IN_GROUP.b1` and `_IS_PED_LEADING_ANY_GROUP.b1` (when the ped is in no ped
group, set, they also test a second kind of group through `+0x4F92F10`/`+0x4F93220`, a pool handle
with 179 callers; what that group is was not found), `_REMOVE_MEMBER_FROM_AI_GROUPS.b1` (reaches
`+0x1A987A0`'s BOOL, which releases the follower's `+0x1720` resource at once; also
`_REMOVE_FOLLOWER_FROM_PED`'s, left in batch 24), the waypoint shooting/aiming natives' BOOL and
float (task `+0x320`, passed to `+0x4B4A1F0` with the ped, and `+0x304`, compared with `+0xD4` in
`+0x4B49FF0`; neither named by a reader), `_CONFIGURE_COOLDOWN_OUTCOME_DURATION`'s three dwords
(picked by a selector 0..2 that `_RECORD_OUTCOME_FOR_COOLDOWN` sets to 1; what the three are is
not known), `_TRY_GET_RESTRICTION_EXPIRY_TIME.i1` (a byte folded into the key `(cell 0 << 16) +
byte + 0x200`, `+0x2B2F65B`), the tracked subscription/callback natives (deep queues, not read).

### Batch 42: the index scan redone, 29 more limits, 21 refused

Read statically on build 1.0.2.1; nothing was run in the game (probe
`natives-probes/44-index-scan`). Batch 41 found six unchecked indexes the first scan
(`idxscan.py`) had passed over. Why: it never followed cell 0 (only later cells); it matched an
index only as `[base + reg*2/4/8]`, so an index first scaled by `shl`/`imul`/`lea` and then used
unscaled (`[base + reg]`, or as the base itself) went unseen; it lost a cell passed on in a stack
argument or spilled to the frame; it took a `movzx` of a byte or word as a bound; and it treated a
tail `jmp` into another function as a jump inside the same one. The second scan follows every
cell, every register and stack slot it reaches (through pushes, spills and outgoing arguments),
joins state at branch targets, reports any memory operand built from it (writes, reads, and calls
or jumps through what it read), and counts as a bound only a relational compare, a `div` or an
`and` with a mask. It finds all 75 parameters already limited. Over every allowed native it left
164 groups with no bound (93 of them reads only) and 971 with a compare; each group of the first
kind that writes or calls was read by hand.

**Limits added** (`limits/arrays.rs`, tested in `array_limit_tests.rs`):

| Natives | Parameter | Range | Evidence |
|---|---|---|---|
| `_ENABLE_FLOOR_OF_ELEVATOR`, `_DISABLE_FLOOR_OF_ELEVATOR` | `floor` | 0..31 | `+0x3C20C30`/`+0x3C20B90`: bit `floor` of the set at elevator `+0x80`, whose word count (`+0x88`) is run time; word 0 is always there |
| `_SET_`/`_CLEAR_TAG_BIT_OF_LOCATION_GROUP` | `tagBit` | 0..63 | `+0x2F6BE80`: `[value + 0x68 + (b>>5)*4]`; the value is `+8` into a 0x78-byte entry (`+0x60BF10`), so it ends at `+0x70` |
| `_SET_SCRIPT_STATE_BIT_OF_COMPOUND`, `_IS_SCRIPT_STATE_BIT_OF_COMPOUND_SET` | `bit`, `i1` | 0..31 | `+0x2AFA6E0`/`+0x2AFA720`: the compound's word at `+0`; the next field `+4` |
| `_SET_STATE_FLAG_OF_COMPOUND`, `_IS_STATE_FLAG_OF_COMPOUND_SET` | `flag`, `i1` | 0..31 | `+0x2AFA750`/`+0x2AFA820`: the word at `+4`; `+0x2AFA8B0` writes `+8`..`+0x14` |
| `_SET_MAP_LOCATION_FLAG_OF_COMPOUND` | `flagIndex` | 0..31 | `+0x2AFA960`: the word at `+0x20`; the next field `+0x24` |
| `_SET_ATTRIBUTE_FLAG_OF_COMPOUND` | `flag` | 0..31 | `+0x2AFAA00`: the word at `+0x24`, read whole with `bt` (`+0x2AFAA40`) and cleared whole (`+0x2AFAA70`) |
| `_UI_PROMPT_SET_ATTRIBUTE` | `attribute` | 0..127 | `+0x508870`: 64-bit words at prompt `+0xC0`; the prompt's next field is `+0xD0` (the 38 callers of the prompt lookup `+0x29E8D30`) |
| `_UI_PROMPT_SET_TYPE` | `type` | 0..31 | `+0x450C1A0`: the word at prompt `+0xC60`, reset as one word (`+0x50B1F1`); the next field `+0xC64` |
| `_SET_`/`_CLEAR_PLAYER_ACTION_PROMPT_KIND_BLOCKED` | `promptKind` | 0..31 | `+0x45112E0`: bit at `+0x1ADC` of the prompt state `[+0xA9B3E18]`; every other use reads it as one word (`+0x369DC11`, `+0x50727B1`, `+0x5072D5C`, `+0x50737DA`); the next field `+0x1AE4` |
| `SET_PLAYER_CONTROL` | `index` | 0..8 | `+0x1A33B30`: the request slot `[state + 8 + slot*16]` (`movsxd`, no check); `+0x1A33F10` jumps through a table at `+0x78B0AB8` by slot whose second table starts nine entries on (`+0x2847E6D`) |
| `_CLEAR_PLAYER_CHARACTER_STATE_REQUEST`, `_FOR_ALL`, `_SLOT` | `slot` (were `i1`, `i0`, `i1`) | 0..8 | the same slots: `+0x19D0A80`, `+0x2851AC0` > `+0x1171240`, `+0x284F020` (which also reaches `+0x1A33F10`) |
| `_DISABLE_VEHICLE_BEHAVIOUR_FLAG` | `flag` | 0..31 | `+0x56B18C0`: bit of the word at `+0x40`, which `+0x4A67512` then tests whole for "none left" |
| `_SET_SCRIPT_GLOBAL_FLAG` | `flag` | 0..63 | `+0x4AA0390`: bit of the set at `+0xA922EB0`, cleared as one 64-bit word (`+0x2ABBAD8`); the next global `+0xA922EB8` |
| `_EVALUATE_EASING_CURVE`, `_LERP`, `_MAP_RANGE` | `curve` | 0..41 | `+0x5210E10` jumps through the `.rdata` table `+0x6510570` by curve (`movsxd`): 42 code addresses, then data |
| `_QUEUE_BINK_MOVIE_DISPLAY_MEDIA` | `i0` | 0..7 | `+0x3A1AD40` writes the 28-byte slot at `+0x9165920 + i0*28`; `+0x39CC300` walks the array as eight slots |
| `_RECORD_MESSAGE_HISTORY_ENTRY` | `i1` | 0..49 | `+0x1B91D10`: 0 records nothing, else `inc [history + 8 + i1*4]`; the record ring starts at `+0xD0` (100 entries of 16 bytes to `+0x710`) |
| `_ROPE_SET_LENGTH` | `i2` | 0..1 | `+0xA83CA0` writes the 32-byte entry `+0x60 + i2*32` of the rope (a word index); every caller passes 0 or 1 (`+0x1D75D33`, `+0xA83BC1`, `+0x2535580`), and the rope's fields go on at `+0xA0` |
| `_SET_POOL_TABLE_BALL_OBJECT`, `_SET_POOL_BALL_POSITION` | `i1` | 0..15 | `+0x38FEA40`/`+0x38FF550`: `+0x600 + i1*16` and `+0x700 + i1*128` of the table; a parallel per-ball array starts at `+0xF00` (`+0x38FF6D0`) |
| `_CLEAR_GLOBAL_SCRIPT_SET` | `scriptSet` | 0..6 | `+0x2B1D110` clears the 16-byte set `[+0xA9EC928] + scriptSet*16` and calls through its entries; the manager is 0x80 bytes (`+0x2B1CDA4`) and its destructor frees seven sets (`+0x2B1CE10`) |

**Refused** (`deny`; a write at the index into an array only sized at run time, so no fixed limit
holds it): the nineteen managed light setters (`_SET_LIGHT_AREA_HEIGHT`/`_WIDTH`, `_COLOUR`,
`_DIRECTION`, `_FALLOFF`, `_INTENSITY`, `_MOVING_SHADOWS`, `_POSITION`, `_SHADOWS_ENABLED`,
`_TANGENT`, `_TYPE`, `_VISIBLE`, `_SET_PRESET_INDEX_OF_LIGHT`, the four `_SET_RECT_LIGHT_*_ANGLE_*`,
`_SET_SPOT_LIGHT_INNER_`/`_OUTER_ANGLE`: e.g. `+0x4512520` writes `[lights + 0x28] + light*0x90`;
the array grows as lights are added, `+0x2361BE0`); `SET_ANIM_FILTER` (with `b2` FALSE,
`+0x3E969DC` writes `[list + i1*4]` of the filter's run-time list with no compare against its
count); `_CLEAR_AMBIENT_SPAWN_GROUP_ENTRY` (`+0x451B600` checks the group and entry but not
`pointIndex`, then `+0x25F410` writes the 28-byte point; the getter compares it with the entry's
run-time count, `+0x4519E7A`).

**Retyped**: `NETWORK_HANDLE_FROM_MEMBER_ID`/`_USER_ID`'s second cell is `gamerHandle:Any*` (was
`gamerHandleSize:int`): it is read as a qword and handed on as the address `+0x186C090` zeroes 12
bytes at and `+0x17595E0` writes the 12-byte handle to.

**Read and left**: the pool handles (`SET_INTERIOR_ACTIVE`, `DISABLE_INTERIOR`, the instance
natives `_SET_INSTANCE_ENABLED`/`_INITIALIZED`/`_STATE`, `_REFRESH_SCRIPT_INSTANCE_TIMER`,
`_GET_INSTANCE_ITEM_WITHIN_CONDITIONS`: now held to their pools before the call, and
`_SET_INSTANCE_PARENT`, which checks nothing at all; see "Pool handles" below); the
inventory collections (`INVENTORY_COMPARE_GUIDS`, `_INVENTORY_APPLY_`/`_DESTROY_ITEM_COLLECTION`:
checked below 15 by `+0x19111B0` first, a check in a callee the scan does not see);
`_REGISTER_PED_EVENT_CALLBACK.event` (a key of an open-addressing table, `and` with its mask);
nine `Any` cells that are buffers or objects, not indexes; and the 93 groups that only read
(the managed light getters, shocking event types into `.rdata`, `SET_CLOCK_DATE.month` and the
other month tables, tracked points, ball statistics, telemetry keys and others: at most a read
where the value points, which can crash only the caller's own game).

### Batch 43: data file keys and nodes, collectable categories, item database cells moved

Read statically on build 1.0.2.1; nothing was run in the game (probe
`natives-probes/45-data-files-and-item-keys`). Rows with two placeholders left first; a scan of
named cells the worker overwrites before reading (as batch 38's `deadreg.py`, but walking
through conditional jumps) found the item database rows whose names sat one cell too far right.

| Natives | Parameter | Evidence |
|---|---|---|
| the eight `_PARSEDDATA_TRY_GET_*` | `key` (cell 1), `node` (cell 3) | `+0x3CE0570`: the file (`+0x1663B90`) must be loaded (`+0x1663BA0`) and `node` below its node count (`[file+8]+0x44`, `+0x1663BB0`, unsigned); `key` goes into the lookup record (`+0x221E9B0`, at `+0x88`), and `+0xF6C570` compares it with dword 0 of each 16-byte child of node `node` (`[file+8]+0x48`). Whether the key is a name hash is not shown, so the type stays `int` |
| `_PARSEDDATA_FIND_CHILD` | `key`, `outNode`, `node` | `+0x3CE0E60`: the same file and node checks; `key` (must not be 0, `+0x8E`) is the lookup's first element, and the child found is written to `outNode` as its index (`+0x1F67920`) |
| `_PARSEDDATA_GET_NUM_CHILDREN`, `_PARSEDDATA_GET_SUBNODES` | `node` | `+0x19FDD90` / `+0x1663AA0`: the same node count check |
| `_PARSEDDATA_TRY_GET_GUID` | `outValue:Any*` (was `Any`) | the cell is an address: `+0x3CE0820` hands it to `+0x1898B60`, which writes the value found through it, as the `INT64`/`VECTOR` siblings do |
| the seven `_COLLECTABLE_CATEGORY_GET_DATA_*`, `..._HASH_ARRAY_ELEMENT`, `..._ARRAY_SIZE`, `_COLLECTABLE_GET_CATEGORY_NAME` | `subcategory` (cell 1), `field`, `index` | `+0x3CEA290`: a two-level map (`+0x504440` by `category`, then `+0x1760CF0` by cell 1) gives a record whose field list is searched by `field` (`+0x1787C50`, batch 38's `field`); `index` is passed to the field's virtual `+0x80` beside it, as `_COLLECTABLE_GET_DATA_HASH_AT_INDEX.index`. `subcategory` is **inferred**: scripts pass 0 to `_COLLECTABLE_GET_CATEGORY_NAME`'s cell 1, and the `_COLLECTABLE_CATEGORY_GET_NUM_*` natives take `(category, subcategory)` with 0 meaning the category itself |
| `_COLLECTABLE_GET_DATA_VECTOR` | `field` | the same `+0x3CE9EC0` as the other nine `_COLLECTABLE_GET_DATA_*` (deep match) |
| `_ITEMDATABASE_IS_INTRINSIC_ITEM`, `_GET_ACQUIRE_COSTS_COUNT`, `_GET_ITEM_SHOP_OVERRIDES_COUNT`, `_IS_ITEM_BLOCKED` | `key:Hash` on cell 0, `unused1` | the item key is cell 0: `+0x3E9B470` (`+0xB1ED80` in the item table), `+0x20A0680` and `+0x3E9B950` (sorted tables at `+0x38`/`+0x68` of the database), `+0x3E9B440` (the blocked-item check `+0x93E910`/`+0x33397D0`); each overwrites `edx` before reading it, so cell 1 is unread (the name `key` was on it) |
| `_ITEMDATABASE_GET_BUNDLE_ACQUIRE_COSTS_COUNT`, `_GET_BUNDLE_ID` | `bundle:Hash` on cell 0, `unused1` | the same `+0x20A0680`, and `+0x1477370` (item lookup, then `+0x14`); cell 1 unread |
| `_ITEMDATABASE_GET_FITS_SLOT_COUNT`, `_GET_HAS_SLOT_COUNT` | `category:Hash` on cell 0, `unused1` | `+0x5DC35E0`/`+0x5DC35B0`: the category table (`+0x138C5C0`, the one `_GET_FITS_SLOT_INFO.category` reaches) by cell 0; the counts at `+0x30` and `+0x20`; cell 1 unread |
| `_ITEMDATABASE_IS_KEY_VALID`, `_IS_BUNDLE_VALID`, `UNLOCK_IS_UNLOCK_FLAG_SET` | `unused1` (were `mode`, `mode`, `flag`) | `+0x20A0480`, `+0x3E9B4A0`, `+0x20F4290` overwrite `edx` with cell 0 first; the unlock check tests the fixed flag 8 (`+0x93E920`) |
| `_ITEMDATABASE_CAN_EQUIP_ITEM_ON_CATEGORY` | `key`, `category`, `slotId`, `unused3` (names moved one cell left) | `+0x3E9F890`: the item by cell 0, then `+0x333A3F0(item, item category, cell 1, cell 2)`: cell 1 must differ from the item's own category and is looked up in the category table, whose slot list (`+0x18`, count `+0x20`) is searched for cell 2, which the item's list (`+0x28`/`+0x30`) must hold; cell 3 is never read |
| the four `_ITEMDATABASE_LOCALIZATION_*` | `key:Hash`, `index`, `labelType`, `unused1` | the item key (cell 0, blocked check first) found in the sorted 48-byte table at `+0x110`; its 24-byte label-type entries (`+0x10`, count `+0x18`): `_GET_NUM_LABEL_TYPES` returns the count (cell 1 unread), `_GET_TYPE` dword 0 of entry `index` (checked `js`/`jbe`), `_GET_NUM_VALUES` searches the entries for `labelType` and returns its value count (`+0x10`), `_GET_VALUE` returns value `index` of it (the cell named `label` is that index) |
| `_ITEMDATABASE_GET_AWARD_POOL_ITEM_COUNT`, `_AT_INDEX` | `pool:Hash`, `index`, `unused1` | `+0x16265E0`: the table at `+0x30` by cell 0 (name from the natives' names, inferred); `index` checked against the count `+0x18` (`js`/`jbe`); the count native never reads cell 1 |
| `_ITEMDATABASE_GET_ITEM_SHOP_OVERRIDE_INFO` | `key:Hash`, `index` | `+0x3E9B9E0`: the same table as the overrides count; `index` compared signed with the count (`jle`): a negative index reads before the array, read only (left callable, as batch 42's read-only groups) |
| `_ITEMDATABASE_GET_ITEM_PATHSET` | `key:Hash` on cell 0, `i1` (was `key`), `unused2` (was `defaultPathset`) | `+0x138C560`: the item by cell 0, its category (`+0xC`), then the category's 8-byte pairs searched by cell 1 for the value returned; cell 2 is never read. What cell 1 selects is not shown, so it keeps a placeholder |

Read and left: the door swing natives' `f1` (multiplied by the door's virtual `+0x30` value into
`+0x3C` of the door, sign by direction; no named reader) and `b2` (bit 0 of `+0x96`); the
blackboard natives' two keys (an outer map by cell 0 with 24-byte entries, inner key cell 1: no
named sibling); `_SET_OBJECT_EFFECT_PARAM_*` (a 64-bit key `cell1 << 32 | cell2`, `+0xFD4780`);
`WAYPOINT_PLAYBACK_START_SHOOTING_*` / `_AIMING_AT_PED` (BOOL to task `+0x320`, float to `+0x304`,
`+0x4B53100`; no reader found); `GET_POSIX_TIME`'s field order (a virtual call); the robbery
event natives; the other `ITEMDATABASE` source-list natives. The scan's other hits are stack or
struct arguments the handler builds itself (false positives: the worker reloads the register
from the stack).

### Batch 44: indexes bounded only from above, conditional tail jumps, pool tables

Read statically on build 1.0.2.1; nothing was run in the game (probe
`natives-probes/47-signed-indexes-and-pool-tables`).

**Indexes the game bounds only with a signed compare.** Batch 43 found
`_ITEMDATABASE_GET_ITEM_SHOP_OVERRIDE_INFO.index` compared signed with its count: a negative index
passes. Every hit of the second index scan whose bounds are signed compares only (no unsigned
compare, no sign test, no mask) was read by hand. Each is held to at least 0, or at least -1
where the game takes -1 as "none" before its check (`limits/signed.rs`, tested in
`signed_limit_tests.rs`); the game's own upper check stays, so no upper limit is added.

| Natives | Parameter | Evidence | Least |
|---|---|---|---|
| `SET_AUDIO_FLAG` | `flag` | `+0x4C03EA0`: `cmp ecx, 0x54; jg`, then `+0x48651F0` shifts the flag right by 5 unsigned and writes the word at `+0x98 + (flag>>5)*4` (and `+0x48594B4` the copy at `+0x6E3C`): a negative flag writes about 512 MiB on | 0 |
| `_SET_CHARACTER_STAT_VALUE`, `_GET_CHARACTER_STAT_VALUE` | `stat` | `+0x5CD0D30` / `+0x5EBD4C0`: `cmp edx, 0x24; jg`, then `movsxd` and `[stats + stat*4]` (the setter writes) | 0 |
| `VI_SET_PED_VITAL`, `_FORCE_SET_PED_ARMOUR_ON_BODY_PART` | `index`, `bodyPart` | `+0x2B84BA0`: `cmp edx, 5; jg`, then `movsxd` into the 24-byte entries at `+0x188` of the ped's component, read and changed | 0 |
| `_DAMAGE_OBJECT_FRAGMENT_BY_INDEX` | `index` | `+0x4C20410`: compares 0xFFFF (not -1) and then the count signed; the fragment is the index's low 16 bits, so -1 becomes 65535 and is read and damaged | 0 |
| `_START_WATCHING_SCRIPT_ITEM`, `_STOP_WATCHING_SCRIPT_ITEM` | `slot` (was `i0`) | `+0x124C9C0` / `+0x11F96D0`: `cmp slot, 9; jg`, then `movsxd`, `shl 4` into ten 16-byte slots at `+0x4B8` of the script's object, whose pointer and count are walked | 0 |
| `_INVENTORY_FIND_GUID_AT_SLOT` | `slotId` | `+0x3EABA50`: `cmp edi, 0xC; jg`, `movsxd`, then the pointer at `+0x70 + slot*8` is followed | 0 |
| `_ITEMDATABASE_GET_ITEM_SHOP_OVERRIDE_INFO` | `index` | `+0x3E9BA89`: `cmp count, index; jle`, then `mov ecx, edi` (no sign) times 48: a negative index reads about 200 GiB on | 0 |
| `_SC_INBOX_RETRIEVE_MESSAGE_AT_INDEX` | `index` | `+0x4C1BF2C`: signed compare with the count at `+0x10`, then `mov edx, edi` and the pointer at `[list + index*8]` is followed | 0 |
| `SPAWNPOINTS_GET_SEARCH_RESULT` | `index` (was `randomInt`) | `+0x3A927D0`: signed compare with the result count, `movsxd`, a 16-byte read at `+0x3F0 + index*32` | 0 |
| `_GET_VEHICLE_PROP_SET` | `scope` | `+0x451602C`: `cmp edi, 7; jg`, `movsxd` into 0x70-byte entries | 0 |
| `_GET_IS_UI_LIST_MENU_ITEM_ENABLED` | `menuItem` | `+0x23AE550`: signed compare with the count, then `mov eax, edx` into 24-byte entries | 0 |
| `_GET_TRAIN_MODEL_FROM_TRAIN_CONFIG_BY_CAR_INDEX` | `trainCarIndex` | `+0x312691E`: signed compare with the car count, then `mov edx, r8d` into 40-byte entries | 0 |
| `SET_BINK_MOVIE_AUDIO_FRONTEND`, `SET_BINK_MOVIE_TIME`, `SET_BINK_MOVIE_VOLUME`, `_ATTACH_BINK_MOVIE_TO_ENTITY`, `_ATTACH_BINK_MOVIE_TO_ENTITY_RENDER_TARGET`, `_GET_BINK_MOVIE_LOAD_STATE`, `_SET_ENTITY_BINK_MOVIE_AUDIO`, `PLAY_BINK_MOVIE`, `DRAW_BINK_MOVIE`, `STOP_BINK_MOVIE`, `_PAUSE_BINK_MOVIE`, `GET_CAM_SPLINE_NODE_PHASE` | `binkMovie` / `index` | the same `+0xDC57F0` as batch 39's three `_UPDATE_BINK_MOVIE_*` natives (`cmp edx, -1; je`, `cmp edx, 7; jg`, `movsxd`). `GET_CAM_SPLINE_NODE_PHASE` reaches it too (`+0x3C31830` hands its id on to `+0x3A1B630`): what that says about its name is not settled | -1 |

Checked and not limited: `_ITEMDATABASE_GET_COMPONENT_ITEM.index` (`or r9d, edx; js` tests the
sign first), `NETWORK_HAS_ROS_PRIVILEGE.index` (`lea eax, [rsi-1]; cmp eax, 0x24; ja` before the
signed one), the two event group natives (`jae` after the same compare), and
`GET_ENTITY_VELOCITY.boneIndex` (`+0x3C0AAB0`; one path takes -1 as none and compares signed,
another reads with no bound at all: a read, left as batch 42's read-only groups).

`0x27306B56B7FA2D4E` was listed as `VI_GET_ENTITY_BONE_POSITION_PACKED`, with
`GET_ENTITY_VELOCITY` as its second name. It is `GET_ENTITY_VELOCITY`: its worker `+0xA9D5A0`
takes the entity's place (`+0x70`), or the bone's when `boneIndex` is not -1, and hands that
place with the entity's physics handle to `+0xE21D0`, whose result it returns. That one
(`+0x26E850`) adds up the velocities of the moving body and its joints at the place given, and
answers 0 for a body that does not move. A bone's position would be the place itself.

**The scan's blind spot: conditional jumps out of a function.** `_MARK_CONTENT_LOCATION_GROUP_FLAG`
was in no scan: its worker `+0x2F6D1C0` (a leaf with no unwind entry past its loop) finds the
group and then `je`s into `+0x2F6D210`, which the scan did not walk (it walked calls and `jmp`s
out, but not conditional ones). The scan now walks those too (`idxscan3.py`); over every allowed
native it found 51 new groups. Taken:

| Natives | Parameter | Evidence | Limit |
|---|---|---|---|
| `_MARK_CONTENT_LOCATION_GROUP_FLAG`, `_UNMARK_CONTENT_LOCATION_GROUP_FLAG` | `flag` (was `i1`); `group` (was `i0`, inferred from the natives' names: the worker matches it with the key at `[entry + 0x38]` of the 0x70-byte content group entries at `+0x9E250A8`) | `+0x2F6D210` / `+0x2F6D280`: `or`/`and [entry + 0x50 + (flag>>5)*4]`, no check; the game moves `+0x50` and `+0x54` together when the table grows (`+0x2F67762`, `+0x2F67776`) and `+0x58` is a pointer the setter tests | 0..63 |
| `_SET_ATMOSPHERE_TIMECYCLE_PARAM` | `index` (was `unused1`: the cell is read) | `+0x4343870`: compared signed only with the record's count (`+0x43438C0`), then written into the four-float vector at `+0x20` of the record (`mov ecx, edi`) and into a four-float vector on the worker's own stack (`+0x4343A23`, `[rsp + 0x30 + index*4]`, the saved `xmm6` 0x30 bytes above) | 0..3 |

The others: bounded after all (`cmp`/`ja` in the jumped-to code: interaction slots, content
location state flags, spawn groups, area data), already limited (`SET_AUDIO_FLAG`,
`VI_FILL_PLAYER_SPECIAL_ABILITY_PART`), pool handles (the instance natives, for the pool handle
plan), hash maps (page callbacks), `Any` cells used as addresses (`_TUTORIAL_GET_DATA.outData`,
`_GET_BALL_FIRST_CONTACT_EVENT.any2`: left), and 29 groups that only read (stored message counts,
decal levels, ball contact events, volumes: left).

**Names and types.**

| Natives | Parameter | Evidence |
|---|---|---|
| `_SET_CHARACTER_STAT_VALUE` | `character:Hash` (was `int`) | the same swiss table lookup as `_GET_CHARACTER_STAT_VALUE.character:Hash` (`+0x1B36C49`) |
| `SPAWNPOINTS_GET_SEARCH_RESULT` | `x`, `y`, `z`: `float*` (were `Vector3*`) | `+0x4BDE920` writes one float through each (`vmovss`) |
| `IS_PED_BEING_STUNNED` | `weaponHash:Hash` (was `p1:int`) | `+0x4BE7EE0` hands a non-zero value to `+0x1A1810`, the lookup `weaponHash` (2), `weapon`, `projectileHash` and `weaponSpecKey` reach, and tests the damage type of what it finds (`+0x1C` == 12) |
| the pool table natives: `_GET_NUMBER_OF_BALLS_HIT_FIRST_BY_BALL`, `_GET_NUMBER_OF_BALL_CUSHION_HITS` (cell 0 was named `ball`), `_GET_NUMBER_OF_CUSHIONS_HIT_BEFORE_BALL_CONTACT`, `_GET_BALLS_HIT_FIRST_BY_BALL`, `_GET_BALL_FIRST_CONTACT_EVENT`, `_GET_BALL_ALONG_POOL_CUE_DIRECTION`, `_HIT_POOL_CUE_BALL`, `_PLACE_POOL_BALLS`, `_SET_POOL_BALL_POSITION`, `_SET_POOL_CUE_STRIKE_OFFSET`, `_SET_POOL_TABLE_BALL_OBJECT` (cell 2), `_SET_POOL_TABLE_OBJECT` (cell 1) | `table` | each hands the cell to `+0x3909240`, the table lookup `_SET_POOL_CUE_HEADING.table` and the other `table` natives use |
| the same count natives, `_GET_BALLS_HIT_FIRST_BY_BALL`, `_SET_POOL_BALL_POSITION`, `_SET_POOL_TABLE_BALL_OBJECT` | `ball` | `+0x3900CE0`/`+0x3900D20`/`+0x3900DC0`: the record at `table + 0x1700 + ball*0xBB90`, sixteen of them before `+0xBD020`; the setters' ball limits are batch 42's. The readers do not check it (`movsxd`): reads only, left |
| `_REMOVE_AREA_ACTIVATION`, `_ADD_`/`_REMOVE_NAVMESH_BLOCKING_AREA`, `ADD_AMBIENT_SPAWN_RESTRICTION`, `_CLEAR_GENERATED_POPULATION_LINK_AREA` | `area` (cell 0) | the area store lookup `+0x13975D0` (batch 32's store; 13 `scriptArea` and 4 `area` reach it) |
| `_GET_WRAPPER_SCRIPT_HASH` | `thread` | `+0x1907600`, the thread lookup of the `thread` natives |
| `_QUERY_DATA_ITEM_FIND` | `dataItem` | `+0x1A3430`, the lookup the `dataItem` natives reach |

Read and left: `_ITEMDATABASE_GET_ITEM_SHOP_OVERRIDE_INFO.any2` (an output block the game fills
with a script array it allocates, `+0xAEB590`, and marks in the script heap's page table: not a
plain buffer), `_GET_BALLS_HIT_FIRST_BY_BALL.any2` (the same: a 0x4B0-byte array the game
allocates), `IS_PED_USING_ANY_SCENARIO.b1` (also counts state bit 2), `_GET_TIME_SINCE_PED_LAST_NOTICED.b1`
(picks one of two timers at `+0x1298`), `IS_PED_CARRYING_SOMETHING.hash1` (the lookup `+0x3004D0`
no named cell reaches), the tracked subscription natives. Not renamed yet: the pool handle
parameters the pool handle work lists (`IS_PLAYER_CONTROL_ON.player` and others), until its table
of pool handles is on main.

### Batch 45: inventory and item cells, script task ids, a tag array refused

Read statically on build 1.0.2.1; nothing was run in the game (probe
`natives-probes/48-inventory-items-and-task-ids`). Leads from a list of every placeholder cell
with the names other natives' cells have at the same place, all of them and not only a majority
(`weakmatch.py`), each read by hand.

| Natives | Parameter | Evidence |
|---|---|---|
| `_GET_ITEM_ROLE_MAX_LEVEL_COUNT` | `inventoryId` on cell 0 (was `i0`), `item:Hash` on cell 1 (was named `inventoryId`) | `+0x3EA7A00`: cell 0 goes to the inventory lookup `+0xB44D50` (63 `inventoryId` cells reach it); cell 1 goes on to `+0x149E500`, which looks it up in the item database (`+0x3339ED0`) when the role (cell 2) is 0 |
| `INVENTORY_GET_GUID_FROM_ITEMID` | `item` (was `p2`) | the same item lookup `+0x3339ED0` (three `eInventoryItem` cells reach it) |
| `_INVENTORY_TRANSFER_ITEM` | `inventoryId`, `otherInventoryId` (were `i0`, `i1`; which one gives is not shown), `outGuid:InventoryGuid*` (was `ref6:Any*`) | `+0x3EA55F0`: both looked up with `+0xB44D50`; the seventh argument receives the 16-byte GUID the transfer makes (`vmovups [r13]`, `+0x3EA56D0`) |
| `_GET_ITEM_SLOT_MAX_COUNT` | `key:Hash` (was `i0:int`) | `+0x1729700`: the item table lookup `+0xB1ED80` by cell 0, as batch 43's item keys |
| `_CLEAR_SCRIPT_TASK` | `taskId` (was `i1`) | `+0x44D1860` (0x7D becomes 0x7E), then the ped's task of that id (`+0x1F7D210`): the same as `GET_SCRIPT_TASK_STATUS.taskId` |
| `RETURN_TRAIN_INFO_FROM_HANDLE` | `setup` (was `i1`) | `+0x4AA4990` hands the vehicle and cell 1 to `+0x24EF550`, the worker of `_EQUIP_VEHICLE_SETUP_FORCED`/`_IF_VALID` (`setup`) |
| `_ITEMDATABASE_DOES_ITEM_HAVE_ANY_TAG` | `key:Hash`, `tags:Any*`, `tagCount:int`, `outIndex:int*`, `unused4` (were `i0`, `entity:Entity` over two cells, `tags:Any*`, `unused4`); **refused** | `+0x3E9F2F0`: the item by cell 0 (`+0xB1ED80`); cells 1 and 2 are a script array, its address and count (`[rdi]`, `[rdi+8]`), whose dwords are compared with the item's tags; cell 3 receives the index of the tag found (-1 first). A resource cannot build the array, and the game reads as many elements as the count says: refused, as the other script array natives |

### Batch 46: script array objects refused, audio, population sets, flags and stores

Read statically on build 1.0.2.1; nothing was run in the game (probe
`natives-probes/49-arrays-audio-population`). The rest of the leads of batch 45's list
(`weakmatch.py`), each read by hand, and a scan its two vehicle tag natives started.

**Natives that take a script array object (refused).** `_DOES_VEHICLE_HAVE_ALL_TAGS.tags`
(`+0x5A30550`) and `_DOES_VEHICLE_MODEL_HAVE_ALL_TAGS.tags` (`+0x213D408`) are the script
machine's array object itself: the item count at `+0x08`, the item size at `+0x10`, the items
from `+0x28` (the layout of "The script string object" below, and of the attachment list the
framework builds for `_ADD_WEAPON_OBJECT_COMPONENTS`). The game reads as many items as the count
says, each as far apart as the item size says, from what the resource gave. Every `Any*` cell
whose accesses (`anyptr-scan.txt`) are a dword at `+0x08` and reads at `+0x28` was checked with
the field tracer: in each the count bounds an indexed read of the items (`_SC_INBOX_MARK_MESSAGES`
by hand: `+0x4C1C3DD` passes `+0x28` and the count to `+0x323EA80`). Of the 40 not yet refused, 39 are
refused now (test `the_script_array_object_readers_are_refused`), and
`_DOES_VEHICLE_MODEL_HAVE_ALL_TAGS.tags` is retyped `Any*` (was `Any`): `DATABINDING_ADD_DATA_BOOL_FROM_PATH`, `REQUEST_STREAMED_TEXTURE_DICT`, `_ADD_BLACKBOARD_DATA_ARRAY`, `_ADD_SCRIPT_AREA_LINKS`, `_ARE_PED_MELEE_ACTION_DISABLE_FLAGS_SET`, `_ARE_PED_TARGET_ACTION_DISABLE_FLAGS_SET`, `_BAKE_VEHICLE_SETUP_FROM_DATA`, `_CREATE_LOCALIZED_TEXT_WITH_ARGS`, `_DATABINDING_ADD_DATA_CONTAINER_FROM_PATH_BY_HASH`, `_DOES_VEHICLE_HAVE_ALL_TAGS`, `_DOES_VEHICLE_HAVE_ANY_TAG`, `_DOES_VEHICLE_MODEL_HAVE_ALL_TAGS`, `_DOES_VOLUME_EXIST_IN_AREA`, `_ENABLE_PED_CONVERSE_ALLOWED_AREAS`, `_ENABLE_PED_CONVERSE_ALLOWED_VOLUMES`, `_ENABLE_PED_CONVERSE_BLOCKED_AREAS`, `_ENABLE_PED_CONVERSE_BLOCKED_VOLUMES`, `_GET_MAX_AMMO_IN_CLIP_WITH_COMPONENTS`, `_GET_MOD_ITEMS_FOR_SLOT`, `_GET_PRESET_MODELS_WITH_ALL_TAGS`, `_INVENTORY_LOOKUP_ITEMS_ASYNC`, `_ITEMDATABASE_GET_BUNDLE_ITEM_COUNT`, `_ITEMDATABASE_GET_BUNDLE_ITEM_INFO`, `_LINK_ENTITIES_TO_ROBBERY_SITE`, `_PREFETCH_STREAMING_ASSETS`, `_REGISTER_MODELS_LOADED_CALLBACK`, `_REMOVE_WEAPON_OBJECT_COMPONENTS`, `_REQUEST_PED_ATTACH_SLOT_PROPS_VISIBILITY`, `_REQUEST_TEXTURE_DICTS_ASYNC`, `_RESET_ATTACH_SLOT_PROPS_VISIBILITY`, `_RESET_CARRIABLE_PROPS_VISIBILITY`, `_RESET_SPECIFIC_PERSCHAR_DIRT_ZONES`, `_RESOLVE_OUTFIT_COLLECTION_FROM_PED`, `_SC_INBOX_MARK_MESSAGES`, `_SET_EFFECTS_PREVIEW_FOR_ITEMS`, `_SET_PED_MELEE_ACTION_DISABLE_MASK`, `_SET_VEHICLE_TYPES_SUPPRESSED`, `_TRIGGER_ROBBERY_ALERT_PEDS`, `_TRY_GET_MATCHING_DISPLAY_MEDIA_WITH_FILTER`. `_ADD_WEAPON_OBJECT_COMPONENTS` stays
callable: the framework names it (its attachment list, `romevi_game` `attachments.rs`) and the
framework's names must not be refused (client test
`every_native_the_framework_names_is_found_once_as_the_entry_a_search_gives`). Its handler takes
at most 0x28 items, but the item size is still the buffer's, so a resource's list can make it
read up to 0x28 dwords anywhere: **for the coordinator**, a refusal that applies to resources
only (the framework calls it raw) would close it.

Not done here (a lead): 167 natives reach the script array maker `+0xAEB590` or the array store
`+0x14A2360` (`reach.py`; the list is in the work log's tools, `sa-writers.txt`). The store itself
only writes the new array's address into the cell (and marks the heap card when the cell is in
the script heap), which a plain buffer takes; the risk is in workers that first read the array
already in the cell (as `_GET_ALL_TYPES_OF_KIT` does) or that find the running program with no
null check (as `_GET_KIT_ENTRIES_FOR_MODEL` does). Each needs its worker read.

**Names and types.**

| Natives | Parameter | Evidence |
|---|---|---|
| `SET_PORTAL_SETTINGS_OVERRIDE`, `_REMOVE_PORTAL_SETTINGS_SPECIFIC_OVERRIDE` | `settings:Hash` (was `i1:int`); `portal` retyped `Hash` | `+0x1DF5350` looks both cells up as audio objects of type `0x96` (`+0x4E7E0F0`, the audio object store by name hash); `+0x4851BD0` looks cell 1 up the same way and uses cell 0 as a hash map key |
| `_DISABLE_CAM_ATTACHMENT` | `cam` (was `i0`) | `+0x3CE3BD0`: the lookup `+0xA0F4B0` the two `_CAM_ATTACH_TO_ENTITY_*` natives' `cam` reaches, then frees the attachment at `+0xD0` |
| `_INVENTORY_GET_MISSION_INVENTORY_ID` | `inventoryId` (was `i0`) | `+0x3EA75A0`: -1 unless `+0x4FD5F10` (reached by `_INVENTORY_IS_SCRIPT_INVENTORY_ID.inventoryId`) holds; the cell itself when `+0x13F4AB0` (`_INVENTORY_IS_RESERVED_INVENTORY_ID`) holds |
| `_ANIMPOSTFX_SET_TARGET_ENTITY` | `effect:Hash` (was `i0:int`) | the effect lookup `+0x28DFCD0`/`+0x28DFD70` of the eight `effect`/`effectName` natives |
| `_GET_ROLE_ITEMS_IN_INVENTORY`, `_INVENTORY_TRY_GET_ITEMS_BY_PATHSET`, `_INVENTORY_TRY_GET_ITEMS_BY_PATHSET_DEEP` | `slotId` (were `i2`, `i1`, `i1`) | the sorted 32-byte table search `+0x3338D40` (keys compared unsigned) that `_GET_ALL_INVENTORY_ITEMS_FOR_SLOT.slotId` reaches; `_GET_ITEM_ROLE_MAX_LEVEL_COUNT`'s role cell reaches it too, so the name follows the native named for a slot |
| `_GET_RECOGNITION_VALUE_FOR_PED_KIT` | `kit:Hash` (was `i1:int`) | the kit store lookup `+0x65FB0` (24 kit cells reach it) |
| `_ADD_CONTENT_COLLECTION_ITEM_FLAG` | `flag` (was `i2`) | `+0x2B356E0`, as `_SIGNAL_CONTENT_COLLECTION_ITEM_WITH_FLAG.flag` |
| `_IS_STATE_FLAG_OF_COMPOUND_SET` | `flag` (was `i1`; its 0..31 limit of batch 42 is by position and stays) | `+0x2AFA820`, as `_SET_STATE_FLAG_OF_COMPOUND.flag` |
| `_REGISTER_SCRIPT_AREA_ENTITY_TRIGGER` | `area` (was `i2`) | `+0x3C1DF70` looks cell 2 up in the area store (`+0x13975D0`); cells 0 and 1 are stored at `+4` and `+8` of the trigger's key (after the running script's id at `+0`), the same key `_UNREGISTER_SCRIPT_AREA_ENTITY_TRIGGER_BY_HASH` builds from its cells 0 and 1 (`+0x3C1C310`). So cell 0's name `scriptArea` (here and in that native, `_UNREGISTER_SCRIPT_AREA_ENTITY_TRIGGERS`) is not the area: left until the key is understood |
| `_TELEMETRY_CREATE_UNIQUE_ID`, `_TRY_TO_CLAIM_PERSCHAR_OWNERSHIP` | `threadId` (were `i0`, `i1`) | `+0x54BFED0` finds the thread by id (`+0x4F61F30`, as `IS_THREAD_ACTIVE.threadId`) and reads its `+0x348` |
| `_CREATE_PED_VARIANT`, `_CREATE_ASYNC_PED_INSIDE_VEHICLE` | `dataItem` (were `i0`, `i1`) | the data item lookup `+0x1A3430` (batch 44) |
| `_CREATE_PED_POPULATION_SET` | `populationSet:Hash` (was `i0:int`) | `+0x6DFD70` searches the registry at `+0xA9EC8E0` with `+0x52AFEF0`, the registry `_GET_POPULATION_SET_MODEL_AT_INDEX.populationSet` reaches (`+0x581F030`) |
| `_REMOVE_AMBIENT_PEDS_IN_VOLUME`, `_SET_AMBIENT_PED_FILTER` (`i3`, `i4`), `ADD_AMBIENT_SPAWN_RESTRICTION` (`i4`, `i5`), `_ADD_AMBIENT_AVOIDANCE_RESTRICTION` (`p4`, `p5`) | `populationSet:Hash`, `secondPopulationSet:Hash` | the first goes to `+0x1742D90`, the second to `+0x1742BA0`: each looks its cell up in the same population set registry (`+0xA9EC8E0`) and fills one of two filters (`+0x1B9E5C0` at `+0x40`, `+0x1F7B6E0` at `+0x58`). What tells the two filters apart is not known: `secondPopulationSet` is a name from the order, not from evidence |
| `TASK_USE_SCENARIO_POINT` | `scenarioHash` (was `p6`) | the scenario type lookup `+0x3D5620` (`scenarioHash` 3, `scenarioType` 2) |
| `_TASK_GO_TO_ENTITY_AND_AIM_AT_HATED_ENTITIES_NEAR_COORD` | `targetRadius` (was `f3`) | `xmm3` of the go-to-and-aim builder `+0x4B5B0E0`, `targetRadius` in three natives |
| `SET_VEHICLE_BRAKE` | `value` (was `f1`) | `xmm1` of `+0x4EC2E30`, the vehicle control input setter of `SET_VEHICLE_STEER_BIAS.value` |
| `_CLEAR_NAMED_VEHICLE_CONTROL_INPUT`, `_GET_LIGHTS_STATE`, `_SET_LIGHTS_STATE` | `flag:Hash` (were `i1:int`); `_GET_LIGHTS_FLAG.flag` retyped `Hash` | `+0x6BEE0` finds the cell in a swiss table keyed by the value itself (so a name hash) and gives a flag index; `+0x6BD00` refuses an index above 63 |
| `_SET_DETAILED_STORED_VEHICLE_STATE`, `_UPDATE_KEPT_VEHICLE_STATE` | `state` (were `i0`, `i1`) | `+0x1B67140`, as `_GET_STORED_VEHICLE_STATE_DETAILED.state` |
| `GIVE_LOADOUT_TO_PED` | `reasonHash:Hash32` (was `hash2:Hash`) | the four places `_GIVE_WEAPON_COLLECTION_TO_PED.reasonHash` reaches (`+0x19B0140`, `+0x4DD290`, `+0x4DD4E0`, `+0x4DD6D0`) |
| `HAS_VEHICLE_GOT_PROJECTILE_ATTACHED` | `doorId` (was `p3`) | `+0x51F88F0`: the search of the vehicle's 0xC0-byte door entries by `+0x60`, as six `doorId` cells |
| `_IS_WEAPON_SELECTION_DISABLED_FOR_PED` | `weaponHash:Hash` (was `i1:int`) | the weapon lookup `+0x81790` (44 weapon cells) |
| `_GET_ANIM_ITEM_CLIP_DATA`, `_GET_ANIM_ITEM_MOTION_CLIP` | `animItem` (were `i0`) | `+0xFF260` is a shared hash lookup, so the name follows the natives' names and `_GET_ANIM_ITEM_TYPE.animItem` |
| `_SET_WORLD_OBJECTIVE_MARKER` | `location:Hash` (was `i0:int`) | the content location swiss table `+0x2F6A010` (as `_GET_NUM_PERSCHAR_SLOTS_IN_CONTENT_LOCATION.location`) |

Read and left: `_PLAY_VEHICLE_AUDIO_EVENT.i2` (an audio object of type `0xA9`, `+0x4F0F5D`; 0 takes
the vehicle's own: no named cell of that type), the radio/audio BOOLs (`+0x19770A0`, batch 38),
`_GET_MESSAGE_FOR_CHARACTER.i0`, `_SET_LENS_MODEL_OF_CAM.i2`, `_HAS_CAM_SCRIPT_RESOURCE.i0`,
`_SET_WORLD_OBJECTIVE_MARKER.i2`, `KNOCK_OFF_PED_PROP.p3` and the others meeting at `+0x4D9C130`
(the allocator's free), `_REQUEST_POLICE_SPAWN_AT_COORDS.i2` (`+0xFF260`, shared),
`_ADD_CHILD_GOAL_CONTEXT.i1` / `_SUBMIT_LOCATION_REQUEST.i0` (callback registration `+0x55DB994`),
`CLEAR_FLOATING_HELP.i0`, `_REQUEST_SCRIPT_TAG_ENTRY.i1`, the three bullet natives' `p7`,
`APPLY_PED_BLOOD_DAMAGE_BY_ZONE.p1`, `TASK_REACT.p8`, `TASK_GO_TO_COORD_WHILE_AIMING_AT_ENTITY.i5`
(`useNavMesh` / `navFlags` both meet there), and the task builder arguments of `+0x526E340`.

**`GET_CAM_SPLINE_NODE_PHASE`.** Its handler (`+0x3C31830`) turns the cell into an id through
`+0xDC57F0` (-1 or above 7 gives 0, otherwise the dword at `+0xAB42E40 + index*4`, the table of
eight the Bink natives use), then `+0x3A1B630` finds the movie by that id (`+0x51B60` ->
`+0x39CCC50`, the 0x940-byte movie records keyed at `+0x4C8`; the Bink natives reach the same
lookup) and returns `+0x442F530` of it: 0.0 unless the movie's state byte `+0x1C4` is 9 and it
has at least two frames (`+0x208`), else `(current frame - 1) * 100.0 / (frames - 1)` (the
current frame from `+0xC06950`; `100.0` at `+0x6159C58`). So it returns how far a Bink movie has
played, in percent: nothing on the way is a camera or a spline. The name is kept (no evidence of
the real one); the parameter is renamed `binkMovie` (was `index`), as the other Bink natives'
(the batch 44 limit is by position and stays).

### Batch 47: pool handles renamed, a script area worker, a conversation lookup

Read statically on build 1.0.2.1; nothing was run in the game (probe
`natives-probes/50-pool-handle-names`). The pool handle work ("Pool handles" below) listed
parameters whose names hide that they are handles; with its table (`tools/natives/pools.tsv`) on
main they are renamed here, in the table and in `pools.tsv` alike. Each name follows the typed
lookup the handle reaches (the last call of its `pools.tsv` evidence) and the names the other
parameters reaching it carry.

| Natives | Parameter | Evidence |
|---|---|---|
| `IS_PLAYER_CONTROL_ON`, `_GET_PLAYER_HOLD_INPUT_PROGRESS`, `_GET_PLAYER_HOLD_PROGRESS`, `_GET_PLAYER_HOLD_NAMED_INPUT_PROGRESS` (were `player`), `_SET_INTERACTION_FLAG`, `_CLEAR_INTERACTION_FLAG` (were `flag`) | `interaction` | the typed lookup `+0x9E4C35` of the shared handle pool (30 `interaction` and 24 `action` cells reach it); the framework calls `IS_PLAYER_CONTROL_ON` with its own interaction handles (`romevi-client` `gameui`) |
| `_SET_PLAYER_ACTION_LABEL_FOR_HASH`, `_CLEAR_PLAYER_ACTION_LABEL_FOR_HASH` | `action` (was `hash`) | the same lookup `+0x9E4C35`; the name follows the natives' `ACTION` |
| `_GET_PLAYER_GROUP_NUM_ACTIONS`, `_GET_PLAYER_GROUP_OPTION_BY_NAME`, `_GET_PLAYER_GROUP_OPTION_BY_VERB`, `_GET_PLAYER_GROUP_OPTION_FROM_INDEX` | `interactionGroup` (was `group`) | the typed lookup `+0xFE7235` (10 `interactionGroup` cells) |
| `_CREATE_LAW_DISPATCH_RESPONSE_FOR_COORDS` | `itemSet` (was `i3`) | the item set lookup `+0x8BC530` |
| `_REMOVE_AMBIENT_PEDS_IN_VOLUME` | `otherVolume` (was `i5`) | the volume lookup `+0x15A98F0`; what tells it from cell 0 (`volume:Hash`, not a pool handle) is not read: the name only says it is a second volume |
| `_GET_ENTITIES_OF_INTERIOR_ENTITY_SET` | `interior` (was `i0`) | the interior pool, read inline at `+0x3EB2683` |
| `_CREATE_LOCALIZED_TEXT_FROM_INT` | `text` (was `value`) | the localized text pool lookup `+0x37597A0`: the cell is a text handle, not a number to show |
| `GET_ENTITY_ALBEDO` | `area`, `itemSet`, `entityType` (were `i0`, `itemset`, `i2`) | its worker `+0x5BA7A20` calls `+0x1DB0860`, the worker of `_GET_MATCHING_ENTITIES_IN_SCRIPT_AREA`, with the same three cells, the flags 1, no model key and a fixed text (`+0x678D1BB`); it returns the same count. Nothing reads an albedo: the name does not fit the handler, but is kept (no evidence of the real one) |
| `_SET_VOLUME_RESTRICTION_FLAG`, `_RESET_VOLUME_RESTRICTION_FLAG` | `area` (was `volume`) | the cell goes to the script area store `+0x4F1F810` (48 `area` cells reach it), not to a volume |

**`_CREATE_NEW_SCRIPTED_CONVERSATION_WITH_HASH`** (the pool work's lead: `+0x182A1D0`, a 17-bit
slot of the pool at `+0x9EDDC80`, read with no capacity check). The handler (`+0x4C0C4B0`) finds
the conversation root by cell 0 (`+0x2AA5B70`, a map of the conversation manager), returns false
when it is not found, and otherwise either takes an existing conversation of that root
(`+0x2AA6C00`) or makes one (`+0x2AA6350` with cell 1). No path from the handler to `+0x182A1D0`
was found within eight calls and jumps (direct calls and jumps only): the step the pool work saw
is likely a virtual call. Not settled: what value reaches the lookup. Neither cell is used as a
slot before the root is found in the game's own map, so a resource cannot choose the slot
directly through cell 0; cell 1's way into `+0x2AA6350` is not read. Left callable; open.

### Framework-only natives (a resource refusal)

A new flag, `framework-only` (the table's flags column, `traced.tsv`'s flags field), refuses a
native to resources while ROME VI's framework still calls it. `Native::refusal()` (what every
resource path asks: the server's `Native.<Domain>.<NAME>` lookup and `prepare`, the game's
`marshal` of a wire, in-game functions) gives a reason for it; `Native::framework_refusal()`
gives none, and the framework's raw path (`Game::raw` -> `invoke_cells`, cells laid out by the
framework) reads no refusal at all. The framework-names test (`named_tests.rs` in romevi-client)
holds every native the framework names to `framework_refusal() == None`, and a `framework-only`
one to be named only as the first argument of `.raw(`, so the framework never sends it down a
path that refuses it. The reference gives such a native `refused: "framework"`; the natives
pages say "Refused to resources: only the framework calls it".

`_ADD_WEAPON_OBJECT_COMPONENTS` was the first: it reads a script array object through
`components` (count `+0x08`, item size `+0x10`, items `+0x28`, batch 46), which a resource's
buffer would choose, and the framework builds that array itself to put components on weapon
objects (`world/attachments/game.rs`). Test:
`a_framework_only_native_is_refused_to_resources_but_not_to_the_framework`
(`array_limit_tests.rs`: refused by `callable`, `prepare` and `marshal`; the test lists every row
flagged, the natives of the script threads among them).

### Batch 48: natives that read the script array already in their cell (safety)

Read statically on build 1.0.2.1; nothing was run in the game (the refused natives have no probe;
the one retype that stays callable is in `natives-probes/51-script-array-cells`). The lead of
batch 46: the 167 natives reaching the script array maker `+0xAEB590` or the array store
`+0x14A2360` (`sa-writers.txt`), each read for (a) a worker that reads the array the cell already
holds and (b) the running-program lookup with no null check. A scan (`sacheck.py`) walks every
function a native reaches three calls deep and reports, per store `+0x14A2360` or element adder
(`+0xE5EEE0`, `+0x53C7F30`), whether the cell's first access after its pointer is loaded is a
read (the old array) or a write (a new array stored first, by a plain store or by the store
call); `saverify.py` maps the register back to the handler's cell; the rest were read by hand.

**(a) Readers: 61 natives refused.** Two shapes, both from a buffer a resource gives:

- *Append* (`_GET_ALL_TYPES_OF_KIT`'s shape): `[cell]` is loaded and its count `+0x08` compared
  with its capacity `+0x0C` with no null test. A zeroed buffer faults at once.
- *Reuse* (`_QUERY_DATA_ITEM_GET_TAGS` `+0x4514990`, `_ROPE_GET_*` `+0x447FC70`, the vehicle and
  weapon item lists at `+0x4AAxxxx`/`+0x4ABxxxx`): `[cell]` is null-tested; when it is not null and
  its capacity `+0x0C` holds the new count, the game writes the count to `[cell]+0x08` and the
  items into that array instead of making one. A zeroed buffer takes the safe branch, but a text
  given for the `Any*` puts its own bytes in `[cell]` (the call layer copies a string into the
  pointer's buffer), so a resource would choose where the game writes.

Refused with the array in an `Any*` cell (57): `_FIND_CLOSEST_LOCATIONS_OF_TYPE`, `_FIND_CLOSEST_LOCATIONS_OF_TYPE_WITH_FLAGS`, `_GET_ALL_INVENTORY_ITEMS_FOR_SLOT`, `_GET_ALL_STORED_VEHICLE_STATES`, `_GET_ALL_VALUES_FOR_PLAYER_CHARACTER_CATEGORY`, `_GET_ALL_VEHICLE_MODEL_TAGS`, `_GET_ALL_VEHICLE_PARTS_IN_GROUP`, `_GET_ALL_VEHICLE_TAGS`, `_GET_ALL_ZONES_OF_TYPE_AT_COORD`, `_GET_AMMO_TYPES_FOR_WEAPON_ITEM`, `_GET_AMMO_TYPES_FOR_WEAPON_TYPE`, `_GET_AVAILABLE_LOCAL_PHOTOS`, `_GET_AVAILABLE_VEHICLE_WEAPONS_FOR_PED`, `_GET_EQUIPPED_ITEM_KIT_DATA_FOR_OUTFIT_COLLECTION`, `_GET_GAME_MODE_CONFIG_HASHES`, `_GET_GARMENT_CATEGORY_AND_CONFLICTS`, `_GET_IDENTIFIERS_OF_KIT_ATTRIBUTE`, `_GET_INBOX_REWARDS`, `_GET_INCLUDED_ITEMS_OF_KIT`, `_GET_INVENTORY_ITEMS_OF_VEHICLE`, `_GET_KIT_PROPERTY_VALUES`, `_GET_LAST_COMPLETED_SORTED_LIST_OF_PHOTOS`, `_GET_MAX_AMMO_IN_CLIP_FOR_ITEM`, `_GET_MODEL_ITEMS`, `_GET_MODEL_ITEM_KEYS`, `_GET_MODIFICATIONS_OF_WEAPON_ITEM`, `_GET_MODIFIER_ITEM_KEYS`, `_GET_MODIFIER_KEYS_OF_OBJECT`, `_GET_MODIFIER_KEYS_OF_WEAPON`, `_GET_MODIFIER_TAGS`, `_GET_MOD_ITEMS_IN_SLOT_ON_VEHICLE`, `_GET_MOD_ITEMS_ON_VEHICLE`, `_GET_MOD_KIT_ITEMS`, `_GET_MOD_SLOTS_FOR_VEHICLE`, `_GET_POSSIBLE_PRESETS_FOR_VEHICLE`, `_GET_POSSIBLE_PRESETS_FOR_VEHICLE_ITEM`, `_GET_PREDEFINED_WEAPON_AMMO_ITEMS`, `_GET_RADAR_BLIPS_BY_CATEGORY`, `_GET_ROAD_SPAWN_SEARCH_RESULTS`, `_GET_ROLE_ITEMS_IN_INVENTORY`, `_GET_SHOP_TYPES_FOR_MOD_ITEM`, `_GET_SHOP_TYPES_FOR_VEHICLE_ITEM`, `_GET_SHOP_VEHICLE_PRESETS`, `_GET_VEHICLE_CHILD_MOD_ITEMS`, `_GET_VEHICLE_MODEL_SLOT_ITEMS`, `_INVENTORY_GET_INVENTORY_ITEM_COMPATIBLE_SLOTS`, `_INVENTORY_GET_INVENTORY_ITEM_FIT_SLOT`, `_QUERY_DATA_ITEM_GET_TAGS`, `_ROPE_GET_ENTITY_ROPES`, `_ROPE_GET_WORLD_ROPES`, `_SC_INBOX_ADD_CATEGORY_HASHES_TO_LIST`, `_SC_INBOX_RETRIEVE_MESSAGE_ITEMS`, `_STATUS_OF_LOAD_ALL_GALLERY_PHOTOS`, `_TALLY_GET_COLLECTABLES_IN_GROUP`, `_TRY_GET_LOCATION_MEDIA_INFO`, `_TRY_GET_MATCHING_DISPLAY_MEDIA`, `_TUTORIAL_GET_DATA`.

Four more take the **array object itself in a one-cell `Any`**, now typed `Any*` (cell 1 each:
the handler's qword load followed into the worker, `anyarr.py`): `_DOES_VEHICLE_MODEL_HAVE_ANY_TAG.tags`
(`+0x213D1E0`: count `+0x08`, item size `+0x10`, items from `+0x28`, no null test, as batch 46's
`_DOES_VEHICLE_MODEL_HAVE_ALL_TAGS`), `ITEMDATABASE_FILLOUT_ACQUIRE_COST.any1` (`+0x3E9EE30`: the
items of `[cell]` from `+0x28` by the item size `+0x10`), `_ITEMDATABASE_GET_ITEM_SUBSETS.any1` and
`_ITEMDATABASE_GET_ITEM_SUBSET_ENTRIES.any1` (`+0x3E9B500`/`+0x3E9B7A0`: null-tested, then the count
`+0x08` and the element adder). A one-cell `Any` cannot hold an address a resource chose (the
memory check refuses numbers pointing into memory in use), so these could only fault.

Retyped on refused rows because the cell is read as an address (`Any` -> `Any*`):
`_GET_POSSIBLE_PRESETS_FOR_VEHICLE_ITEM.any1` (count `+0x08`, size `+0x10` of the cell's object),
`_GET_PREDEFINED_WEAPON_AMMO_ITEMS.any1` (the reuse shape at `+0x4AADF40`),
`_TUTORIAL_GET_DATA.outData`, `_TRY_GET_LOCATION_MEDIA_INFO.outInfo` (stores through the cell).
`_GET_MODIFIER_KEYS_OF_WEAPON` lost its `guid` layout (`in10`, batch 36): a refused native has none.

Read and left: `_GET_PED_CRIMES_ENTRY` (the scan's hit reads a local of the worker, `+0x2081F90`
`[rsp+0x80]`; the cell only gets a new array), `_REPORT_PED_CRIME_WITH_ID.any1` (an `Any*` struct:
`+0x08` dword, `+0x0C` qword, `+0x3C` float, not an array), and `anyarr.py`'s other hits, which are
registers reused for something else (`_CHECK_LOOT_TABLE_FOR_ENTITY`, `_START_NEW_SCRIPT_WITH_DELEGATE`,
`_INVOKE_SCRIPT_THREAD_METHOD`, `_SYNC_GET_DATA_AS_OBJECT_OF_TYPE`, `_GET_ALL_ENTITIES_WITH_TAG`),
task-token cells, or the out structs of the lead below.

**`_GET_ELEMENTS_OF_OUTFIT.any1` -> `outElements:Any*`** (stays callable): cell 1 is loaded whole
and handed to `+0x3EB2840`, which stores a new array into it first (`mov [rbp], rax` after
`+0xAEB590`) and then fills that array. As an `Any` it was a number the game wrote to, which
could only fault; as `Any*` the call layer gives it a buffer. The name is inferred from the
native's name and the store, not proven by a script.

**(b) The running-program lookup: not refused.** `+0x4F61F00` gives the id of the script thread
whose scope the game is in and `+0x4F61F30` finds that thread (the framework uses both:
`romevi-game` `script.rs`, `CURRENT_THREAD_ID`, `LOOKUP_THREAD`). Every native ROME VI runs, the
framework's and every resource's, runs inside the framework's own script thread's scope
(`script::within` checks the game switched to that thread before the body runs), so the lookup
finds that thread and the missing null test is never reached. 62 natives make arrays with only
this unchecked lookup (`sa-ponly.txt`) and 42 only store a new array into their cell
(`sa-plain.txt`; `GET_PED_NEARBY_VEHICLES` and `GET_PED_NEARBY_PEDS` among them): all stay
callable. What they leave in a buffer is a script array's address, nothing a resource can read.
The kit natives refused for this lookup in "Kit listings" stay refused (they have other reasons).

**Lead (not done): one-cell `Any` parameters the game uses as an address.** `anyarr.py` also
shows out structs typed `Any` that the game writes through (`_SIMULATED_ROUTE_GET_COORD_AND_DIRECTION.outCoords`,
`_TRY_GET_DATA_FOR_LOCATION.outData`, `_TRY_GET_LOCATION_DISPLAY_INFO.outInfo`, `_GET_SCRIPT_AREA_INFO.outInfo`,
`_ITEMDATABASE_GET_ITEM_SHOP_COST.any2`, `_ITEMDATABASE_GET_ITEM_SHOP_OVERRIDE_INFO.any2`,
`_GET_POSITION_ALONG_ROUTE.any3` with an aligned 16-byte store): a resource can only make them
fault today; each becomes `Any*` once `verify_outs.py` has checked its accesses.

**For the coordinator:** an `Any*` without a layout takes a text, and the text's bytes become the
buffer's first cells. Any native that reads an address out of its buffer (not only the script
array readers above) can be handed one made of ASCII bytes and the zero padding after them.
Refusing strings for `Any*` parameters that are not text buffers would close the whole class.

**`_CREATE_NEW_SCRIPTED_CONVERSATION_WITH_HASH`** (batch 47's lead, settled for safety): its
maker `+0x2AA6350(manager, &convoRoot, &foundRoot, i1)` gives up when the manager holds 0x24 (36)
conversations (`+0xB78`), else allocates one and hands cell 1 to `+0x2A96310`, which stores it at
conversation `+0x198` beside the root (`+0x188`) and the found root (`+0x18C`). Its only reader
is `+0x2A9AA80`, which gives a 32-bit value from the conversation's record (`+0x108`: `+0x4C`,
then `+0x50`), else from its lines (`+0x34`/`+0x38` of each line's `+0xA8`), else cell 1; the
value goes to `+0x8B2630`, which resolves it through a store lookup of type 0xEF (`+0x5086440`).
The slot lookup `+0x182A1D0` the pool work named is reached through the conversation's update
(`+0x2A935E0` -> `+0x2A939C0` -> `+0x182A190`) with the conversation's own `+0x210`, an index into
a 13-entry table, not cell 1: no resource value reaches the slot. What cell 1 is (by its place, a
default key the lines can override) is not proven: the name stays `i1`, the row stays callable.

### Batch 49: conversation ids, conversation callbacks, entity trigger keys

Read statically on build 1.0.2.1; nothing was run in the game (probe
`natives-probes/52-conversations-and-triggers`).

| Natives | Parameter | Evidence |
|---|---|---|
| `_GET_SCRIPTED_CONVERSATION_IS_NEAR_END`, `_SET_CONVERSATION_SINGLE_LINE`, `_SET_CONVERSATION_PARTICIPANT_VEHICLE`, `_SET_USE_NULL_CONV_PED_FOR_VOICE` (were `i0`), `SET_ENTITY_FOR_NULL_CONV_PED`, `SET_POSITION_FOR_NULL_CONV_PED` (were `p0`), `ADD_PED_TO_CONVERSATION` (was `index`) | `conversationId` | each worker puts cell 0 in a dword on its stack and hands its address to the conversation manager's lookup `+0x2AA6C00` (manager `[+0xAB739C0]`), the lookup 27 natives reach with a cell named `conversationId` (`convoRoot` in three: the same key) |
| `_REMOVE_CONVERSATION_CALLBACK` | `callbackId` (was `i1`) | -1 returns false at once (`+0x4C047F0`); else the conversation's listener list (`+0x130`, `+0x199CD20`) drops every listener whose id at `+0x14` equals the cell. `_ADD_CONVERSATION_CALLBACK` returns an int, -1 when it adds none. The name is inferred from that compare |
| `_REGISTER_SCRIPT_AREA_ENTITY_TRIGGER`, `_UNREGISTER_SCRIPT_AREA_ENTITY_TRIGGER_BY_HASH` (were `scriptArea`, `i1`), `_UNREGISTER_SCRIPT_AREA_ENTITY_TRIGGERS` (was `scriptArea`) | `triggerGroup`, `triggerId` | the trigger key is 12 bytes: the running script's id (`+0x4F61E80`), cell 0, cell 1 (`+0x3C1DF70`, `+0x3C1C310`). `_UNREGISTER_SCRIPT_AREA_ENTITY_TRIGGERS` builds it with cell 1 = 0 and asks `+0x2B00F10` to match cell 0 alone (`dl` = 1), so cell 0 groups triggers and cell 1 tells them apart; neither is looked up as an area (the area is `_REGISTER_SCRIPT_AREA_ENTITY_TRIGGER.area`, cell 2). The names are inferred from the key's shape; no script constant was found for either cell (`lit1.py`) |

Read and left: the script area event triggers (`_SET_/_CLEAR_SCRIPT_AREA_EVENT_TRIGGER`,
`_IS_SCRIPT_AREA_EVENT_TRIGGER_ACTIVE`, `_UNREGISTER_SCRIPT_AREA_EVENT_TRIGGER_FOR_*`): their cell 0
does go to the area store (`+0x2082C70` then `+0x4F93D60` kind 0x9C, or `+0x52005B0(0x9C)`), so
`scriptArea` stays; `_CLEAR_DIALOGUE_HISTORY.i0` reaches `+0x2AA7230`, not the lookup above (not
read further); `INTERRUPT_CONVERSATION.i0` (cells passed on the stack, not followed).

### Batch 50: out structs the game wrote through a one-cell `Any`

Read statically on build 1.0.2.1; nothing was run in the game (probe `natives-probes/53-out-structs`).
Each cell was a one-cell `Any`: the game wrote its result to the number a resource gave, which the
call layer cuts to 32 bits where nothing is mapped, so every call ended the game. As pointers the
call layer gives each a buffer of its own. Accesses from `verify_outs.py` (depth 6) unless said.

| Native | Parameter | Evidence |
|---|---|---|
| `_SIMULATED_ROUTE_GET_COORD_AND_DIRECTION` | `outCoords`, `outDirection` (`Any` -> `Vector3*`) | `+0x447E680` keeps both pointers in a closure for `+0x29509D0` (read by hand): 16-byte aligned stores (`vmovaps`) of a route point and of the direction from `+0xE4FDC0`, nothing when the route has fewer than two points |
| `_GET_POSITION_ALONG_ROUTE` | `outDirection` (was `any3:Any`, now `Vector3*`) | `+0x4AAE630` hands cell 3 to `+0x55B0E10` as its 7th argument: zeroed, then a 16-byte store of the segment's direction turned by a fixed angle with z = 0 (`vmovaps`). The name is inferred from that and from the native above |
| `_GET_SCRIPT_AREA_INFO` | `outInfo` (`Any` -> `Any*`) | writes 46 bytes from offset 0 (a 16-byte `vmovaps` first, so the buffer must be 16-aligned: it is) |
| `_TRY_GET_DATA_FOR_LOCATION` | `outData` (`Any` -> `Any*`) | writes 16 bytes from offset 0 |
| `_TRY_GET_LOCATION_DISPLAY_INFO` | `outInfo` (`Any` -> `Any*`) | writes 24 bytes from offset 0; two indirect calls get the pointer (not followed; a buffer holds 512 bytes) |
| `_ITEMDATABASE_GET_ITEM_SHOP_COST` | `outCost` (was `any2:Any`, now `Any*`) | `+0x1906B90`/`+0x1907000` write 32 bytes from offset 0 (qwords at 0, 16, 24, a dword at 8). The name is inferred from the native's name |
| `_ITEMDATABASE_GET_ITEM_SHOP_OVERRIDE_INFO` | `outInfo` (was `any2:Any`, now `Any*`) | `+0x3E9B9E0` writes 24 bytes from offset 0. The name is inferred from the native's name |

Read and left (the rest of `anyarr.py`'s hits, followed with `verify_outs.py`): no access through
the cell for `_GET_SCRIPT_TYPE_FROM_ID.scriptId`, `_GET_ALL_ENTITIES_WITH_TAG.any1`,
`_SYNC_GET_DATA_AS_OBJECT_OF_TYPE.any1` (compared as a key in a map, `+0xC2766D`),
`_CHECK_LOOT_TABLE_FOR_ENTITY.any0`, the five cancel tokens and `_REGISTER_REPLICATED_OBJECT_ASYNC.any3`
(kept by value); `anyarr.py`'s hits there are registers reused. `_EVENTS_UI_NOTIFY_FIELD_CHANGED_BY_HASH.any1`,
`_INVOKE_SCRIPT_THREAD_METHOD.any2`, `_START_NEW_SCRIPT_WITH_DELEGATE.any1`,
`_INVENTORY_TRANSFER_ITEM.any3` and `_REPORT_PED_CRIME_WITH_ID.any2` go past the depth or into a
kept copy: not settled.

### Batch 51: text for pointer parameters, the Qbox rows

Read statically on build 1.0.2.1; nothing was run in the game (probe `natives-probes/54-text-and-sounds`).

**Which pointer cells the game reads as text.** Until now the call layer handed a string given for a
pointer parameter without a layout (`Any*`, `int*`, ...) over as its characters, so a native that
reads a field of its buffer as an address read one made of letters. Every `Any*` (757) and
one-cell `Any` (207) cell of the table, refused natives included, was followed from the handler's
load 6 to 8 calls deep (the layout audit's tracer) three ways:

1. accesses through the cell: a byte read at offset 0 with the pointer walked or indexed (a C
   string reader), and the script string idiom (`test byte [p+0x14], 4`). 7 allowed cells read a
   byte at 0; each is a field of a struct read beside others (`_ROPE_*` attachment and key blocks,
   `_INVENTORY_USE_MISSION_INVENTORY.ref1`, `_SET_PLAYER_LEAD_AND_CONVERSE_TARGET.ref2`, the two
   `_TRY_GET_LOCATION_*FLAGS` outputs), none walks it. The idiom only in `_PARSEDDATA_GET_SUBNODES`
   (refused: a script array);
2. the cell handed to a function a `ScriptString` handler hands its characters to (the 29
   handlers' first callees): 4 hits, all output buffers in the second argument
   (`_STRING_TO_TEXT_LABEL.outText`, the three `NETWORK_HANDLE_FROM_*` handles);
3. the cell handed to an imported C library function (a one-`jmp [rip]` thunk, the import's name
   from the image's import table): `strlen` gets **`_TEXT_LABEL_TO_STRING`'s cell 0** (and the
   characters of the two script string natives that copy text); every other hit is `memcpy`
   into or out of a struct or an output buffer. `_STRING_TO_TEXT_LABEL.outText` is the `memcpy`
   destination (`+0x3E94F90`: `strlen` of the script string's characters, the length cut to
   `bufferSize - 1`, `memcpy`, a NUL): written only.

The tracer cannot see through `strlen` itself (an import whose body dispatches on the CPU with an
indirect jump), which is why the first way missed `_TEXT_LABEL_TO_STRING`; the third way is the
one that finds a C string reader.

| Native | Change | Evidence |
|---|---|---|
| `_TEXT_LABEL_TO_STRING` (`+0x3E928F0`) | `ref0:Any*` -> `text:const char*`; returns `ScriptString` (was `Any`) | the handler hands cell 0 to `+0x3E94D90`: 0 stays 0, else `strlen` (`+0x5F407F0`, the import) and the script string constructor `+0x6B19E0(chars, len, 0)`; the object's address is the result. Cell 1 is not read (`unused1`). The name `text` is inferred; it does no text table lookup |

Decision (coordinator's, 2026-12-21): a string for any pointer parameter is refused, in `prepare`
(the server) and in `marshal` (the game), with "a Native.Struct, Native.Out(kind) or nil, never a
string or an address". Text goes to `ScriptString` (the script string object) and `const char*`
(the characters and a NUL, at most 4,096 bytes, no NUL inside, in the call's scratch). One-cell
`Any` cells keep taking a string (none is read as text either: see the open list below).

What depended on it: nothing. The framework's calls give no string to a pointer (its pointer
arguments are structs, `Native.Out` or raw cells it lays out itself); no example, guide or API
file does. The call scratch shrank with it: a pointer without a layout no longer needs room for a
4,096-byte text, so the largest call is 29,424 bytes (`VI_GIVE_ITEM_TO_PED_ASYNC`: seven one-cell
`Any` cells that may each be a text) and `SCRATCH_BYTES` went from 64 KiB to 32 KiB (the test
keeps it at most twice the largest call).

Found on the way, for the coordinator: the framework's objective line (`romevi-client`
`gameui/mod.rs`, `UILOG_SET_CACHED_OBJECTIVE`) passes the localized text `_CREATE_LOCALIZED_TEXT`
returned as a number to `any0:Any*` (typed `Any*` in batch 16: the handler keeps it as a script
reference). A pointer parameter takes no number, so the call is refused since batch 16; the
framework's raw path (`Game::raw`) would carry it.

**The Qbox rows** (`plans/QBOX-NATIVES-GAPS.md`, the Qbox natives research; its evidence, checked
here where said):

| Native | Change | Evidence |
|---|---|---|
| `GET_VEHICLE_CLASS` | returns `int` (was `Hash`); confidence `traced` | worker `+0x4AAC1F0`: `byte [model info + 0x3DA] & 0x1F`, 0 for an invalid vehicle; the game's scripts compare the result with 1 to 29 (the game's `eVehicleClass`: 13 cycles, 14 boats, 15 helicopters, 16 planes, 8 motorcycles; not GTA V's numbers) |
| `GET_VEHICLE_CLASS_FROM_NAME` | returns `int` (was `Hash`) | worker `+0x4AAC230`: the model lookup `+0xBF810`, then the same byte |
| `_SET_RADAR_CONFIG_TYPE` | `type:int` -> `configType:Hash` | read here: `+0x22DDD10` binary-searches the value in the minimap manager's table (`+0x48`, count u16 `+0x50`, 72-byte entries keyed by a dword); the scripts pass `0xEEC15169`, `0x94EA8DB1`, `0xE85AA1B0`, `0x2A281ECB` |
| `_AUDIO_SOUND_SET_CREATE` | `i0:int` -> `soundSetName:Hash`; returns the set's slot | read here: `+0x4C0F6E0` compares the value with the hash of each of 4 set slots, else takes a free one (-1 when none) |
| `_AUDIO_SOUND_SET_SOUND_CREATE` | `i1:int` -> `soundName:Hash`; returns the sound's slot | read here: `+0x4C0F600` bounds `soundSet` by 4 (`cmp edi, 4`) and hands the value to `+0x48634D0`, which compares it with the dword at `+0x10` of each 128-byte sound slot |
| `_AUDIO_SOUND_SET_SOUND_PLAY_FRONTEND`, `_SOUND_STOP`, `_SOUND_CLEANUP`, `_SOUND_SET_ENTITY`, `_SOUND_SET_TRACKED_ENTITY`, `_SOUND_SET_VARIABLE_FLOAT`, `_SOUND_SET_VARIABLE_INT`, `_SOUND_CHANGE_SOUND` | `soundSet:int` -> `sound:int` (8 natives: the slot `_SOUND_CREATE` returned) | read here: each worker (`+0x4C0F5C0`, `+0x4C0F430`, `+0x4C0F650`, `+0x4C0F570`, `+0x4C0F520`, `+0x4C0F4C0`, `+0x4C0F470`, `+0x4C0F690`) does `shl rax, 7` and `cmp reg, 0x10`: a table of 16 sound slots of 128 bytes, not the 4 set slots; an index of 16 or more picks a spare slot (`cmovb`), so no limit is needed. `_AUDIO_SOUND_SET_CLEANUP` keeps `soundSet` (`cmp esi, 3`). `_SOUND_CHANGE_SOUND.i1` is stored at the slot's `+0x7C`, not where the sound's hash is (`+0x10`): left |
| `PLAY_SOUND` | none (name kept, it comes from the sources) | the handler reads cells 0-1 (ped), 2-3 (position) and 5; the worker `+0x44F22A0` resolves the ped and gives it an event at the position (kind `0x17BEF`, times 1500 and 3000, `+0x3F7E30`): **the ped reacts to a sound at a position; it plays nothing**. Its example says so |
| `CREATE_CAMERA`, `CREATE_CAMERA_WITH_PARAMS` | none (examples) | every camera the game's scripts create uses the type `0x019286A9` (179 calls where the constant shows) |
| `GET_WEAPONTYPE_GROUP` | none (example) | the group hashes the `IS_WEAPON_*` handlers compare with (`GROUP_PISTOL` `0x18D5FA97`, `GROUP_MELEE` `0xD49321D4`, ...): the hash of `GROUP_<NAME>` |

The descriptions of `PLAY_SOUND`, the camera creators, `GET_VEHICLE_CLASS`, the sound-set natives,
`GET_WEAPONTYPE_GROUP` and `_TEXT_LABEL_TO_STRING` are in their examples (the reference shows them
under the native).

### Batch 52: one-cell values the game reads through, the five open cells

Batch 51's scan (`b51/anyread.tsv`, checked with `verify_outs.py --depth 6`) found 38 one-cell
`Any` parameters the game uses as an address: any number but 0 was read or written as memory.
With strings refused for pointers (batch 51), a pointer parameter is only ever a zeroed buffer of
512 bytes, a `Native.Out` or a struct with a layout, so a buffer is safe wherever the game reads
plain fields or a script array whose count it reads first (a zeroed buffer is an empty array).
Each cell was read by hand for that:

| Native | Parameter | Now | Evidence |
|---|---|---|---|
| `_GET_PED_FLAG_FOR_ITEM_INTERACTION` | `outData` | `Any*` | written: 64 bytes |
| `_GET_LAST_END_POINT_OF_ROUTE_IN_GPS_SLOT` | `any2`, `any3` | `Any*` | each written as one 16-byte vector (four floats, not a script `Vector3`) |
| `_GET_LIST_ENTRY_OF_FACTION` | `outEntry` | `Any*` | written: 28 bytes |
| `_INVENTORY_TRY_GET_ITEMS_BY_PATHSET`, `..._DEEP` | `outItems` | `Any*` | written: 8 bytes at `+0` |
| `_FIND_SPAWN_POSITION_FOR_PED` | `outResult` | `Any*` | written: 256 bytes |
| `_GET_CHARGE_REPORT_FOR_PED` | `outReport` | `Any*` | written: 155 bytes from `+8` |
| `_TRY_GET_DISPLAY_MEDIA_INFO` | `outInfo` | `Any*` | written: 32 bytes |
| `_TRY_GET_LOCATION_ASSET` | `outAsset` | `Any*` | written: 64 bytes |
| `NETWORK_HANDLE_FROM_STRING` | `outHandle` | `Any*` | written: 12 bytes (a gamer handle, as batch 42's) |
| `_GET_OBJECT_EFFECT_PARAM_FLOAT` / `_INT` | `outValue` | `float*` / `int*` | one 4-byte write |
| `_GET_SPORTS_PED_DATA` | `outData` | `Any*` | written: 104 bytes |
| `_TAG_GET_TRANSFORM`, `_TAG_TRY_GET_TRANSFORM` | `any2`, `any3` | `Any*` | each written as a 16-byte vector |
| `_TASK_SETUP_ROBBERY_FIXTURE` | `outFixture` | `Any*` | written: 48 bytes |
| `_SET_ENTITY_OWNER` | `owner` | `Any*` | read: a GUID at `+8` (`+0x18CFF61`, null: nothing done), plain fields to `+0x34` |
| `_CREATE_LOCALIZED_TEXT` | `args` (name inferred) | `Any*` | a script array of up to nine text arguments: null or count 0 gives none (`+0x3758B1D`), more than nine are not read (`+0x3758BC7`) |
| `_IS_POINT_IN_AREA_TYPE` | `any0` | `Any*` | read: one 16-byte vector |
| `_CALCULATE_OBJECT_PATH`, `_SET_SPORTS_PED_DATA` | `any1`, `data` | `Any*` | read: plain fields to `+0x68` (`+0x2DADCE0`) |
| `_ADD_BUDDY_AREA` | `area` | `Any*` | read: plain fields to `+0x30` |
| `_CREATE_PED_POPULATION_SET`, `_CREATE_PED_VARIANT`, `_CREATE_PED_WITH_FLAGS` | `any6` | `Any*` | a script array of 32-bit values, null-tested and counted first, at most 16 kept (`+0x115AFB7`-`+0x115AFF7`) |
| `_SET_ATTENTION_TARGETS_FOR_PED` | `targets` | `Any*` | a script array of GUIDs, null-tested and counted first (`+0x4BE3B5C`-`+0x4BE3B76`) |
| `_CREATE_SCRIPT_ARGUMENT_PACKET` | `any0` | `Any*` | a script array, counted first (`+0x29CF3F2`) |
| `_CLEAR_GROUP_POI_INFO` / `_CLEAR_GROUP_POI_STATE` | `any1` | `Any*` / `int*` | read: one 16-byte vector / one int (`+0x2B3C980`) |
| `_TASK_VEHICLE_DOOR_INTERACT`, `_TASK_VEHICLE_ENTRY_INTERACT` | `any1` | `Any*` | read: 96 bytes copied into the task |

The names `outData`, `outItems`, `outResult`, `outReport`, `outAsset`, `outFixture` and `outValue`
say only that the game writes there; what the fields mean is not known.

Refused (`deny`), because no buffer or number makes them safe:

| Native | Why | Evidence |
|---|---|---|
| `_EVENTS_UI_NOTIFY_FIELD_CHANGED`, `_EVENTS_UI_NOTIFY_FIELD_CHANGED_BY_HASH` | the cell is a game object's address: off the UI thread the game looks it up in its own allocator (`+0x1C294F0` -> `+0x133BDA0`), on it the field's listeners get it (`+0x38ADF0`) | `+0x1517F60`, `+0x56B6B10` |
| `_INVOKE_SCRIPT_THREAD_METHOD` | runs method `i1` of the script thread `i0` (any thread, `+0x29CDA40`: the thread's method table at `+0x270`) with `any2` as its one argument (`+0x29CD938`, `+0x51860`): the game's script code may follow it as a reference | `+0x29CD780` |
| `_SET_ENTITY_RENDER_TARGETS` | `i5` sizes a stack block (`i5 * 0x38` bytes, `+0x3C2473D`, stack probe `+0x5647140`) and the item loop runs `i5` times whatever the three arrays hold: a large count overflows the game's stack | `+0x3C24720` |
| `_SUBMIT_SCRIPT_EVENT_TO_THREAD` | `any1` is a game object: the game reads its type from `+0x10` and follows it (`+0x447B53B`-`+0x447B559`); a zeroed buffer is followed to address `0x70` | `+0x447B520` |
| `_FIND_SCRIPT_HANDLER_THREADS` | cells 2 and 3 (the table's `entity`) are an output array the game writes thread ids into with no bound (`+0x16B792A`-`+0x16B7935`), counting in `any3`: an entity's handle would be the address written | `+0x16B7720` |

The five cells batch 50 left open:

- `_REPORT_PED_CRIME_WITH_ID.any2` is `crimeId:Hash64` (name inferred from the native's): the
  game keeps it as 64 bits (`+0x3C1B94A`) and finds an existing crime of the type by comparing it
  with `+0x118` of each entry (`+0x1DC78FA`); a new one gets it (`+0x2AF472A`). Not an address.
  `_GENERATE_WANTED_INCIDENT_ID` returns `Hash64`: `(i0 << 32) | counter` (`+0x2AEDDF0`, the counter
  `+0x2AEDE05`).
- `_INVENTORY_TRANSFER_ITEM.any3` is `quantity:int`: kept at `+0x28` of the transfer request
  (`+0x2EDF4A0`) and subtracted from the item's 64-bit count (`+0x95C876`).
- `_START_NEW_SCRIPT_WITH_DELEGATE.any1` is `argument` (name inferred; the native's other name is
  `_START_NEW_SCRIPT_WITH_ARGS`): the new script's one argument (`+0x2098D3E`). The delegate in
  `any0` (`Any*`) is read first, and a zeroed one starts nothing (`+0x2098CB5`, `+0x2098CC9`), so a
  resource cannot reach the argument. Kept `Any`.
- `_INVOKE_SCRIPT_THREAD_METHOD.any2` and `_EVENTS_UI_NOTIFY_FIELD_CHANGED_BY_HASH.any1`: refused
  above.

`UILOG_SET_CACHED_OBJECTIVE.any0` is `text`: the cell is the text object `_CREATE_LOCALIZED_TEXT`
returns (the handler's write barrier for an object reference, `+0x44CD514`). It stays `Any*`;
the framework, which typed it a number and was refused since batch 16, now calls it on its raw
path with the object.

Lead (not done): the game's write barrier (`cmp` with the managed heap's base, `+0xABCE178`) runs
on a cell's value in 110 natives' handlers (`heap-pointer` in the tracer's records; 95 callable,
listed in `b52/heapcells.txt`; `b52/objrefs.py` also finds it two calls down). The barrier means
the game may keep the address or treat it as a game object. Where it is a struct the game copies
(`TASK_FOLLOW_NAV_MESH_TO_COORD.args`, `PLAY_ENTITY_SCRIPTED_ANIM.args`) a buffer is right; where
the game keeps the address (callbacks, listeners, registered objects) the call's buffer is gone
once the call ends; where the cell is an object (`_SUBMIT_SCRIPT_EVENT_TO_THREAD`) a zeroed buffer
faults. Each needs reading.

### Batch 53: buffers the game keeps, objects it reads from a buffer

Batch 52's lead: `Any*` cells the game treats as an object reference. ROME VI gives every pointer
cell a zeroed scratch buffer that is gone once the call returns, so a native that keeps the
address, or reads an object's type from the buffer's first cell, faults (at once or later).

Tool: `verify_refs.py` (`plans/natives-documentation-tools`) is `verify_outs.py` that also follows
the pointer through the address of the stack slot the game's write barrier spills it to
(`mov [rsp+X], ptr`, `lea rdx, [rsp+X]`, callee `mov r, [rdx]`), reports stores of it into
memory (`keep`) and an 8-byte load of the buffer's first cell followed by a dereference of that
value with no `test` between (`header`). Run over all 634 callable `Any*` cells (depth 6): 43
`header` hits after dropping the handlers' error stubs (`mov [rax], rcx` of the native hash).

**Kept as a script handle (11, refused).** The script handle allocator `+0x196F390` stores its
`rdx` in the thread's handle table (`lock cmpxchg [r8+0x1608]`, a GC root). The cell's own pointer
arrives in `rdx` there (traced, depth 8) for `_ADD_CONVERSATION_CALLBACK`,
`_ADD_RADIO_STATION_CALLBACK`, `_ADD_SCRIPTED_MUSIC_CALLBACK`, `_ADD_SCRIPTED_MUSIC_EVENT_CALLBACK`
(each through `+0x48625D0`, `+0x48624F0`), `_REGISTER_ENTITY_EVENT_HANDLER` and its `_DEFERRED`
form (through `+0x37D3EF0`), `_REGISTER_INTERACTION_CALLBACK` (`+0x37FF820`) and
`_REGISTER_TRACKED_CALLBACK`. The three `_ADD_RADIO_EMITTER_` callback natives
(`STATE`/`TOGGLE`/`TUNE`) reach the same `+0x245FF20` -> `+0x48625D0` -> `+0x48624F0` ->
`+0x196F390` chain with the cell spilled and handed on by address (`+0x4C10510`:
`mov [rsp+0x28], rdx`, `lea r8, [rsp+0x28]`); the tracer lost it at a conditional copy, so these
three are refused by the shared chain, not by a full trace.

**An object's type read from the buffer (21, refused).** Each loads the buffer's first cell (an
object's type pointer in a real call) and reads through it with no null test; the zeroed buffer
makes that address 0:

| Natives | First cell loaded -> read | Reads |
|---|---|---|
| `INVENTORY_COMPARE_GUIDS` | `+0x3EAC866` -> `+0x3EAC873` | `[type+0x10]` = `0xD21B3990DF027728` |
| `_INVENTORY_ADD_ITEM_BY_GUID` | `+0x3EAE9E8` -> `+0x3EAE9F5` | same type |
| `_INVENTORY_COMMIT_BUY_AWARD`, `_COMMIT_ITEMS`, `_COMMIT_ITEM_CHANGE`, `_COMMIT_ITEM_REQUEST` | `+0x3EADF9F`, `+0x3EADC00`, `+0x3EADE5F`, `+0x3EADD1F` | `[type+0x10]`, one type hash each |
| `_INVENTORY_CONSUME_ITEM_REQUEST`, `_CREATE_ITEM_COLLECTION_BY_REQUEST`, `_MOVE_INVENTORY_ITEM`, `_SELL_ITEM` | `+0x3EABFEC`, `+0x3EABEEC`, `+0x3EA6660`, `+0x3EA64CF` | same pattern |
| `_INVENTORY_SET_TRANSACTION_INFO`, `_SPEND_ITEM`, `_SWAP_INVENTORY_ITEM`, `_UNEQUIP_ITEM`, `_USE_STACKABLE_ITEM` | `+0x3EA600B`, `+0x3EA582F`, `+0x3EA5720`, `+0x3EA4C76`, `+0x3EA4A7D` | same pattern |
| `_REGISTER_OBJECT` | `+0x59D4370` -> `+0x59D4373` | `[type+0x18]` (after the container lookup succeeds) |
| `_GET_AREA_DATA_CUSTOM_STRUCT`, `_GET_AREA_DATA_STRUCT_FROM_ARRAY` | `+0x3C1FAB0`, `+0x3C1F0D0` | `[type+0x18]`, a switch on struct type hashes |
| `_GET_FIXTURE_ROBBERY_INFO`, `_SET_FIXTURE_ROBBERY_INFO` | `+0x190FD35`, `+0x446B569` | `[type+0x18]` once any fixture is registered |
| `_ADD_PLAYER_INTERACTIVE_FOCUS_AREA_ON_ENTITY` (`unused4`) | `+0x451AB8A` -> `+0x451AB90` | `[class+0x70]` once the entity is found |

The inventory checks only that the buffer's address is not null (`test rcx, rcx`), never its
first cell. These could become callable with a class layout like the script area shapes'
(`at8,in70,class...` in `structs.toml`), once the classes behind each type hash are read; until
then nothing a resource passes is an object. `_ADD_PLAYER_INTERACTIVE_FOCUS_AREA_ON_ENTITY.unused4`
is used, despite its name.

**Framework only: `_CREATE_MARKER`.** It reads `[[buffer]+0x10]` (`+0x29EB283` -> `+0x29EB286`),
so a resource's zeroed buffer faults. The framework lays the marker object out itself on its raw
path (`romevi-client` `world/marks/game.rs`) and gives resources the markers API.

**Not refused, checked:** the class layouts (`ATTACH_ENTITY_TO_ENTITY_PHYSICALLY.p18`,
`_CONSTRAIN_ENTITY_TO_ENTITY.any1`, `_CREATE_SCRIPT_AREA` / `_SET_SCRIPT_AREA_SHAPE.shape`: ROME VI
writes the first cell); 17 cells where the game first stores a new array into the buffer, then
reads it (the item database `outData` cells, the crime lists, the scenario point lists,
`_GET_DETECTED_ENTITIES`, `_GET_LIST_OF_ONLINE_ITEMS`, `GET_PED_NEARBY_PEDS`/`_VEHICLES`).

**Lead (not done): other kept addresses.** `verify_refs.py` finds a store of the pointer into
memory for 68 more cells (`keep` lines of `b52/heap-refs.txt` and `b52/anyptr-refs.txt`; one,
`_ADD_PLAYER_INTERACTIVE_FOCUS_AREA_ON_ENTITY.unused5`, in a native refused above, and four are
compares it counts as stores): `_SET_RUNNING_SCRIPT_CALLBACK`
into a global (`+0x1E0FE5F`), the `_REGISTER_ON_DOOR_` callbacks, `_REGISTER_INTERACTION_ON_`,
`_UNREGISTER_INTERACTION_` and `_REGISTER_PERSCHAR_OUTFIT_` callbacks, the tag scope callbacks and
others. Many may be stores into a stack block the callee reads; each needs reading.

### Batch 54: rows from the vehicle and world sync plans

The suggestions other agents left for this table (`VEHICLE-AND-ENTITY-SYNC-PLAN.md` section 7,
`WORLD-SYNC-ADDITIONS-PLAN.md` section 8), each checked again here where it changes a call.

- **`IS_VEHICLE_TYRE_BURST`, `SET_VEHICLE_TYRE_BURST`, `SET_VEHICLE_TYRE_FIXED`: `wheelIndex` held to
  0 to 7.** The wheel is taken as a byte (`movzx ecx, sil`, `+0x4AA6BD9`) and indexes the
  eight-entry table of wheel bone ids at `+0x66CEA50` (`+0x4AA6BDD` for the burst test; the
  setters' workers read the same table at `+0x4A9BE67` and `+0x4A9BDC0`) with no compare: 8 to
  11 read the window bones that follow at `+0x66CEA70` (the windows' table, batch 39) and 12 to
  255 the constants after it; the bone id found goes to the bone lookup.
  The test is true when the tyre's health is below `1000.0`, or with `completely` when it is 0
  (`+0x4AA6C04`..`+0x4AA6C22`). The first two are `traced` now; all three name the wheel
  `wheelIndex` (was `wheelID`, `wheelIndex`, `tyreIndex`).
- **`SET_VEHICLE_DIRT_LEVEL`: `dirtLevel` held to 0.0 to 1.0.** `+0x5E8B733` returns without doing
  anything for a value below 0.0 or above `1.0` (the constant at `+0x5FC6ED8`); a resource now gets
  an error naming the range instead of nothing.
- **Names:** `WASH_DECALS_FROM_VEHICLE.p1` -> `washAmount` (subtracted from each decal's strength,
  floor 0, `+0x39DF3A7`); `_SET_VEHICLE_CAN_START_ENGINE.toggle` -> `canStart` (bit 0 of the
  component's `+0x10` is set to its opposite, `+0x4A9E7C0`); `HAS_OBJECT_BEEN_BROKEN.p1` ->
  `includeNotSetUp` (with it true the test is also true while bit 0 of `+0x34` is clear,
  `+0x4C1EBB2`; the name is inferred from that test).
- **Notes, as examples:** `_RESET_VEHICLE_NUMBER_PLATE_TEXT` makes a new random text at the look
  component's `+0x508`; `IS_VEHICLE_WINDOW_INTACT` is false for a window the model lacks
  (`+0x4EC045C`); `SET_VEHICLE_DOOR_BROKEN` takes door types `0x707F` only and does nothing to a
  door already broken off (`+0x4A9E090`); `_SET_ENTITY_FULLY_LOOTED` with false undoes it
  (`+0x5DAAA26`).
- **Not applied:** `BE5AA4907B9D41DC` (`NETWORK_USE_LOGARITHMIC_BLENDING_THIS_FRAME`, alias
  `BREAK_ALL_OBJECT_FRAGMENT_BONES`): the plan proposes the alias as its name in `OBJECT`. The
  worker it names (`+0x4C1D0B0`, the object's fragment instance, tail call `+0x2696E20`) supports
  the alias, but the table takes a native's namespace from its sources only (no `traced.tsv`
  column), and moving it changes the domain resources call it under; left for a batch that adds
  namespace corrections.

### Batch 55: addresses the game keeps in a script handle table

Batch 53's lead. The script handle allocator `+0x196F390` keeps the address in `rdx`; 13 more
functions add an entry the same way (a `lock cmpxchg [reg+0x1608]` on the thread's handle table,
found by its bytes): `+0x16F5F00` (an inlined copy that keeps `[rdx]`), `+0x19AF300`,
`+0x1E7FE60`, `+0x29CCDF0`, `+0x2ED9280`, `+0x31DAAF0`, `+0x381A110`, `+0x3CDFC90`, `+0x3CE7B70`,
`+0x3DDF640`, `+0x3DDF950`, `+0x3EA5930`, `+0x3EA6060`. Each spills the address it keeps to a
stack slot and loads it back for the table (into `r9`: `+0x16F5FD6`, `+0x196F419`, ...). `verify_refs.py`
now also follows `lea reg, [rsp+X]` slots the handler writes the cell into (the interaction,
door, tag scope and outfit natives do: `lea rdx, [rsp+0x20]`, `mov [rdx], rcx`), and run over
the 634 callable `Any*` cells (depth 8) 46 reach a writer with the cell's pointer in the
argument that writer keeps (8 refused in batch 53). The other 38 cells, in 36 natives, are
refused:

| Kept by | Natives |
|---|---|
| `+0x16F5F00` (`[rdx]`) | `_REGISTER_ON_ANY_DOOR_EVENT`, `_REGISTER_ON_DOOR_ENTITY_CHANGED`, `_REGISTER_ON_DOOR_EVENT`, `_REGISTER_ON_DOOR_FLAG_CHANGED`, `_REGISTER_ON_DOOR_OPEN_RATIO_CHANGED`; `_REGISTER_INTERACTION_CANCELLED_CALLBACK`, `_COMPLETION_CALLBACK`, `_END_CALLBACK`, `_ON_TRIGGERED`, `_ON_USE_BEGIN`, `_ON_USE_CHANGED`, `_ON_USE_ENDED` (through `+0x1914D40`); `_REGISTER_PERSCHAR_OUTFIT_CHANGED_CALLBACK`, `_REGISTER_PERSCHAR_OUTFIT_ITEMS_CHANGED_CALLBACK`; `_TAG_ASSIGN_SCOPE_LOADED_CALLBACK`, `_TAG_ASSIGN_SCOPE_SPAWNED_CALLBACK`, `_TAG_UPDATE_SCOPE_ASYNC_WITH_CALLBACK`; `_SET_ACTIVITY_CALLBACK`, `_SET_INSTANCE_CALLBACK`; `_REGISTER_SCRIPT_EVENT_HANDLER`, `_REGISTER_SCRIPT_TIMER`; `_SYNC_TRY_REGISTER_SCREENSHOT_CALLBACK` |
| `+0x196F390` (`rdx`) | `_REGISTER_LAW_RECORD_CALLBACK`, `_REGISTER_LAW_RECORD_UPDATE_CALLBACK`, `_REGISTER_GOAL_CONTEXT_CALLBACKS` (`any1`), `_REGISTER_GLOBAL_SAVE_DATA` (`unused2`), `_REGISTER_SAVE_DATA_STRUCT` and `_REGISTER_SAVE_DATA_WRAPPED` (`unused3`: used, despite the names) |
| `+0x3DDF640` / `+0x3DDF950` (`rdx`; each first reads the thread's `+0x2B0` / `+0x2B4`) | `SETTIMERA` (`value`), `_SET_THIS_SCRIPT_STATE_CALLBACK` |
| `+0x1E7FE60` (`rdx`) | `_REGISTER_GAMEMODE_CALLBACK` |
| `+0x2ED9280` (`r8`) | `_INVENTORY_LISTENER_CREATE` (`ref0`, `ref1`) |
| `+0x31DAAF0` (`r8`) | `_ADD_LISTENER_TO_PED_BLACKBOARD_KEY` (`ref2`) |
| `+0x3EA6060` (`[r8]`) | `_INVENTORY_SET_ITEM_CHANGED_CALLBACK` |
| `+0x3EA5930` (`[rdx]`) | `_INVENTORY_SET_TRANSFER_CALLBACK` (`ref1`; `ref0` is only read) |
| `+0x19AF300` (`[rdx]`, loaded at `+0x19AF400`, kept from `+0x19AF77B`) | `_SERIALIZE_SCRIPT_OBJECT` (`ref0`; by the trace, the path between was not read by hand) |

Also refused: `_SET_RUNNING_SCRIPT_CALLBACK`, which stores the cell's pointer in the global at
`+0x98C17E0` (`+0x1E0FE5F`, with the write barrier's card mark): kept for good.

`SETTIMERA`'s name comes from the sources; a timer that keeps an object is odd, and the name was
not checked here. Left: the 12 other `keep` stores of batch 53's lead (`DECOR_SET_PLAYER_INDEX.ref2`,
`TASK_SWAP_FISHING_BAIT.ref2`, the four `_ADD_PLAYER_INTERACTIVE_FOCUS_` `unused5`,
`_CREATE_COPY_OF_LOCALIZED_TEXT.text`, the tag entity counts' `[rax+r9*8]` store, `_GET_TYPE_HANDLE.ref0`,
`_INVENTORY_CREATE_ITEM_COLLECTION_WITH_FILTER.filter`, `_SET_PLAYER_ACTION_PROMPT_PROFILE.profile`):
stores into an object the game may keep or a block it reads, each to read by hand.

### Batch 56: the attach native's parameters, rotation orders, seat lookups

From here on (the owner's scope of 2026-12-21) only natives that current work needs: the attach
primitive of the player primitives plan (its [G] item on `p9`, `useSoftPinning`, `isPed`,
`vertexIndex`), the seat checks of the runtime hardening plan, and the Qbox port's lists. Read
statically on build 1.0.2.1; nothing was run in the game (probe `natives-probes/59-attach-and-rotation-orders`).

**`ATTACH_ENTITY_TO_ENTITY`** (handler `+0x3C05B90`, worker `+0x3C36900`). Cells: entity 0-1,
target 2-3, `boneIndex` 4, `offset` 5-6, `rotation` 7-8, then one cell each for `p9` (9),
`useSoftPinning` (10), `collision` (11), `isPed` (12) and the last parameter (13); the handler
turns the four BOOLs into bytes (`setne`) and hands everything to the worker.

- The last parameter is the **rotation order** (was `vertexIndex`): `movsxd rax, r14d`, `shl rax, 5`
  (`+0x3C36ACB`) indexes the table at `+0x66FDDB0` of 32-byte entries, two 16-byte sign masks each,
  which the worker XORs into the sines and cosines of half the rotation (a polynomial at
  `+0x3C36AE1`..`+0x3C36BFF`): the Euler-to-quaternion step. The table holds six entries
  (`+0x66FDDB0`..`+0x66FDE6F`) and then code addresses; nothing compares the order first. The
  game's scripts pass 2 (312 calls) or 0 (10). Now `rotationOrder`, held to 0..5 (`limits/arrays.rs`).
- `rotation` is in radians: the polynomial takes the halves of its three cells as they are. A fastening of
  ours is in degrees on the wire and in the script API, and turned in the game (`world/others/fastened/game.rs`).
- `boneIndex` -1 skips the bone lookup (`cmp ebp, -1`, `+0x3C36A0A`); any other value goes to the
  target's virtual `+0x288` and then `+0xAE0B10`. It is kept as 16 bits (`movsx eax, bp`).
- The BOOLs are attachment flags in the dword at `+0x60` of the attach request (`+0x3C36C11`..
  `+0x3C36C60`): `p9` sets `0x10`, or `0x20` when the attached entity is not a ped (type byte
  `+0x30` is 3 for a ped, as `IS_ENTITY_A_PED`'s `+0x20843D9` reads) and the target is;
  `useSoftPinning` sets `0x40`, `collision` `0x200`, `isPed` `0x400`. What each flag does in the
  attachment code (`+0x12854E0` -> `+0xADF190`) was not followed: names kept. With the attached
  entity a ped whose `+0x9C` record says so (`+0x4DD7540`, `+0x6170`), the worker skips the attach (`+0x3C36A04`).
- `DETACH_ENTITY`'s `dynamic` and `collision`: the scripts pass 1 or 0 for both (no edit).

**Other users of the rotation order table** (every `lea` of `+0x66FDDB0` in the game: six, three
reached from natives): `_ATTACH_VOLUME_TO_ENTITY.p8` (cell 7, handed on the stack to `+0x58C4630`,
`movsxd rcx, r15d; shl rcx, 5` at `+0x58C46EE`) and `CREATE_PICKUP_ROTATE.i5` (cell 7, `[rsp+0x190]`
of `+0x4C207E0` at `+0x4C20979`) are the same unchecked index: both `rotationOrder`, held to 0..5.
`ATTACH_ENTITY_TO_ENTITY_PHYSICALLY` reads it from `+0x4C` of its struct (`+0x5DAB445`), with the
rotation at `+0x28`: a struct field no limit reaches, so the struct's field note says 0 to 5 and
the native stays callable (a zeroed struct gives 0). `SET_ENTITY_ROTATION` and the other
`rotationOrder` parameters go through `+0x1B3AEA0`, which switches on the order with a default
(`dec r8d; cmp r8d, 4; ja`): safe.

**Seat component lookups** (for the runtime hardening plan's `SEAT_NATIVES`). `+0x4EB3780`
returns a vehicle's seat component or 0. Every call of it in a function a native reaches
(`reach.pkl`; `b56/seatscan.py` reads the instructions after each call, linear, then by hand):
180 calls null-test the result. With no test before the first use:

| Native | Call | First use |
|---|---|---|
| `TASK_WARP_PED_INTO_VEHICLE` | `+0x2145F82` | `mov rcx, [r14+8]` at `+0x2145F93`, and at `+0x21460A4` for seat -2 |
| `SET_PED_INTO_VEHICLE` | `+0x4C030B4` | `[rax+8]` at `+0x4C030B9` (the plan's own finding) |
| `TASK_OPEN_VEHICLE_DOOR` | `+0x4BFBA36` | `[rax+8]` |
| `TASK_EVERYONE_LEAVE_VEHICLE` | `+0x44E972A` | `[rdi+8]` at `+0x44E974D` |
| `_TASK_BOARD_VEHICLE`, `_TASK_DISEMBARK_VEHICLE` | `+0x59BAD18`, `+0x4BFD224` | `[rax+8]` |
| `_CREATE_ASYNC_PED_INSIDE_VEHICLE` | `+0x4C0CC8D` | `[rax+8]` |
| `IS_ENTRY_POINT_FOR_SEAT_CLEAR`, `IS_ANY_PED_RAPPELLING_FROM_HELI`, `GET_VEHICLE_LAYOUT_HASH` | `+0x4AA8786`, `+0x4AA8D70`, `+0x4AABC7F` | `[rax+8]` |
| `_GET_PED_IN_TRANSPORT_SEAT`, `_GET_TRANSPORT_ACCESS_FOR_SEAT`, `GET_TRANSPORT_CONFIG_FLAG` | `+0x4C061B2`, `+0x4C07B1F`, `+0x5E8FEB7` | `[rax+8]`, `[rax+8]`, `[rax+rcx*4+0x10]` |
| `ARE_ANY_VEHICLE_SEATS_FREE`, `GET_SEAT_PED_IS_USING`, `_IS_TRANSPORT_SEAT_OCCUPIED` | `+0x4ABD6B2`, `+0x2146849`, `+0x4C060DA` | `lea rcx, [rax+0x40]` handed to a callee that reads it |
| `ROLL_DOWN_WINDOWS`, `GET_CLOSEST_VEHICLE` | `+0x576A718`, `+0x4AAD519` | `[r14+8]` at `+0x576A732`; `GET_CLOSEST_VEHICLE` keeps it in `r15`/`r14` (not followed) |

Whether the code before each call already rules out a vehicle without seats was not read (the
lookup's argument is the entity's `+0x9C` record). `GET_PED_IN_VEHICLE_SEAT`, `IS_VEHICLE_SEAT_FREE`
and `GET_LAST_PED_IN_VEHICLE_SEAT` test it. `TASK_ENTER_VEHICLE` does not look the seat up when
called: `+0x5803780` checks the timeout (`-1`, or above 0), keeps `seat + 1` in the task
(`+0x148` of the task block) and queues it (`+0x1A5F680`); what the task does later with a
vehicle without seats was not read. Nothing in the table changed for these: the plan's
framework check is the fix.

### The kind of the entity given first

The game's typed lookups are `+0x526E340` (a person), `+0xD35050` (a vehicle) and `+0x133BBD0` (an
object). A resource may give nine natives only an entity of their kind that is in the player's game
(`romevi_natives::check_entity_kind`, `entity_kinds.rs`, `HELD`), and
`IS_PED_GETTING_INTO_A_VEHICLE` only the player's own person (`own_ped.rs`). Test:
`entity_kinds_tests.rs`.

## Pool handles

Static reading of build 1.0.2.1 (the pool scan of 2026-12-20). Not yet confirmed in the game:
that the four pointers below hold pools of this class at run time with these slot sizes (the
framework logs each pool's capacity the first time it checks one).

Some natives take a handle of one of the game's pools as a plain number. The game finds the
object by the handle's slot and reads the pool's word for that slot **without comparing the
slot with the pool's capacity**: a slot past the end reads past the word array (up to 64 MiB
past it), and in the shared pool the next step is a virtual call (`[object vtable + 8]`, the
object's type test) on whatever pointer a stray match finds. The framework now holds each such
handle to its pool before the call (`romevi-natives` `pools.rs`, the client's
`game/natives/pool_handles.rs`).

**One pool class.** Every pool here is made by `+0x1895E90(pool, capacity, slotSize)`, the
class `romevi-game` already reads for the entity pools. Its 0x38-byte header:

| Offset | Field | Evidence (`+0x1895E90`) |
|---|---|---|
| `+0x00` | first slot (address) | `mov [rsi], rax` after allocating `capacity * slotSize` |
| `+0x08` | slot size, u32 | `mov [rsi + 8], ebx` |
| `+0x0C` | capacity, u32 | `mov [rsi + 0xc], edi` |
| `+0x10` | slots in use, u32 | `lock dec [rcx + 0x10]` on free (`+0x3227AE2`) |
| `+0x28` | a u32 word per slot (address) | allocated as `capacity * 4` bytes |
| `+0x30` | live mask, u32 | `mov dword [rsi + 0x30], 0xffffff` |

A slot is in use when its word has every bit of the live mask; bits 24 to 30 of the word are
its generation. A script handle is `slot << 8 | generation` (generation in the low 7 bits: the
lookups do `shr h, 8`, then `shl h, 0x18; xor word; test 0x7f000000`). Each pool's capacity is
asked of a configuration map by name hash (`+0x50CEF40`, default 1) when the pool is made, so it
is only known at run time.

**The four pools** (the table's `pools` column names them; `tools/natives/pools.tsv` is its
source):

| Pool | Pointer at | Name hash, slot size (creator) | Lookups |
|---|---|---|---|
| `handles`: the shared script handle pool (volumes, item sets, prompts, interactions, actions, cover points, blocking areas, looped particle effects, shape tests and more) | `+0x98F84A0` | `0x7311A8D7`, 0x20 (`+0x5C8FE20`) | one, `+0x8BC570`, behind 22 typed lookups (`+0x15A98F0` volumes, `+0x8BC530` item sets, `+0x29E8D30` prompts, `+0x2985370` particle effects, `+0x1ABA320` shape tests ...) |
| `instances`: script instances | `+0xA922EC8` | `0xD7455258`, 0x60 (`+0x5CED560`) | 19 inline, and `+0x4AA1AD0` with no check |
| `interiors` | `+0x9E576C8` | `0x529485A1`, 0x150 (`+0x5AD81C0`) | 14 inline (`+0x3E936F6` `SET_INTERIOR_ACTIVE`, `+0x3EB976C` `DISABLE_INTERIOR` ...) |
| `texts`: localized texts | `+0x8FDCA48` | `0x559D2541`, 0x30 (`+0x5B403B0`) | one, `+0x37597A0`, then `lock inc word [text + 8]` |

Five more pools have unchecked lookups (`+0x7C34AD8`, `+0x7F039E0`, `+0x92D7D90`, `+0x999ED30`,
`+0x99FF440`). No native reaches four of them within six calls; the fifth (`+0x92D7D90`, the tag
natives) gets a handle the game stored itself in its tag map (`+0x299B4EE: mov edx, [rcx]` from
the map entry). They need nothing. `+0x182A1D0` (a 17-bit slot lookup of the pool at
`+0x9EDDC80`, reached by `_CREATE_NEW_SCRIPTED_CONVERSATION_WITH_HASH` six calls down) is
another form, not one of these.

**Lookup forms.**

- *Checked*: the camera pool (`+0x3CE3B70`: `shr edx, 8; cmp edx, [rax + 0xc]; jae`). Camera
  handles need nothing.
- *Unchecked*: the 42 sites `poolsites.py` lists (`shr r32, 8`, the word read, the live mask
  and the generation test, no compare with `[pool + 0xC]`). `+0x8BC570` takes 0 and -1 as none
  before it reads anything (`lea eax, [rcx + 1]; cmp eax, 2; jb`); the inline lookups of the
  other three pools do not (0 reads slot 0, inside the pool; -1 reads slot `0xFFFFFF`).
- *None*: `_SET_INSTANCE_PARENT(instance, parent)` (`+0x4A8FF70` > `+0x4AA1AD0`) copies the
  dword at `[slots + (parent >> 8) * size + 4]` to `[slots + (instance >> 8) * size + 0x1C]`
  with no look at the slot words, the generations or the capacity. Its entries are strict
  (`instances!`): both handles must name live instances.

**The check** (in the game only, right before the call, after the "number is not an address"
check): the slot must be below the pool's capacity, read from its header on every call that has
a pool parameter; a strict entry also needs the slot in use and the generation equal. A stale but
in-range handle still runs, and the game treats it as no such object, as before. `handles` lets
0 and -1 through; the others refuse -1. A pool whose header cannot be read or does not look as
this build makes it (pointer null, slot size not the one above, capacity 0 or above `0xFFFFFF`,
live mask not `0xFFFFFF`, word array not a heap address) refuses the call. A pool parameter typed
`Any` takes a whole number only, on the server and in the game.

**Entity handles need none of this.** `Entity`, `Ped`, `Vehicle`, `Object` and `Pickup` are
16-byte GUIDs. Both resolvers (`+0x7BA630`, `+0x526E340`) call `+0x4372D0`, which finds the GUID
in a hash table by key (`+0x55AA800`: hashed, masked with the table's own mask, the stored key
compared). No part of a GUID is an index. Scenario points are 16-byte map keys (batch 28).

**Which parameter is a handle.** `poolscan_run.py` + `poolscan.py` follow every one-cell
whole-number cell of every allowed native (5,627 cells, typed handles included, nine calls deep,
conditional tail jumps followed) to the 42 sites: 249 parameters (215 `handles`, 18 `instances`,
2 `instances!`, 13 `interiors`, 1 `texts`), the `scan` rows of `pools.tsv`. Some carry names that
hide what they are, and are handles all the same (`IS_PLAYER_CONTROL_ON.player`,
`_SET_INTERACTION_FLAG.flag`, `_SET_`/`_CLEAR_PLAYER_ACTION_LABEL_FOR_HASH.hash`,
`_GET_PLAYER_GROUP_*.group`, `_CREATE_LAW_DISPATCH_RESPONSE_FOR_COORDS.i3`,
`_REMOVE_AMBIENT_PEDS_IN_VOLUME.i5`, `_GET_ENTITIES_OF_INTERIOR_ENTITY_SET.i0`,
`_CREATE_LOCALIZED_TEXT_FROM_INT.value`).

**Read by hand** (`poolreach.py` lists natives that reach a lookup with no parameter in the
scan; the `hand` rows):

- Handles lost in a spill or a stack argument: `GET_MATCHING_ENTITIES` and
  `_GET_ENTITIES_IN_VOLUME` (`volume` > `+0x5B81748` the volume lookup, `itemSet` >
  `+0x5B81779` the item set lookup), `_GET_ENTITIES_NEAR_POINT.itemSet` (`+0x133172B`),
  `_GET_MATCHING_ENTITIES_IN_SCRIPT_AREA.itemSet` and `GET_ENTITY_ALBEDO.itemset` (the same
  worker, `+0x1DB08C8`), `_FIND_SCENARIO_POINTS_IN_VOLUME.volume` (`+0x4486642`),
  `_GET_ALL_LAW_WITNESSES_OF_PED.itemset` (`+0x3EB36D5`).
- No entry: the script area of `_GET_MATCHING_ENTITIES_IN_SCRIPT_AREA`, `GET_ENTITY_ALBEDO.i0`,
  `_CLEAR_GENERATED_POPULATION_IN_SCRIPT_AREA.area` and `_SET_`/`_RESET_VOLUME_RESTRICTION_FLAG.volume`
  first goes to the script area map `+0x4F1F810` (key hashed and compared): an id not in it
  stops there. `_TAG_SET_VOLUME.volumeHash` is a key of the tag maps (`+0xEE3110`).
  `ADD_VEHICLE_STUCK_CHECK_WITH_WARP` hands the lookup the vehicle's own script handle
  (`+0x1FBBA70` at `+0x4ABDD08`), not a cell.
- Instance pool, no entry: `_TRY_ACQUIRE_VOLUME_LOCK`, `_TRY_CHECK_VOLUME_LOCKS_FOR_GUID`,
  `_IS_OBJECT_GUID_CONDITION_MET` (and `_WITH_REASON`), `_TRY_CHECK_SCRIPT_INSTANCE_READY`,
  `_SHUTDOWN_UNAVAILABLE_INSTANCES` and `_TRY_BEGIN_SCRIPT_INSTANCE_FOR_GUID` reach `+0x188FF50`,
  whose handle is `[entry + 4]` of an entry of the object's own list (`+0x188FFC7`);
  `_TRY_BEGIN_SCRIPT_INSTANCE_FOR_GUID` also reaches `+0x1A385C0` with a handle the game builds
  from its own slot pointer (`+0x1B9BEE8`-`+0x1B9BF11`).
- Refused (`deny`): `_CREATE_ROAD_SPAWN_SEARCH`. Its struct holds two pointers (`+0x60`,
  `+0x68`) to lists of volume handles the game looks up (`+0x15A9112`: `[list + i * stride +
  0x2C]` > `+0x15A98F0`) and a qword at `+0xA8` kept for the search that runs later, whose use is
  not read; a string there is an address the resource chooses.

**Same kind** (`kind` rows): a parameter the scan cannot reach (a handle freed through each
script thread's handler, `+0xBD3130 call [vtable + 0xA8]`, or one typed as a handle and never
passed in the scan) gets the entry of the scanned parameter that carries the same kind of
handle: `DELETE_VOLUME.volume`, `SET_PED_OWNS_ANIMAL.volume`, `DESTROY_ITEMSET.itemset`,
`_UI_PROMPT_DELETE.prompt`, `REMOVE_COVER_POINT.coverpoint`, `IS_VALID_INTERIOR.interior`,
`UNPIN_INTERIOR.interior`. `REMOVE_SHOCKING_EVENT.event` gets none: it is compared with each
shocking event's `+0x10C` in the event list (`+0x1DF2918`), not a pool slot.

The tools (`poolsites.py`, `poolraw.py`, `poolscan_run.py`, `poolscan.py`, `poolreach.py`,
`poolrows.py`) are kept with the other research tools, outside the repository. What they cannot
see: cells stored into a struct on the stack and read back in a callee, and virtual calls; a
native that reaches a pool lookup only through one, with a parameter not typed as a handle, is
not found by them.

## The script string object

Static reading of build 1.0.2.1 (the image, header fields of objects in a memory dump and in the
script programs); no text of the game is kept, only offsets, counts and names.

A script string is the script machine's array object with one-byte elements and its own class:
a header of 0x28 bytes, then the characters.

| Offset | Size | What | A string made by the game |
|---|---|---|---|
| `+0x00` | 8 | The class | image `+0xABC3FE0` (the string class) |
| `+0x08` | 4 | Count: the length in bytes, without the NUL | `len` |
| `+0x0C` | 4 | Capacity | `len + 1` |
| `+0x10` | 4 | Element size | `1` |
| `+0x14` | 4 | Flags (only the low byte is used). Bit 0: the elements are references (0 for characters). Bit 2 (`4`): the elements are **out of line**, and `+0x28` holds a pointer to them | `0` |
| `+0x18` | 8 | The element type's kind word (copied from the type's `+8`) | `9` |
| `+0x20` | 8 | The element type | image `+0xABC4068` on the heap, `+0xABC4640` for a literal |
| `+0x28` | `len + 1` | The characters, NUL-terminated (or, with flag 4, an 8-byte pointer to them) | |

Sources, each agreeing with the others:

- **The constructor**, `+0x6B19E0 (chars, len, capacity or 0)`: allocates `capacity or len + 1`
  elements of the char type through the array allocator (`+0x51A42F0`, header size 0x28; header
  written by `+0x51A4400`: count `+8`, capacity `+0xC`, element size `+0x10`, type `+0x20`, flag
  bit 0, `+0x18`), sets `[obj] = string class` and `[obj+8] = len`, copies `len` bytes to
  `obj+0x28` and writes the NUL. Always inline, whatever the length (the length is a `u32`). The
  class and the element type are loaded by `lea` at `+0x6B1A17` and `+0x6B1A28`.
- **A literal** (opcode 52 `push_string`, the VM at `+0x3DE76A7`): the object is prebuilt in the
  program's data (`[program+0xF0] + operand`); the VM pushes its address and writes only the class
  (`+0`) and the type (`+0x20`) into it. All 55 literal uses in the 746 programs have the header
  `0, count 0, capacity 1, element size 1, flags 0, 9, 0` (the empty string).
- **A live one**: the one string object in the dump (script heap) has class `+0xABC3FE0`, count 0,
  capacity 1, element size 1, flags 0, `+0x18` 9, type `+0xABC4068`.
- **The readers**: every reader in the image uses `test byte [s+0x14], 4` / `lea r, [s+0x28]` /
  (if set) `mov r, [r]`. Nothing that sets flag 4 on a string was found; the flag belongs to the
  generic array object.

**Ownership.** Heap strings belong to the script machine's garbage-collected heap (base at image
`+0xABCE178`, 16 MiB, 512-byte cards, card table at `+0xABCE1F8`; allocation through `+0x68F130`).
Nothing frees one by hand; literals live in the program's data. A handler that keeps a reference
marks the heap card of the slot only if the object's address is inside the heap.

**Which natives take it (the rule).** Search the image for the reader idiom (`F6 4x 14 04` within
14 bytes of a `lea r, [r+0x28]`), map each hit to its function (`.pdata`), and intersect with the
table's handler offsets. 123 functions hold the idiom; exactly 29 are table handlers, and the table
types their text cell `ScriptString` (a table test keeps that list). Each of them only derives the
character pointer and hands it to its worker: none reads another field of the object, keeps it or
passes it on, and a null cell is accepted. The other 94 functions are the script machine's string
library and class-method thunks (`+0x3DFD990` ... `+0x3E057D0`, `+0x3EDCB90` ... `+0x3EDEAC0`),
which a resource cannot call. Nine more natives read a string inside a larger script object they
are handed (`PLAY_PED_AMBIENT_SPEECH_NATIVE` and its three siblings, `TASK_ENTER_TRANSPORT`,
`TASK_EXIT_TRANSPORT`, `TASK_ENTER_VEHICLE`, `_SERIALIZE_SCRIPT_OBJECT`,
`_SETUP_INTERACTION_PARAMETERS`): those are `Any*` argument blocks, not text parameters. A new
`const char*` row needs its handler read first: in this build a text parameter is a `ScriptString`
unless its handler takes characters, and one does: `_TEXT_LABEL_TO_STRING` (batch 51, a table test
keeps that list too). Repeat the scan on a new build.

**What ROME VI hands over.** The call layer (`romevi_natives`, `script_string.rs`) builds the
object in the call's scratch: count, capacity, element size 1, flags 0, kind word 9, the
characters and a NUL at `+0x28`, always inline. The class and the element type stay zero, as in a
literal before the VM patches it: none of the 29 handlers reads them, and the crate stays free of
game addresses. No game allocator is used: the handlers keep nothing, and an address outside the
script heap is never card-marked or traced by the collector. Limits are those of plain text (at
most 4096 bytes, no NUL).

**The six `const char*` cells that take no text:**

| Native | What the handler does with the cell | Type |
|---|---|---|
| `GET_INTERIOR_AT_COORDS_WITH_TYPE` (`+0x3E85CE0`) | Compared as 64 bits with `[interior+0x110]` (`+0x1B825FE`); 0 means any | `interiorType:Hash64` |
| `_NAVMESH_ACTIVATE_SWAP` (`+0x4BD29B0`) | Stored as 64 bits in a 16-byte table entry (`+0x3A92141`) | `name:Hash64` |
| `_NAVMESH_DEACTIVATE_SWAP` (`+0x4BD2A10`) | The same table | `name:Hash64` |
| `_NAVMESH_IS_SWAP_ACTIVE` (`+0x4BD2A70`) | Compared as 64 bits with the entries (`+0x19F1641`) | `name:Hash64` |
| `REQUEST_STREAMED_TEXTURE_DICT` (`+0x3C11A90`) | Read as a script array object: count at `+8`, element size at `+0x10`, 16-byte elements from `+0x28` (`+0x3C29170`) | `textureDict:Any*` |
| `_DATABINDING_ADD_DATA_CONTAINER_FROM_PATH_BY_HASH` (`+0x44BBE70`) | Read as a script array of 32-bit hashes: count at `+8`, element size at `+0x10`, a dword per element from `+0x28`, zeros skipped (`+0x44F9330`) | `path:Any*` |

Strings given for `Any` stay plain characters: nothing was found that reads those as string
objects. Strings given for pointer parameters are refused since batch 51: none of them is read as
text.

**Two notes on the hash natives.** `GET_HASH_KEY`'s worker (`+0x4FC2180`) picks a hash function
by kind from a table (kind 0). `GET_LENGTH_OF_LITERAL_STRING`'s worker is the same dispatcher as
`_GET_ARBITRARY_STRING_HASH`'s (`+0x4F66800`, kind 0xF against kind 5), so it returns a hash, not
a length. Both need checking in the game.

## Vehicle parts

Read on game build 1.0.2.1 (offsets from the image base); nothing was run. The framework's
`romevi-client/src/world/vehicles/condition*.rs` rests on it.

- `_IS_VEHICLE_DOOR_BROKEN` (`+0x4AA7A30`): the door record is found by id (`+0x51F88F0`; no
  record, false); true when bit 18 of its dword at `+0x58` or bit 0 of `[[record+8]+0x18]` is set.
- `SET_VEHICLE_DOOR_BROKEN` (`+0x4A9E090`): does nothing to a door that is broken already. **No
  native puts one door back.**
- `IS_VEHICLE_TYRE_BURST` (`+0x4AA6B90`): the wheel is a byte into an eight-entry table at
  `+0x66CEA50` (6 and 7 name the same wheels as 0 and 4) with **no bounds check**. `completely`
  true answers the wheel's health is 0, false that it is below `1000.0` (`+0x6159C28`).
- `SET_VEHICLE_TYRE_BURST` (`+0x4A9BDF0`): the same table; applies `damage` to the wheel, then
  with `onRim` takes the tyre off its rim. `_IS_VEHICLE_ANY_TYRE_BURST`: `+0x4AA7BB0`.
- `IS_VEHICLE_WINDOW_INTACT` (`+0x4AA6B30`): a twelve-entry table at `+0x66CEA70`. **A window the
  model does not have reads as not intact** (`+0x4EC045C`). `REMOVE_VEHICLE_WINDOW`:
  `+0x4AA5090`. `_ARE_ALL_VEHICLE_WINDOWS_UNBROKEN` (`+0x4ABD740`): one call for all.
- `SET_VEHICLE_FIXED` (`+0x4A9D780`): the whole vehicle; the only way back for a door or window.
- Still to see in the game: which wheel, door and window each number is; whether a bullet leaves a
  tyre below full health and a drive does not; whether the setters work on a copy the framework
  keeps invincible (it turns that off around them); whether a moving car keeps its speed, engine,
  dirt and plate through `SET_VEHICLE_FIXED`.

## Everything fitted on a vehicle, paint among it

Read on game build 1.0.2.1 with a disassembler and in one memory dump of the running game (822
vehicles). `romevi_game::entities::fitted_parts` and
`romevi-client/src/world/vehicles/parts.rs` rest on it.

- **Paint is parts.** The catalog has 52,783 parts in 871 slots, one part a slot. Each colour, pearl,
  finish, livery, tint, light, wheel and body part is one. No native takes a colour number or a free
  colour; `_GET_PURCHASABLE_PAINT_RGB` reads a paint's.
- **Body:** three colours, each with a slot for colour, pearl and finish: `FDB508CB`, `ACE68306`,
  `C22B0BD3`; `96853611`, `7F520968`, `1FD596CB`; `5A3D8325`, `05271C29`, `DD9E4400`. Two more on a few
  special vehicles: `CA4430C4`, `69D2023B`, `FD5446D9`; `E2A9482F`, `68DBE4F2`, `6791DBB5`.
- **Liveries:** `805D8F10`, and a second layer `46268FEE`.
- **A bundle stands for other parts** (feature 27 of its definition): fitting `cmn_mf_premix_iron_grey`
  fits a colour and a pearl for each of the three colours. A bundle never reads as fitted.
- **The list:** the look component (the plate's) has the count at `+0x304` and the records' array at
  `+0x308`; a record has its part at `+0x20` and its definition at `+0x10`, which has the slot at `+0xC`
  (`+0x1244DC0`, the worker behind `_GET_CURRENT_MOD_ITEM_IN_SLOT_ON_VEHICLE`).
- **Fitting is queued** (`+0x3D1E560`): what waits is at `+0x288` (to fit) and `+0x290` (to take off),
  counted at `+0xC`. A new part takes the old one of its slot off.
- Cars of the streets have 33 to 165 parts, chosen at random by each game, not from a preset.
- Seen in the game on 2026-12-29 (one player, `akane`): 146 parts read from a car just made; a colour,
  a finish, a wheel colour and a tint fitted by a resource showed at once and read back.
- Still to see: whether body parts fitted on a copy just made, while it moves, shake it.

## Plate text, dirt and the engine

Read on game build 1.0.2.1 (offsets from the image base) with a disassembler; nothing was run.
`romevi_game::entities::number_plate` and the framework's vehicle state step
(`romevi-client/src/world/vehicles/state*.rs`) rest on it.

### Plate text

- No native takes or returns a plate's text. `_RESET_VEHICLE_NUMBER_PLATE_TEXT` (`+0x4A8D8A0`,
  worker `+0x4AA4AB0`) reaches `+0x3D45840`, which makes a new random text and stores it.
- **The text is 8 bytes at `+0x508` of the vehicle's look component**, padded with NULs. The
  component is found from the vehicle's pool handle (entity `+0x9C`) by `+0x4E681D0`, through
  the same table as the seat component (`sites::COMPONENTS`, `+0xABBF3B0`) but with the column
  byte at `+0x78` (the seats use `+0x77`). The reset stores its text there (`+0x3D458DD`
  `48 8B 00 48 89 86 08 05 00 00`); the plate's draw object builds its text from those 8 bytes
  (`+0x52E5370` `41 B8 08 00 00 00 48 81 C2 08 05 00 00`).
- **Bit 0 of the byte at `+0x510` means "build the plate again".** Slot 6 of the plate draw
  object's vtable (`+0x52E5220`; slot 1, `+0x1293F30`, builds the plate the first time) tests
  it (`+0x52E528E` `F6 80 10 05 00 00 01`), builds the plate from `+0x508` and clears it
  (`+0x52E5402`); the reset sets it (`+0x3D45937`). The framework sets it after a write.
- **The text is made lazily**: while its first byte is 0, both draw functions make one, so a
  copy never drawn reads as empty.
- **A fitted plate part wins**: when the vehicle's look holds an item of category `0x48`, key
  `0xEE1C7E33` (`+0x5509850` builds the key, `+0x4E68240` looks for it), the plate is drawn
  with that item's text (`+0x1294420`), not the one at `+0x508`. Not handled.
- Still to see in the game: how often slot 6 runs (it has no direct caller), which characters
  the plate font draws, and whether bytes after a NUL are ignored.

### Dirt

- `SET_VEHICLE_DIRT_LEVEL` (worker `+0x5E8B700`) **ignores a level below 0 or above 1.0** (the
  constant at `+0x5FC6ED8` is `1.0`, compared at `+0x5E8B733`), then stores it at `+0xA4` of
  the component `+0x4EC8C40` finds (`+0x967B90`, kind 0). The level is 0.0 to 1.0.
- `WASH_DECALS_FROM_VEHICLE(vehicle, amount)`: `amount` is subtracted from each decal's
  strength, which stops at 0 (`+0x39DF3A7`): `1.0` takes every decal off.
  `_RESET_ALL_VEHICLE_DIRT` sets kinds 0 and 2 to 0 and resets more of the look (not used).

### The engine

- `_SET_VEHICLE_CAN_START_ENGINE(vehicle, toggle)` (worker `+0x4A9E7C0`) sets bit 0 of the
  dword at `+0x10` of the component `+0x8A1820` finds to **not** `toggle`. What reads that bit
  was not followed: what it holds off is to be seen in the game.
- `SET_VEHICLE_ENGINE_ON(vehicle, value, instantly, disableAutoStart)` (worker `+0x1B8A940`):
  turning off, bit 7 of the engine component's `+0x10` becomes `disableAutoStart`
  (`+0x1B8A9EB`); turning on does nothing when `+0xE8C730` says the engine cannot start.

## How tall a person stands

- **Every ped has a scale**, in the component `+0x4E726B0` finds by its handle (`+0x9C`): bit 0 of
  the flags at `+0x10` says the override at `+0x34` is on, else the base scale at `+0x30` counts
  (`+0x522CF70` reads it; `_GET_PED_HEIGHT`, worker `+0x7DF8D0`, is the model's height times it).
- `895DCFB4698674C9` (worker `+0x3E95DF0`) and `E87223F8BC3B8547` (worker `+0x3E95EB0`) set the base
  scale through `+0x29688F0`, looked up in the game's height table by centimetres (below 300) or by
  feet (0 to 7) and inches (0 to 11). They answer false, and do nothing, for a height the table does
  not have. **They were named for dirt before; nothing in them touches dirt.** `C564DBE7301F124C`
  (worker `+0x3E96700`) stores the same scale in an outfit collection.
- The table (`+0xAB56850`, one list a sex, 16 bytes a row: the scale at `+8`, centimetres at `+0xC`,
  inches at `+0xD`, a flag at `+0xE`) has 162 to 192 cm in steps of 5 with the flag 0, and 115, 141,
  197 and 202 cm with the flag 1 (its meaning is not proven).
- `+0x2968910` applies a scale: the entity's matrix, the collision (`+0xDD2000`) and the
  animation's height variables. While a check on the ped's ragdoll holds it does nothing, so a
  height is set on a ped that is up.
- `+0x24A60B0`, which puts one ped in another's place, hands the old one's scale to the new one.

## A model's size and bones

- **The archetype of a model key** (`+0xBF810`, what `GET_MODEL_DIMENSIONS` calls): a hash table of
  buckets at `+0x76D5CD0` (count at `+0x76D5CD4`), then a pool by the id's low 22 bits. Its box is
  the two vectors at `+0x30` and `+0x40`.
- **The skeleton data** is reached without an entity: an archetype of kind 1 (low three bits of
  `+0x84`) names a fragment at `+0x58`; the fragment's drawable is at `+0x18` and the drawable's
  skeleton data at `+0x18`. It is there only while the model is loaded.
- **Bones have names in memory**: skeleton data has the count (u16) at `+0x6C`, the parents (i16) at
  `*(+0x40)` and 0x50 bytes a bone at `*(+0x28)`: the turn from the parent (a quaternion) at 0, the
  place from it at `+0x10`, the name at `*(+0x30)`. The natives look a bone up by the hash of that
  name (`GET_ENTITY_BONE_INDEX_BY_NAME`).
- Followed in a dump of the running game: every live vehicle's, ped's and object's model key led to
  the same archetype and skeleton data as the entity itself.
- **Not every model has each name**: a car has `boot` or `bonnet` only when it has that part. On
  peds `PH_R_Hand` and `PH_L_Hand` are the points props are held by; `SKEL_R_Hand` is the wrist.

## How one vehicle drives

- `SET_VEHICLE_CHEAT_POWER_INCREASE(vehicle, x)` writes (`+0x10488A0`) a script's own seven changes at
  `+0xB8` of the component `+0x4EC2D10` finds: the first is `x`, the others 0. The transmission
  (`+0x49AC0`) adds the first to the engine's power, so 0.5 is half as much again.
- `MODIFY_VEHICLE_TOP_SPEED(vehicle, percent)` is held to -99 to 100, 0 the model's own. The
  transmission adds its hundredth to the power too, so a faster vehicle also pulls a little stronger.
- **The fifth of the seven** goes to each wheel (`+0x3D6F87F`, `+0x52995BA`) and moves how wet and worn
  its tyre counts (`+0x3839AD1`): above 0 that share of it is taken away, below 0 it goes on towards
  the worst. No native sets it. What it feels like has not been seen in the game.
- `SET_VEHICLE_FRICTION_OVERRIDE` is the body's friction in a collision, not the tyres'.
  `SET_VEHICLE_BRAKE` is a press of the brake, not its strength.
- No native was found that changes one vehicle's brakes, inertia or suspension; the handling data is
  shared by every vehicle of its kind.

## Doors of the map: how far open

- `_SET_DOOR_OPEN_RATIO(door, ratio, atOnce, by)` (worker `+0x5E8200`): the ratio is held to -1 to 1
  and written to the door's record as its goal (`+0xEE`, `+0xF0`, half floats); `by` goes to `+0x101`
  (0 to 2 in the game's scripts, not followed). For a door that is not in the world the record alone
  changes (`+0xE4`, `+0xEA`). For one that is, bit 1 of `+0x102` is the third argument: set, the door
  is there at once (`+0x121ADAD`); not set, its kind moves it (`+0x633F280`, six kinds, one of them
  for hinges, others that slide).
- **A locked door refuses it** (`+0x2C17F30`): with bit 0 of the flags at `+0x34` set only a ratio
  of about 0 is taken, and with bit 20 or 21 (or bit 19 without 21) none.
- `_GET_DOOR_TARGET_OPEN_RATIO` is the goal, `_GET_DOOR_OPEN_RATIO` where it is.
- `_OVERRIDE_DOOR_SPEED` does nothing in this build: its worker (`+0x3CE0F60`) only looks the door up.
  The speed is in tuning data that doors of a kind share (`+0x44`), so a door cannot be given its own.
- `_SET_DOOR_AUTOMATIC_DISTANCE` is how near one must be for a door that opens by itself; 3 metres for
  all 1250 doors of the dump.

## The character switch's camera

One object at `+0x76D4A40` holds the switch: its type at `+0` (`GET_PLAYER_SWITCH_TYPE`), the long
switch from `+0x10` (its state at `+0xD0`, `GET_PLAYER_SWITCH_STATE`), the multi switch from `+0x1C0`
(its state at `+0x26C`, `_GET_INTER_CHARACTER_SWITCH_STATE`). Read from the code; what each looks like
has not been seen in the game yet.

- **The struct of the starts** (0x40 bytes, 16-aligned): from (vector) `+0`, to (vector) `+0x10`, the
  models' 64-bit keys `+0x20` and `+0x28` (the multi switch alone reads them), the heading at the end in
  radians `+0x30` (7.28 in the game's scripts: none), a byte `+0x34` (where it starts is indoors), flags
  `+0x38`, a type `+0x3C` (3 starts nothing).
- **`_START_PLAYER_SWITCH_LONG`** (`+0x447DFA0`, type 1) stops before the descent with flag 0x200 or
  after `ENABLE_SWITCH_PAUSE_BEFORE_DESCENT` (one bit, `+0x265C1B0`); `IS_SWITCH_READY_FOR_DESCENT` is
  true there once the place is loaded, and `_CLEAR_HALT_DESCENT` goes on. With flag 0x20 the end may
  be given later (`_SET_SWITCH_TARGET_POS_AND_HEADING`); flag 0x80 starts from the camera's place.
- **`_START_PLAYER_MULTI_SWITCH`** (`+0x447E010`, type 4) has two stops. Flag 0x40000 stops after the
  rise: state 2, `IS_SWITCH_TO_MULTI_FIRSTPART_FINISHED`, on with
  `_CLEAR_HALT_SWITCH_TO_MULTI_SECONDPART`. Flag 0x80000 stops when the end is loaded: state 4,
  `_IS_SWITCH_LOADING_COMPLETE`, on with `_CLEAR_HALT_AFTER_MULTI_SWITCH_LOAD`. With flag 0x20 the end
  may be given until the first stop is left (`_SET_SWITCH_TARGET_POS_AND_HEADING`). The game's scripts
  always give 0x2000000 too.
- **Seen in the game** (2026-12-28): the long switch with the flags 0x220 rises from the player, looks down
  and then over the horizon, and waits there in state 6 until it is given its end; with 0x200 alone it looks
  down on the end from the sky, state 11, until `_CLEAR_HALT_DESCENT`. 17 is its last state. The world goes on
  under it, and the game's loading screen can lie over it.
- **The place given later** (read): `_SET_SWITCH_TARGET_POS_AND_HEADING` works in every state of a running long
  switch that was started with 0x20, needs no other flag, asks for the place's streaming itself, and takes
  that flag away: **one place for each switch**, a second call does nothing. State 6 waits for nothing else.
  From there it goes 7, 4 and 8 again, over the place, then 11 (a far one by 9 and 10); the stop there is the
  one of flag 0x200, where `IS_SWITCH_READY_FOR_DESCENT` says that the place is loaded.
- A start does nothing while a switch runs (`IS_PLAYER_SWITCH_IN_PROGRESS`); `STOP_PLAYER_SWITCH` ends
  any at once.

## A car's alarm

Each native finds the vehicle's alarm component by the vehicle's index (`+0x4EC34B0`): `+0x18` bit 0,
armed; `+0x48` how long it sounds and `+0x4C`, `+0x50` and `+0x54` from when (game time in milliseconds);
`+0x20` bit 7 keeps it silent.

| Native | Worker | What it does |
|---|---|---|
| `IS_VEHICLE_ALARM_ACTIVATED` | `+0x4EC33C0` | True from its beginning until its length has passed, never with a length of 0 |
| `SET_VEHICLE_ALARM(vehicle, state)` | `+0x1747230` | Sets or clears the armed bit only: it neither starts nor silences one |
| `START_VEHICLE_ALARM(vehicle)` | `+0x4A9A930` | Arms the car, draws 60,000 to 120,000 ms and asks for an alarm of that length (`+0xCEFBE0`): nothing when it is not armed, kept silent (bit 7) or sounding already |
| `0x2D3301DFFC5A2B99` | `+0x1A57870` | Puts the length to 0, which ends the alarm; with true it first sends the vehicle an event. It was listed as `SUPPRESS_NEONS_ON_VEHICLE`; it is `_STOP_VEHICLE_ALARM(vehicle, BOOL)` |

The game asks for alarms of its own through `+0xCEFBE0` in ten other places, for armed cars only.
