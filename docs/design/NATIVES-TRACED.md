# Natives traced: peds, objects and doors

The natives the shared world's peds, objects and doors use, traced in the game executable:
each handler's address, what it calls, and how it reads its argument cells. The table
(`crates/romevi-session/data/natives.tsv`) marks these rows `traced`; the call sites are
`crates/romevi-client/src/peds.rs` and `objects.rs`.

Build: `game_scarlett_master.exe`, Xbox Series build 1.0.2.1. Offsets are from the image base
(`0x140000000` in the file).

**Status.** All of this was found statically: disassembly and the call graph. None of it has
run in the game. [What the game must confirm](#what-the-game-must-confirm) lists what is left.

**Regenerating the table.** `tools/natives/generate.py` rebuilds `natives.tsv` from its
sources and would drop these fixes. Give the fixes to the sources first, or apply them again
after regenerating. The docs under `docs/natives/` were regenerated from the edited table with
`generate.write_docs`.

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
| `VI_GIVE_ITEM_TO_PED_ASYNC` `0xF6B90B9A3B4F8493` | `+0x4A87F20` | `+0x192CE10`; request check `+0x192DA80`; item lookup `+0x81790` (weapons only, by key); token `+0x192D3C0` | ped 0-1; a 48-byte request in cells 2-7, copied; 8 qword (cancel token); 9 dword (task-type token) | `Any (Ped, Any×6, Any taskContext, int closedTaskType)`, returns a script task |
| `SET_CURRENT_PED_WEAPON` `0xAB6883F352096D4D` | `+0x4A8ECA0` | `+0x4AA2E50` → `+0x1AEEA70(ped, weapon)`, which finds a weapon the ped owns and does nothing without one | ped; 6 dwords | `void (Ped, Hash32 weapon, BOOL equipNow, int attachPoint, BOOL, BOOL, int)`; selects only |
| `_GET_PED_CURRENT_HELD_WEAPON` (`GET_SELECTED_PED_WEAPON`) `0xA8FED2547BDA3A0F` | `+0x4A85C40` | `+0x213C790` | ped | `Hash (Ped)` |
| `_GIVE_WEAPON_COLLECTION_TO_PED` `0x338DA2FB7665FB50` | `+0x4A87EA0` | `+0x213C2C0` → `+0x19B0140` → `+0x4DD290`; synchronous | ped; 2 dwords | `void (Ped, Hash32 collection, Hash32 reason)`: a loadouts collection, not one weapon |
| `_REMOVE_WEAPON_FROM_PED_BY_GUID` `0x6E7EEB7AAE3C48EA` | `+0x4A8D3D0` | `+0x4AA4F90` | ped; 2 qword (pointer); 3 dword | `int (Ped, InventoryGuid*, Hash32 reason)` |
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

## What this build has, native by native

- **Giving a weapon.** No synchronous native gives one weapon. The way to give one is
  `VI_GIVE_ITEM_TO_PED_ASYNC`, a script task: the ped, then a 48-byte request and two tokens.
  - The request: `+0x10` item key; `+0x14` preset key; `+0x18` mode 0-4 (1: an exact amount);
    `+0x1C` amount; `+0x20` an option; `+0x24` reason; `+0x28` 0, 1 or 2; `+0x2C` an option.
  - The weapon key is the 32-bit hash of the upper-case `WEAPONSPEC_…` name (for example,
    `WEAPONSPEC_PISTOL_SERVICE_DEFAULT` is `0x63701876`), not `WEAPON_…`.
  - The call needs the give task type `0x8DD851918FCDCCA4` as the calling program's token, and
    the task pinned (`+0x381A110`), polled until status 5 and released (`+0x205D410`).
    `romevi_game::spawn` does exactly this for peds and vehicles.
  - vicehook's working layout, from the game: request `[4]` = weapon key, `[6]` = 2,
    `[7]` = `0xFFFFFFFF`, `[9]` = `0xE4DF46D5` (`DEFAULT`); cells: ped (2), request (6),
    cancel 0, token.
  - `SET_CURRENT_PED_WEAPON` only selects a weapon the ped already has.
  - `_GIVE_WEAPON_COLLECTION_TO_PED` is synchronous but gives a loadouts collection.
  - There is no plain `REMOVE_WEAPON_FROM_PED`. `_REMOVE_WEAPON_FROM_PED_BY_GUID` takes the
    weapon's inventory GUID. `_REMOVE_PED_WEAPONS_OF_TYPE` (`+0x4A8C060`) and
    `_REMOVE_ALL_PED_WEAPONS_OF_CATEGORY` (`+0x4A8BE80`) read only the ped and cell 2.
- **Animations.** There is no `TASK_PLAY_ANIM`. A script plays an animation with
  `PLAY_ENTITY_SCRIPTED_ANIM(entity, &args)`.
  - Fields read, from `args + 8`:
    - dword fields: `+0` (dictionary or clip, must not be 0), `+4`, `+0x14`, `+0x20`, `+0x4C`;
    - 8-byte fields: `+8`, `+0x24`, `+0x74`;
    - floats: `+0x10`, `+0x18`, `+0x1C`, `+0x48`;
    - flags at `+0x2C`, and at `+0x34` and `+0x40` (bit 0) of `args`;
    - pointers: `+0x30`, `+0x38`, `+0x40` (to `+0xF2130`);
    - vectors at `+0x50`-`+0x6F`;
    - a byte at `+0x80`.
  - The meaning of each field is not mapped yet.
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
  - The task-type token is the last cell. With a token of 0, `+0x192D3C0` searches the program's
    task types, fails, and calls `+0x12D1D40(0, 0)`, which reads through a null pointer when a
    global count is not zero. The old call site did exactly this: it could crash the game and
    never got an object.
  - The object task type is `0x5A67CA801EB43EC7` (vicehook). vicehook's cells for
    `VI_CREATE_OBJECT_ASYNC`: `{model, x | y << 32, z, 0, 1, 0, 0, 0, 0, 0, token}`.
- **Armour.** There is no `GET_PED_ARMOUR` by that name. `_GET_PED_TOTAL_ARMOUR`, an alias of
  `GET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER` (`+0x4BCDA20` → `+0x5E8F2C0`), reads a float
  through `+0xFE08B0`. Whether that is armour is not proven: `SET_PED_ARMOUR`'s component
  (`+0x24D7FB0`) is not on its path.

## What the call sites do now

- `peds.rs`:
  - Each group in the server's relationship table (`groups`) is added with
    `ADD_RELATIONSHIP_GROUP` before the relations are set.
  - A ped's own group is added before `SET_PED_RELATIONSHIP_GROUP_HASH`, so a ped that arrives
    before the table is not left out.
  - A go-to has ended when the ped is within 1.5 m of the point, or when
    `GET_SCRIPT_TASK_STATUS(ped, 0x51)` is 7.
  - The weapon and animation comments name the traced natives. A weapon is still only selected.
- `objects.rs`:
  - A door is found FiveM's way. The shared door's number is first tried as the game's own door
    hash (`_GET_DOOR_FROM_HASH`). Otherwise it is the door's model key, and the door is the
    object of that model within 2 m of its position (`GET_CLOSEST_OBJECT_OF_TYPE`, then
    `_GET_DOOR_FROM_ENTITY`).
  - The 64-bit handle goes back whole.
  - A lock not applied because the door is not found yet (not streamed in) is tried again on
    the next frame.
  - Props no longer call `CREATE_OBJECT`. `create` gives none until `romevi_game::spawn` makes
    objects.
- `romevi-session` `natives.rs`: the test that counts natives taking a 64-bit number now
  expects 26, not 17. The six door natives and three model-key natives were added.

## Follow-ups

1. **Objects in `romevi_game::spawn`.** Add `Creation::object`: task type
   `0x5A67CA801EB43EC7` and `VI_CREATE_OBJECT_ASYNC`'s 11 cells. Then `objects::create` starts
   one and polls it as `others.rs` does for peds and vehicles.
2. **Giving a weapon in `romevi_game::spawn`.** Same pattern: `VI_GIVE_ITEM_TO_PED_ASYNC`,
   10 cells, task type `0x8DD851918FCDCCA4`. Then `peds::apply` gives `detail.weapon` before
   selecting it.
3. **Animations.** Map `PLAY_ENTITY_SCRIPTED_ANIM`'s struct, then pass it with `Game::raw`.
   Its end shows as `GET_SCRIPT_TASK_STATUS(ped, 0x97)`.
4. **`CreateDoor` on the server.** It takes one number. The client now reads that number as a
   model key or a door hash, and HOSTING.md still says `doorHash`. FiveM's
   `AddDoorToSystem(doorHash, model, x, y, z)` keeps the resource's own hash apart from the
   model; the server could take both.

## What the game must confirm

- Doors:
  - `_SET_DOOR_LOCK_STATE`'s values (0 unlocked, 1 locked are assumed).
  - That `_GET_DOOR_FROM_ENTITY` gives the same handle `_GET_DOOR_FROM_HASH` does for a door
    of the map.
  - That a 2 m search finds a door's object from the position a resource gives.
- `GET_SCRIPT_TASK_STATUS`: its values other than 7. Whether a finished go-to reads 7 or keeps
  its last status; the go-to's end does not depend on this, as arriving ends it too.
- `ADD_RELATIONSHIP_GROUP`: that the group it writes out equals the name's hash, as the server
  assumes (`npcs.rs` uses `joaat(name)`).
- Armour: that `_GET_PED_TOTAL_ARMOUR` reads armour, and `SET_PED_ARMOUR`'s scale (× 1000).
- Weapons: everything about the give request beyond vicehook's working layout.
