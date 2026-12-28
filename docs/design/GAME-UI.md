# The game's own UI for server resources

For developers of the framework. How ROME VI shows the game's own prompts, list menu and notices
for server resources (`Interaction`, `Menu`, `Dialog`, `player:Notify`), and what it knows about
the game's functions behind them. Addresses are offsets from the image base of the one supported
build (`larp-image-b99f876b74d4a77f.dll`, game 1.0.2.1); the build never changes.

Sources: SixM (`mods/sixm/src/game_notice.rs`, `game_prompt.rs`, `game_interaction.rs`,
`list_menu.rs`; GPL-3.0-or-later), which has the recipes from VISE (Copyright (c) 2026 letilav0, MIT) and
vise-skate (Copyright (c) 2026 xdyujx, MIT); our own reading of the image with a disassembler;
the game's decoded script programs (kept outside the repository; the scripts that count calls and
arguments are in `tools/framework-re/ui/`).

Code taken from SixM lives only in the GPL paths of the root `LICENSE`: `crates/romevi-game/src/ui/`
and `crates/romevi-client/src/gameui/mod.rs`. The rest of the feature (the server, the protocol, the
client's menu and interaction logic in `crates/romevi-client/src/gameui/`) is ROME VI's own.

## 1. The rule

The game shows and reports; the server decides. A game reports only "interaction `id` was used",
"row `n` of menu opening `serial` was chosen / highlighted", "the menu of opening `serial` was
closed, and why", "dialog `id` was answered `n` or dismissed". The server checks every report
against what it sent (existence, visibility, bucket, distance, enabled, serial, rate) before a
resource hears it. Nothing a menu shows (a price, an item's data) comes back from the game.

Where the game cannot show something (a function below does not start with its bytes), the game
says so once a session (`ui.support`) and the server answers the resource `false, 'unsupported'`
(the owner's decision of 2026-12-15: no built-in page stands in).

## 2. Direct functions of the title

Each is compared with its bytes before its first call (`romevi_game::ui::code`); the first check
and the first call of each are written to `framework.log`. All of them were compared with the
image file on 2026-12-15 (`ROMEVI_GAME_IMAGE=<image> cargo test -p romevi-game ui::`): **all
match**.

| Function | Offset | First bytes | Used for |
| --- | --- | --- | --- |
| The message manager `fn() -> manager` | `+0x1390610` | `48 8B 05 ?? ?? ?? ?? C3` | Notices |
| Post a message record `fn(manager, type, record) -> id` | `+0x1CA1CD0` | `56 57 55 53 48 83 EC 38 4C 89 C6 45 8B 40 34` | Notices |
| The allocator `fn(size) -> block` | `+0x4F97130` | `BA 10 00 00 00 E9` | Notices |
| A message string field's setter `fn(field, const char*)` | `+0xC1B970` | `56 57 48 83 EC 28 48 89 CE 48 89 D1 BA FF FF FF FF` | Notices |
| The text size setting `fn() -> u32` | `+0x5CA0B10` | `48 83 EC 28 48 8B 05 ...`, to its end | Notices |
| Banner, big, tip, toast, card constructors `fn(record) -> record` | `+0x587B1A0`, `+0x237E6E0`, `+0x237EA50`, `+0x5A7A130`, `+0x237F0E0` | `56 48 83 EC 20 ...` (each with its type) | Notices |
| A prompt by handle `fn(handle) -> prompt` | `+0x29E8D30` | `56 48 83 EC 20 E8` | Button prompts' words |
| A prompt's plain-text setter `fn(prompt, 0, const char*)` | `+0x508D30` | `48 85 C9 74 12 4D 85 C0 75 05 E9` | Button prompts' words |
| An interaction's text setter `fn(id, const char*)` | `+0x20F48D0` | `41 56 56 57 53 48 83 EC 38 48 89 D3 E8` | Interactions' words |
| `DOES_TEXT_LABEL_EXIST`'s body (its `lea rdi, [lock]` names the text lock) | `+0x1CD5270` | `56 57 53 48 83 EC 30 48 8D 3D ?? ?? ?? ?? 89 CE 48 89 F9 E8` | List menu rows |
| A text entry by label hash `fn(selector*, label, by_hash, 0) -> entry` | `+0x37580D0` | `41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 78 C5 F9 7F 74 24 60` | List menu rows |
| A plain text entry's words getter (vtable slot 1) | `+0x3756770` | `48 8B 41 08 C5 F8 57 C0 ...` | List menu rows |
| Take / let go of a lock `fn(lock)` | `+0x4B40`, `+0x4D9DAB0` | (as `romevi_game::lock`) | All of them |
| A blip by its handle `fn(handle) -> blip` | `+0x15446D0` | `56 48 83 EC 20 89 CE E8` | Blips' labels |
| A text from words `fn(out, const char*, keep) -> text` | `+0x375E010` | `41 56 56 57 53 48 83 EC 28 48 89 D6 48 89 CF 31 C9 BA FF FF` | Blips' labels |
| A blip's name setter `fn(blip, const text*)` | `+0xC1B770` | `56 57 53 48 83 EC 20 8A 81 4B 01 00 00 48 89 D7 48 89 CE` | Blips' labels |
| A text freed `fn(text*)` | `+0xC1B950` | `56 48 83 EC 20 31 D2 48 89 CE E8` | Blips' labels |

The four blip label functions are `romevi_game::blip` (ROME VI's own research, not the ported
UI code), with their own image file check (`ROMEVI_GAME_IMAGE=<image> cargo test -p romevi-game
blip::`); a blip's name is a text `{char* words, u32 hash}` the blip copies, built and freed as
`_BLIP_SET_TEXT`'s worker does (`docs/design/NATIVES-TRACED.md`).

Message record layout (as SixM): category `+0x34`, buttons `+0x38`, two sounds `+0x3C`/`+0x40`,
type `+0x48`, seconds (f32) `+0x4C`; the words at a per-kind field (banner title `+0xD0`, big
`+0x60` and line `+0x58`, tip and toast `+0x60`, card title `+0x98` and line `+0xA8`); record
sizes `0xD8`, `0x70`, `0x68`, `0x68`, `0xC8`. The queue owns a posted record and frees a refused
one. `_CLEAR_MESSAGE_REQUEST(type, id)` takes one down.

## 3. Natives

All from the natives table (`crates/romevi-natives/data/natives.tsv`); names are proposed names,
the ids are what count.

| Native | Id | Use |
| --- | --- | --- |
| `_REGISTER_STANDALONE_INTERACTION(kind, position, entity, offset, b, b, i, b) -> id` | `80354D9FD1E3C19F` | An interaction; kind `0x86466347` is the plain press |
| `_GRANT_INTERACTION(id)` | `1E2183CFA8476A5B` | Make it live |
| `_GET_HAS_INTERACTION_BEEN_COMPLETED(id)` | `BBCAC00C33D6CC3C` | Polled: true while the press is held |
| `_REGISTER_INTERACTION_GROUP(kind, position, entity, offset, b, b, i, b, b) -> group` | `4C941FA2C85614FE` | Several options on one thing; the arguments of a standalone one and one more. The same kind on the same target gives the group that is there |
| `_ADD_INTERACTION_OPTION(group, kind) -> id` | `A484B343073ABC02` | One option; its kind decides its button. Its id works wherever an interaction's does |
| `_UNREGISTER_INTERACTION_GROUP(group)`, `_IS_INTERACTION_GROUP_VALID(group)` | `D00BBC05BA38C563`, `930F936E10AE013E` | Remove it with its options; ask whether it is there |
| `_HALT_INTERACTION(id)` | `E269CCAD7058F5EE` | Offer it but disabled (greyed); `_GRANT_INTERACTION` takes that back |
| `_INHIBIT_INTERACTION(id)`, `_INCLUDE_INTERACTION(id)` | `5960D85E51D7D4E1`, `9D6986B2C94D16FD` | Do not offer it at all; offer it again |
| `_DISABLE_PED_AMBIENT_INTERACTIONS(ped, 1 or 0)` | `4B82B05DFBDE3A99` | Take the game's own options off a person, or give them back |
| `_SET_PLAYER_ACTION_POINT_CONTEXT_NAME(group, text)` | `9D082B7562BFD308` | A name for a group; the text object as the raw cell |
| `_UNREGISTER_STANDALONE_INTERACTION(id)` | `00F6E2618E1D85F7` | Remove it |
| `IS_PLAYER_CONTROL_ON(id)` (misnamed) | `BF3072E0CFFAE89E` | "Is this interaction live" |
| `_SET_PLAYER_ACTION_PROMPT_HOLD_TIMING(id, a, b)` | `500B1E24F3ADC6D1` | Hold; see 4.2 |
| `_SET_PLAYER_ACTION_PROMPT_INTERACT_DISTANCE(id, metres)` | `FFF1E79D2F051FFC` | Reach |
| `_UI_PROMPT_REGISTER_BEGIN`, `_SET_TYPE`, `_SET_CONTROL_ACTION`, `_SET_STANDARD_MODE`, `_REGISTER_END`, `_IS_JUST_PRESSED`, `_IS_PRESSED`, `_DELETE` | (HUD) | The button prompt |
| `_TASK_CLEAR_LIST_MENU_ITEMS`, `_CREATE_LOCALIZED_TEXT(0, label, 0)`, `_INSERT_LIST_MENU_ITEM(text, 1, 1, 1, -1)`, `_INSERT_LIST_MENU_ITEM_WITH_SUBTEXT(text, subtext, 1, 1, 1, -1)`, `_UPDATE_LIST_MENU_ITEM_STATE(enabled, row)`, `_SET_ENTITY_LIST_MENU_HIGHLIGHT(row)`, `_OPEN_LIST_MENU_AT_COORDS(position, 0, 0)`, `_CLOSE_LIST_MENU` | (TASK, HUD) | The list menu |
| `IS_CONTROL_JUST_PRESSED(0, action)`, `DISABLE_CONTROL_ACTION(0, action, true)` | (PAD) | The menu's buttons; what acts behind it |
| `_CLEAR_MESSAGE_REQUEST(type, id)` | `028F05B3DB4CB0FA` | Take a notice down |
| `UILOG_SET_CACHED_OBJECTIVE(text)`, `_UILOG_PRINT_CACHED_OBJECTIVE(0)`, `_UILOG_CLEAR_CACHED_OBJECTIVE()` | (UILOG) | The objective line |

The text object `_CREATE_LOCALIZED_TEXT` gives is 64 bits (its handler writes the eight bytes its
worker `+0x3758AE0(out*, i, label, any)` filled); it is passed back by the framework as the raw
cell, never as a script number.

Control actions: `INPUT_CONTEXT_A` `5181713D` (the game's "use" button), menu up `911CB09E`,
down `4403F97F`, accept `43DBF61F`, cancel `308588E6`.

## 4. Readings without the game (phase 0)

1. **A text object from plain words.** `_CREATE_LOCALIZED_TEXT`'s handler only forwards to its
   worker (`+0x3758AE0`, which calls `+0x3758B00` with one more argument); no sibling native was
   found that takes a `const char*`. The list menu keeps the lead's way: **lending labels** (the
   owner accepted it). Twelve rarely shown labels (`INTERACT_DEFUSE`, `_THREATEN`, `_INTIMIDATE`,
   `_LOOT`, `_ROB`, `_INSPECT`, `_SEARCH`, `_SELL`, `_GIVE`, `_HELP`, `_BUY`, `_DRINK`) are
   pointed at our words while a menu or the objective is shown, and back when it closes.
2. **`_REGISTER_STANDALONE_INTERACTION`.** The argument order of the table matches the lead's
   call (kind, position, entity, offset, false, false, 0, false), except that with an entity the
   framework passes true for the first flag. The worker (`+0x45137E0`) makes a target with
   `+0x5430D40`: with that flag a target of kind 1, whose place (`+0x4FA06B0`, jump table
   `+0x6753258`) is the entity's place plus the offset turned by the entity's matrix; without it kind
   2, whose place is the vector itself, so an offset would be a place in the world. What the plain kind names and
   which option flags mean "no need to face it" or "on foot only" is not known: the framework
   decides "on foot" itself, and a resource that wants `facing = false` gets the button prompt
   (5.1). `_SET_PLAYER_ACTION_PROMPT_HOLD_TIMING(id, a, b)`'s worker (`+0x45115F0`) looks the
   interaction up and queues a command that keeps `a` and `b` as two 32-bit numbers; which is the
   hold time is for probe P2 (the framework passes `0, hold`).
3. **The dialog.** `_SHOW_DIALOG_WITH_OPTIONS`' handler calls its worker `+0x44CEE80(title,
   text, options*, flags) -> id`; `_REGISTER_DIALOG_CALLBACK` calls `+0x44D0F70(delegate)`. Where
   the answer is kept before the delegate runs was not found. **`Dialog.Ask` is shown on the list
   menu** (title as the menu's header, the text as a `card` notice, the choices as rows), which
   needs nothing new; the game's own dialog stays research.
4. **`_ON_SHOP_MENU_TOGGLED`.** Its handler calls `+0x3E9A4C0(open)`. Not hooked: a resource's
   menu closes (`'busy'`) when the runtime says the game's own menu or map is showing
   (`Image::native_ui`, bits 0 and 1), which also covers the pause menu. Whether a shop's screen
   sets that bit is for probe P6; the shop screen work (phase 6, `world-economy-plan.md`) can add
   the hook.
5. **`UILOG_SET_CACHED_OBJECTIVE`** takes one 64-bit value, checked against a range of the
   script heap (a script pointer to a text object); `player:SetObjective` lends one label and
   gives the text object of it (probe P4).

## 5. What each feature uses

### 5.1 Interactions

- **On an entity** (a shared vehicle, ped or object, or another player): the interaction manager,
  registered on this game's copy of it (`_REGISTER_STANDALONE_INTERACTION` with the plain kind,
  the words through `+0x20F48D0`, granted). The lead's recipe, seen working on this build.
- **At a position**: the interaction manager with entity 0 and the position (the game's own
  scripts do this), unless `facing = false` or the developer switch `ROMEVI_UI_POSITION_PROMPTS=1`
  is set: then the button prompt (types 7 and 17, shown anywhere) is made and deleted by the
  framework as the player comes within `radius` and leaves it. Probe P1 says which looks right.
- Both are registered only while the player is within the interaction's radius (and on foot when
  `onFoot`), and removed when they leave it; the manager decides by its own rule when it shows.
- A press: `_GET_HAS_INTERACTION_BEEN_COMPLETED` (true while held) or `_UI_PROMPT_IS_JUST_PRESSED`
  turns from false to true: one report. A hold on the button prompt is measured by the framework
  (`_UI_PROMPT_IS_PRESSED` for `hold` ms; no ring).
- The game drops an interaction when the script thread that made it ends; the framework's thread
  lasts the session, and `IS_PLAYER_CONTROL_ON(id)` is checked each second: one that is gone is
  made again.

- **Several options** are shown as the game's scripts show them (`gameui/interactions.rs`,
  `slots.rs`, `groups.rs`): a group of the interaction manager with an option for each button.
  - *On a person* (alive, not in a vehicle): a group in the focus, also for one option. The player
    holds `INPUT_INTERACT_LOCKON` (L2) and each option has one of the game's four buttons. The
    group's kind `0xE9046CE3` brings no options of its own; the options' kinds are `0xFA7CD27F`
    (Cross), `0x7C4E820A` (Square), `0xB001E5ED` (Triangle) and `0xF0D89AC9` (Circle).
  - *On a thing or a place*: the game's scripts use the focus on people only. Here they put
    several direct prompts in a group of kind `0xAF7C55A7`: `0x86466347` (Triangle, the plain
    interaction's), `0xCE0D4072` (Cross) and `0x0CEBE815` (Square). One option alone is the plain
    interaction as before.
  - *With `facing` off*: button prompts on `INPUT_CONTEXT_A`, `_X`, `_Y` and `_B`; all on the screen
    share the four buttons.
- The game has no group with more options than buttons. More go in pages of ours: the last button
  says "More".
- Everything on one person is one group, whichever resource or interaction it is of; on a thing, what is at the
  same offset. An option keeps its button while it is shown. Words, greying, coming and going
  change the options in place; only a button that goes from a hold to a press makes the group
  anew, as no script takes a hold back.
- **The game's own options on a person** go while ours are there, as the game's scripts do before
  they give a person options (`_DISABLE_PED_AMBIENT_INTERACTIONS`), and come back with the group's
  end. Joining the game's own group is not possible cleanly: removing ours would remove its. The settings that switch the
  game's own prompts (`world/systems/prompts.rs`) name other kinds and stay as they are.
- **The title** is given to the group in the focus as its context name. The game's scripts do that at a
  few places only: where it shows is for the look in the game.
- **A greyed option** has its description after its label, as a prompt has one line.
- **An older game** has none of this: it reads the one prompt of `ui.interactions`, and its press
  opens the list menu (5.2), driven by the server (`world/gameui/uses.rs`).

### 5.2 The list menu

One menu at a time per game, run by the framework: it reads the menu buttons itself, keeps the
highlighted row and moves the game's highlight. Up to eleven labels are lent per page (the
twelfth is the objective line's): one for the
header (the menu's title, or a category's name, with the page as `2/3`), one per row, and one more
per row that has a second line (its price and description, `_INSERT_LIST_MENU_ITEM_WITH_SUBTEXT`).
A page holds as many rows as its labels allow; moving down past the last row turns the page,
up past the first turns it back. A row of a category opens it; back returns to the list; back on
the list closes the menu (`'back'`). Disabled rows are greyed (`_UPDATE_LIST_MENU_ITEM_STATE`) and
accept does nothing on them. While a menu is open, attack, aim, enter vehicle, melee, the phone
and the use button are disabled each frame (the weapon wheel's action was not found in the
table). The code: `crates/romevi-client/src/gameui/` (`runner.rs` the pages and buttons, `menu.rs`
the reports, `interactions.rs` making and taking away, `mod.rs` the game's side).

### 5.3 Notices

The five kinds as SixM posts them, at most 30 s. What each is and has room for was read in the
game's own layout and style files (2160 lines high; the letter sizes are those of the normal text
size, and go up to 84 with the player's setting):

| Kind | Type, the game's feed | Place | Its text |
| --- | --- | --- | --- |
| `tip` | 4, help (`help_feedcat_general`) | Top left, under the first 519 lines | 816 wide, letters of 48, wraps, no limit of height and no "…" |
| `toast` | 11, ticker (`ticker_feedcat_general`) | Right, half way up; a list | Up to 1200 wide, letters of 52, wraps, no limit and no "…" |
| `card` | 12, toast (`toast_feedcat_general`) | Top right | Title: one line of 692, then "…". Text: 692 by 160, which is two lines, then "…". The picture's place at its side stays |
| the same, `toast_feedcat_skinny` | 12 | Top right, no title | Up to 1088 by 280, about four lines, then "…" |
| `big` | 1, central (`+0x60` the headline, `+0x58` the line under it, `+0x68` one over it) | Middle | Headline: one line in capitals of 160. The line under it wraps at 2000 |
| `banner` | 0, area name (`areaname_feedcat_general`) | Top middle | One line, then "…" |

Until 2026-12-25 a long text on a card was cut after two lines. Now `ui/notice_fit.rs` chooses: a
kind without room for the words gives way to the help box, which the game itself uses for its long
instructions (up to 433 letters). The default kind is the help box for the same reason. The rooms
are counted in letters, on the safe side.

The player's text size (`+0x5CA0B10`, `fn() -> 1..=4`: small, which is the normal one, medium, large,
extra large) is read before each notice. Seen in the game on 2026-12-26 at extra large, 1920x1080: a
help box of 200 letters just whole on twelve lines, under a title cut; a toast cut after about 117
letters; a card's text cut after its first line; a skinny toast after two lines (47 letters);
a banner of 40 whole. At large the help
box of 200 under a title was whole. Medium was not seen; it has large's rooms. A tip or toast over
its room comes in parts, each posted once the one before it is gone (`gameui/notices.rs`): posted
together, the ticker showed them at once with the last on top, and the skinny toasts after the first
never came.

The game's own scripts give these fields words with its marks in them (`~b~`, `~n~`,
`~INPUT_...~`), so ours may have them; any other `~` becomes a dash. Conditions in the game's files
refuse a post (id 0): help and ticker when the player turned them off in the settings, help also
while the death camera runs. A refused tip is posted as skinny toasts, a long one in parts.

The text fields read HTML too: a `<b>` in a resource's words was gone and made the rest bold (seen in
the game, 2026-12-25). The reader of that (`+0x458D9B0`) knows `&lt;`, `&gt;`, `&amp;`, `&quot;`,
`&apos;`, `&nbsp;` and `&#...;`, so `notice.rs` posts `<`, `>` and `&` as the first three. Whether the
labels of menus, interactions, prompts and blips are read the same way was not seen: there `<` and
`>` become the look-alikes U+2039 and U+203A (`ui::plain_words`).

The game draws text with one font library for its language (`gfxfontlib_efigs`, and one each for
Japanese, Korean and the two Chinese). None has a Hebrew, Arabic or Thai letter, and Japanese ones
are only in the Japanese library: letters a library lacks show as empty boxes.

## 6. Probes (for the owner)

`interaction-probe` (a server resource, in the owner's test server under `resources/[probes]/`)
and its `HOW-TO.md` cover P1 to P6 and the checks C1 to C9 of the plan.

| | Go / no-go before the game | What decides it in the game |
| --- | --- | --- |
| P1 interactions | Go: every function matches; entity interactions are the lead's | Position interactions through the manager, or the prompt switch |
| P2 hold | Go, with the two numbers unknown | Which number is the hold |
| P3 list menu | Go: the lead's recipe; subtext rows and the header row are new | Rows, second lines, header, paging, buttons |
| P4 notices, objective | Go for notices (the lead's five kinds); objective unknown | The objective line |
| P5 dialog | Shown on the list menu | Answer and dismiss |
| P6 the game's own UI | `native_ui` read each frame | Pause menu, map, phone, shops |

## 7. The pause menu

Read in the image and in a memory dump of this build, not seen in the game unless said so. The code
is `romevi-game/src/ui/pause/`; every function and table it names is compared with its bytes once,
at attach.

- **Screens.** One manager (global `+0x999ABD8`) keeps the UI apps in a table sorted by hash; an
  app's phase byte (`+0x3A`) is 1 while it is off screen and 2 while it is on. `pause_menu` is
  `0x01C46AD2`, Settings `0x72417E17`. Opening a screen from another thread than the manager's
  queues it (`+0x23098A0`).
- **Closing a screen** (`romevi-game/src/ui/pause/close.rs`) is a message to the same
  manager, queued from any other thread. The game closes its pause menu with it itself. The manager keeps
  which screen opened which; asked so, the opener goes too, so a page (the map, Settings) and
  the pause menu under it go in one call. The menu's own code for its end runs then, which gives the game
  its time back.
- **Where a press on the first list leads** is a state machine in the `pause_menu` app (`+0x68`).
  Its list state (`0x81195955`) maps eleven events to states: `0x0FD0408D` to Settings,
  `0xEA9B3FD6` to the map, `0x0D05CB14` to help.
- **The page is a layout file** (the page `SCRN_PauseMenu`), read in the game's own files. Its
  widgets are not in a memory dump taken in play, so it is taken to be built anew at each opening.
  Its first list (`STACK_Navigation_Root_Index`) holds six rows, in this
  order: Map, Game, Store, Help, Photo Studio, Settings. Each is a widget named
  `PREFAB_List_Item_...` with its label below it. Game opens the page's other list
  (`SS_SaveGame_Index_Open`): Save Game, Load Game, New Game, Exit Game. The layout ties `Visible`
  of the Store row, and `Enabled` of Map, Help and Photo Studio, to values the game keeps.
- **A widget's fields** (memory dump and code): its layout name's hash `+0x134` (the usual hash,
  but of the name as written, capitals kept), its parent `+0x70`, its own `Visible` `+0x154`,
  whether it is really seen `+0x155` (its own and every parent's). `Visible` is set by
  `+0xB844A0(widget, visible)`; a hidden widget has no size, no margins and takes no focus.
- **Settings.** The screen makes its tabs in one call and fills one tab at a time into one model.
  The fill first gives every row of the tab before back to the pool, then clears the sections, so
  a tab built again leaks no row. **The pool has 80 rows in this build, for the whole screen**; an
  empty pool runs into a breakpoint, so it is asked for room before each row of ours.
- **Order.** Sections and rows are sorted when a tab was filled, each by its own order number, the
  highest first; rows with the same number keep their order only in short sections.
- **All tabs are built, not only the open one:** looking for a section by its heading fills each tab
  in turn in the same model. A tab being filled is no sign that the player sees it: the page
  (global `+0x78AEF40`, 0 while there is none) says which tab is open.
- **Texts** are looked up by hash; a plain text is `{the game's own class, words}`. A text object of
  a widget keeps the address of the words for as long as it lives.

**Resources' pages** (`PausePage`) are tabs after the game's own in Settings. The server's pages
are kept in `romevi-client/src/gameui/pause/` (`tabs.rs` which page is where, `view.rs` how it
looks) and written as numbers and words to a fixed model (`ui/pause/model.rs`), which the hooks
read (`ui/pause/pages.rs`): the tabs are added after the game made its own, a tab's rows are made
inside the game's own fill, on its UI thread. A press is the accept event with the player on a
button of ours. Which row that is, the page itself says when the press comes (`ui/pause/focus.rs`):
the list writes its focused row's number to `page+0x1B70`, and it counts the rows that are not
hidden of the shown sections of the model at `page+0x1008`, without the headings. (Until 2026-12-25
the framework remembered the row from the focus messages. In the owner's test of a page with one
button it had none, and the press did nothing.) `framework.log` says each step, in lines starting
`pause menu:`: the page on screen, accept heard and on which row, and what the server is
told. A switch or a gauge is known by the address of its value, which is ours. The game's own
switch and gauge are made from a copy of a reference in a row the game made (a gauge with ten
steps, by the lowest and highest value and the step the game keeps in it); until one was made, a
button that says its value stands for them. The same press is also looked for with the game's
accept control each frame, and counts once.

**The Store entry's words** (`PauseMenu.SetGameEntry`): its label is learned as the first page is
attached (the third entry of the list whose sixth is Settings), and the text lookup answers a
server's words for it. The game's text table is never written, so there is nothing to put back. A
list of another shape leaves the entry alone, and the server is told.

**The Game entry** is not there while the player is on a server (`ui/pause/game_entry.rs`, fixed,
no setting and no script API): nothing behind it is a server's. As the page is attached, the row
is known by the names of the page, the list and the row and by its label, and hidden with the
game's own setter. The setter's bytes and the class of the stage above the page are checked at
attach; a page of another shape, or one on no stage, is left alone with a warning in
`framework.log`. The page is built again at the next opening, so off a server the entry is back
then, and a menu open while the player joins or leaves changes at its next opening. Nothing else
leads to that list: the four events of its rows (`to_game_save` and the others) come only from
them, and no script program opens the save and load screen (`saveload_menu`, `0xB16658E1`). The code
opens that screen itself in one place, a step of the game's own loading (`+0x21B74D9`); when that
step runs was not traced.

`ROMEVI_PAUSE_PROBE` turns on a developer's probe that writes what the menu does to
`framework.log` (lines starting `pause probe:`): `1` only looks, `tab` adds a tab of its own to
Settings, `only` shows that tab alone every other time, `open` opens Settings from play.
