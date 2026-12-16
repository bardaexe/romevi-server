# Phase B, package B-g: the script runtime (behaviour specification)

This is what the writer of package B-g gets, besides the tree with the listed items removed. It
says what each removed item must do, not how it was written. Where it says "the writer
chooses", any structure that keeps the stated behaviour is right. Stubs in the tree are tagged
`B-g §<section> <item>`; the sections below use the same numbers.

## 0. Overview

### 0.1 Files

| Crate | Files |
|---|---|
| `romevi-script` | `src/runtime.rs`, `src/sandbox.rs`, `src/scheduler.rs`, `src/exports.rs`, `src/manifest.rs`, `src/output.rs`, `src/commands.rs`, `src/lib.rs`, `src/classes.rs` (two functions), test helpers in `src/ingame/game/tests.rs`, `src/natives.rs`, `src/profiles.rs`, `src/http/tests.rs`, `tests/api.rs`, `tests/presence.rs`, `tests/ready.rs`, `tests/web.rs`, `tests/runtime.rs`, `Cargo.toml` |
| `romevi-script-loader` | `src/lib.rs`, `Cargo.toml` |
| `romevi-script-plugin` | `src/lib.rs`, `src/native.rs`, `src/tests.rs`, `include/romevi_script.h`, `Cargo.toml` |

### 0.2 Items removed (one line each)

- runtime.rs: `ScriptPlayer` (§1.1), `Outbound` (§1.2), `Game` (§1.3), `State` (§1.4),
  `Resource` (§1.5), `Initializer` (gone, writer chooses), `Runtime` struct (§1.6), `new` (§1.7),
  `configure` (§1.8), `also_configure` (§1.9), `start` (§1.10), `stop` (§1.11), `names` (§1.12),
  `set_players` (§1.13), `presence` (§1.14), `tick` (§1.15), `drain` (§1.16), `record` (§1.17),
  `Drop for Runtime` (§1.18), `install_require` (§1.19), test helper `bundle` (§10.1), four
  lifecycle tests (§12.1).
- sandbox.rs: `MEMORY_LIMIT`, `INSTRUCTIONS` (§2.1), `Sandbox` (§2.2), `new` (§2.3),
  `with_budget` (§2.4), `resume` (§2.5), `exec` (§2.6).
- scheduler.rs: `Task` (§3.1), `tick` (§3.2), test helper `started` (§10.1).
- classes.rs: `delay` (§3.3), `keep_waiting` (§3.4).
- exports.rs: `Endpoint` (§4.1), `ExportRegistry` and `lock` (§4.2), `remove` (§4.3),
  `register` (§4.4), `Transfer` (§4.5), `Transfer::values` (§4.6), `Transfer::value` (§4.7).
- manifest.rs: `Manifest` (§5.1), the key functions (`install`, §5.2), `read` (§5.3),
  `located` (§5.4).
- output.rs: `install` (`print`, §6).
- commands.rs: `Runtime::command` (§7).
- loader lib.rs: `NativeBridge` (§8.1), the four private fn-pointer types (writer chooses),
  `Error` (§8.2), `Request` (§8.3), `Callback` (§8.4), `Log` (§8.5), `Plugin` (§8.6) and all its
  methods (§8.7-8.9), `Drop for Plugin` (§8.10).
- plugin lib.rs: `MAX_PACKET`, `NEXT`, `INSTANCES`, `Instance`, `instances` (§9.2),
  `romevi_script_abi_version` (§9.3), `romevi_script_create` (§9.4), `romevi_script_request`
  and `submit` (§9.5), `romevi_script_read` (§9.6), `romevi_script_destroy` (§9.7), `Request` and
  `Instance::apply` (§9.8), `Output` (§9.9).
- plugin native.rs: `NativeBridge`, `Bridge`, `Bridge::call`, `Game for Bridge` (§9.10).
- plugin tests.rs: helpers `submit`, `submit_status` (§10.2), the ABI test (§12.3).
- header `romevi_script.h`: lines of the interface block (§9.1).
- tests/runtime.rs: helpers `bundle`, `with_manifest` (§10.1), four tests (§12.2).
- Resource-builder helpers in other test files (§10.1).
- crate-root lines of `lib.rs` (§11.1); the three `Cargo.toml` files (§11.2).

### 0.3 Names and signatures that must stay

Callers outside the removed set use these; keep them exactly.

`romevi_script` (public): `Runtime::new() -> Runtime`, `Runtime::configure(&mut self, impl Fn(&str,
&mlua::Lua) -> mlua::Result<()> + Send + Sync + 'static)`, `Runtime::also_configure(same)`,
`Runtime::start(&mut self, &CachedResource) -> mlua::Result<()>`, `Runtime::stop(&mut self,
&str) -> mlua::Result<()>`, `Runtime::names(&self) -> Vec<String>`, `Runtime::set_players(&self,
&[ScriptPlayer])`, `Runtime::presence(&self, u64) -> Option<Presence>`, `Runtime::tick(&mut
self, Duration, Duration)`, `Runtime::drain(&mut self) -> Vec<Outbound>`, `Runtime::command(&mut
self, u64, &str, bool) -> mlua::Result<()>`, the public field `Runtime::errors:
VecDeque<String>`, `ScriptPlayer` and its fields, `Outbound` and its variants, `Game`,
`manifest::Manifest` and its fields, `pub use mlua`, `sandbox::{MEMORY_LIMIT, INSTRUCTIONS}`
(crate-visible module, public constants).

`romevi_script` (crate-internal, used by surviving modules): `Runtime` fields `resources`,
`exports`, `joined`, `http_limits`, `order`, `now`, `last_tick` (plus `convars`, `aces` used by
the kept owner methods in runtime.rs); `Runtime::record(&mut self, String)`; `State` and every
field; `Resource { vm, state }`; `Sandbox { lua (pub), budget, exhausted }`, `Sandbox::new`,
`with_budget`, `resume`, `exec`; `scheduler::Task { thread, due }`, `scheduler::tick`;
`classes::delay`, `classes::keep_waiting`; `exports::ExportRegistry` (`Clone + Default`), its
`lock`, `alive` (kept), `remove`; `exports::register`; `exports::Transfer { origin, target, alive
}`, `Transfer::values`, `Transfer::value` (called by the kept `Transfer::object`);
`Endpoint { lua, functions, alive, waiting, next }`; `output::install`; `Manifest::read` (called
by the kept `parse`, returning the kept `enum Read`).

`romevi_script_loader` (public): `NativeBridge`, `Error`, `Callback`, `Log`, `Output` (kept),
`Plugin` and `load`, `define`, `forget`, `run`, `send`, `cancel`, `frame`, `callback`.

`romevi_script_plugin`: the five C symbols (§9.1), `pub use native::NativeBridge`, `ABI_VERSION`
(kept, 4).

### 0.4 What the writer must know about the surrounding code

- **Who drives the runtime.** `romevi-server` (`crates/romevi-server/src/resources/host.rs`)
  owns one `Runtime`: it starts and stops resources, calls `set_players` whenever the player list
  changes and after each start, calls `tick` every server frame with a time budget, takes
  `drain()` and acts on each `Outbound`, reads and empties `errors`, and runs commands. A start
  error is shown through `romevi_script::describe_failure(name, &error)` (failure.rs): an
  `mlua::Error::ExternalError` is shown as its `Display`, a `MemoryError` and the text
  `resource instruction limit` get friendly sentences, and `resource/file.lua:3: message` is
  rewritten to `file.lua line 3: message`. That is why chunk names are `@<resource>/<path>`.
- **The class layer.** `classes.rs` and the Lua files in `src/api/` (owner code) build the
  scripting API on a table of primitives `P`. `classes::install(resource, Context { name,
  bundle, convars, aces, exports, budget })` puts the core and every stream's primitives on `P`;
  `classes::part(lua, owner, f)` runs one initializer and, in debug builds, fails the start when
  it replaces a name another part set (the message names both owners, e.g. `P.playerIds:
  Runtime::also_configure's initializer 1 replaced what players.rs set`); `classes::load` runs
  the class files; `classes::exec(resource, bytes, (chunk_name, path), loaded)` runs one
  script's top level as a thread that may wait; `classes::waitable(lua, thread)` lets a thread
  wait; `classes::tick_timers` and `classes::unhandled_rejections` give error lines;
  `Runtime::started`/`stopping`/`before_tick`/`fire`/`fire_with` live in classes.rs.
- **Hooks into other modules.** `http::setup(resource, limits)`, `Runtime::deliver_http()`
  (http.rs); `ingame::server::open(resource, scripts_by_path)` and `ingame::server::finish(resource,
  name) -> warnings`, `Runtime::stop_functions(name)` (ingame/server.rs); `Runtime::nui_hook`
  (nui.rs); `Runtime::expire_natives(now)` (natives.rs); `Runtime::expire_profiles(now)`
  (profiles.rs); `crate::presence::EVERYONE` (= -1), `Presence::overlay`, `Presence::is_empty`
  (presence.rs); `failure::QUIET` (= `"(ended quietly) "`), `failure::in_handler`,
  `failure::message` (failure.rs).
- **Shared budget.** All resources of one `Runtime` run one at a time and share one instruction
  budget counter (`Arc<AtomicUsize>`). The same counter goes into every resource's sandbox and
  into `classes::Context::budget`: `exports::step` (kept) resumes another resource's thread
  directly and then reads that counter to see whether the run is out of instructions (§2.5).
  `pattern.rs` (kept) charges its matcher steps to the same counter and sets it to 0 to stop a
  thread. `ingame::Runner` (kept) makes its own counter for the game side.
- **mlua 0.11** (`lua54`, `vendored`, `serialize`, `send`). Values (`Function`, `Table`, ...) do
  not keep a Lua state alive; only `Lua` handles do. Cross-resource structures must hold
  `WeakLua`, never a `Lua` of another resource, so that a stopped resource's state is freed
  (§1.11, §4).
- The owner's documentation of this behaviour: `docs/design/SCRIPT-API.md` (3.14 `Resource`,
  3.22 `Thread`, 8.3.2 "Readings taken in phase 2": `print`, "A listed script runs once"),
  `docs/site/developers/server-scripts.md` ("The sandbox", "print", `require`),
  `docs/site/developers/manifest.md`, `docs/framework/SECURITY.md` ("The Lua sandbox"),
  `docs/site/developers/debugging.md`.

---

## 1. The runtime (`src/runtime.rs`)

### 1.1 `ScriptPlayer`

A player as the server lists them for scripts. `pub struct`, derives `Clone` and `Debug`. All
fields public:

| Field | Type | Meaning |
|---|---|---|
| `id` | `u64` | The player's id in the session. |
| `name` | `String` | Their in-game name. |
| `identifier` | `Option<String>` | `romevi:<profile id>` when known. |
| `coords` | `Option<[f32; 3]>` | Their position as the server last accepted it; none until a pose exists. |
| `dead` | `Option<bool>` | Death state of the accepted motion; none until a pose exists. |
| `admin` | `bool` | Member of `group.admin` (the server's owner, or made a member in permissions.cfg or at the console). |
| `account` | `Option<String>` | The portal account id they signed in with (gives `account:<id>` among identifiers and the principal `identifier.account:<id>`). |
| `health` | `Option<f32>` | Health as the server keeps it, in game units; none until their game reported it. |

The kept method `identifiers()` reads `account` and `identifier`.

### 1.2 `Outbound`

What the runtime hands the server (`drain`). `pub enum`, derives `Clone, Debug,
serde::Serialize, serde::Deserialize`, serde-tagged with `tag = "direction"` and
`rename_all = "snake_case"`. Variants and fields (keep names, types and this order):

| Variant | Fields | Meaning |
|---|---|---|
| `Log` | `resource: String, message: String` | A line for the server console (a script's `print`, a start warning). |
| `Debug` | `resource: String, message: String` | A debug-level log line: something that went wrong for a resource without being its script's error (a failed HTTP request, a waiting thread that ended quietly). |
| `Drop` | `player: u64, reason: String` | Remove the player from the server. |
| `Teleport` | `player: u64, coords: [f32; 3]` | Move the player. |
| `Spawn` | `player: u64, position: [f32; 3], heading: f32` | Put the player in the world; the server shows them once their game confirms. |
| `Despawn` | `player: u64` | Take the player out of the world until spawned again. |
| `Fight` | `resource: String, rule: FightRule` | A rule for fights between players set by this resource; its rules go when it stops. |
| `Command` | `resource: String, line: String, player: Option<u64>` | `Command.Run`: run as `resource.<name>` if its ACEs allow; with a player, as that player. |
| `Reply` | `resource: String, player: u64, text: String` | A command handler's answer; player 0 is the console (printed); a player's goes to `Command.OnReply`. |
| `NuiMessage` | `target: i64, resource: String, data: serde_json::Value` | `Nui.Send` to the resource's page in a player's game (-1: everyone). |
| `NuiFocus` | `target: i64, resource: String, focus: bool, cursor: bool` | `Nui.SetFocus`. |
| `Native` | `target: i64, id: u64, hash: u64, args: Vec<serde_json::Value>, resource: String` | Run a native in a player's game (-1: everyone); `id` 0 wants no answer, otherwise `Runtime::native_result` takes it. |
| `Blast` | `resource: String, blast: crate::blasts::Blast` | A rule or order for explosions, projectiles and fire. |
| `NuiReply` | `player: u64, id: u64, status: u16, body: serde_json::Value` | What a `Nui.OnCallback` handler answered the page with. |
| `Define` | `target: u64, resource: String, function: romevi_session::packet::Function` | Give a player's game an in-game function of the resource. |
| `Forget` | `resource: String` | The resource stopped: every game forgets its in-game functions and runs. |
| `Run` | `player: u64, resource: String, task: u64, function: String, args: Vec<serde_json::Value>` | Run an in-game function (its hash, or a built-in name) in a player's game. |
| `Send` | `player: u64, resource: String, task: u64, data: serde_json::Value` | `task:Send(data)`. |
| `Cancel` | `player: u64, resource: String, task: u64` | `task:Cancel()`. |
| `Profile` | `player: u64, id: u64, fields: Vec<String>, resource: String` | `player:GetProfile`: ask the portal; `Runtime::profile_result` takes the answer for `id`. |

### 1.3 `Game`

The game an in-game function runs in. `pub trait Game: Send + Sync` with one required method:
`fn invoke(&self, resource: &str, hash: u64, args: Vec<serde_json::Value>) ->
Result<Vec<serde_json::Value>, String>`: run the native registered as `hash`, with arguments in
the wire form of `romevi_session::natives`, for a script of `resource`; its results, or why not.
Implemented by the plugin's bridge (§9.10), by `surface.rs`'s `NoGame` and by test fakes.

### 1.4 `State`

One resource's mutable state, shared between its Lua callbacks and the runtime as
`Arc<Mutex<State>>`. `pub(crate) struct`, derives `Default`; every field is `pub` (crate) and
read by surviving modules. Default is all empty / zero.

| Field | Type | Holds |
|---|---|---|
| `tasks` | `Vec<scheduler::Task>` | Waiting threads (§3). |
| `outgoing` | `VecDeque<Outbound>` | What the resource queued for the server. |
| `players` | `Vec<ScriptPlayer>` | The player list as last given (§1.13). |
| `now` | `Duration` | The runtime's clock at the last tick. |
| `commands` | `BTreeMap<String, (mlua::Function, bool)>` | Registered commands: handler and "restricted". |
| `specs` | `BTreeMap<String, crate::CommandSpec>` | Descriptions of described commands. |
| `hooks` | `Vec<Hook>` | Hooks registered since the server last read them. |
| `presence` | `BTreeMap<i64, crate::Presence>` | Discord presence this resource set, by player id (-1: everyone). |
| `natives` | `BTreeMap<u64, crate::natives::Waiting>` | Natives awaiting an answer, by call id. |
| `profiles` | `BTreeMap<u64, crate::profiles::Asking>` | `player:GetProfile` calls awaiting the portal. |
| `functions` | `crate::ingame::server::Functions` | In-game functions and their runs. |
| `http` | `crate::http::Requests` | HTTP requests. |
| `timers` | `Vec<crate::classes::TimerEntry>` | `Timer.After`/`Timer.Every`. |
| `next_timer` | `u64` | Next timer id. |
| `emitted` | `VecDeque<(String, mlua::Table)>` | `Event.Emit` calls not yet delivered. |
| `listening` | `BTreeMap<String, i64>` | Handler count by hook id. |

### 1.5 `Resource`

`pub(crate) struct Resource` with `pub vm: Sandbox` (the resource's Lua state) and
`pub state: Arc<Mutex<State>>`. The kept `Resource::bare(vm)` builds one with a default state;
`ingame/game.rs` uses it too.

### 1.6 The `Runtime` struct

`pub struct Runtime`. Fields the surviving code needs (names, types and visibility fixed):

| Field | Type | Visibility | Meaning |
|---|---|---|---|
| `resources` | `BTreeMap<String, Resource>` | `pub(crate)` | Running resources by name. Iteration in name order is relied on (§1.12, §7). |
| `exports` | `ExportRegistry` | `pub(crate)` | §4. |
| `errors` | `VecDeque<String>` | `pub` | Script errors for the server to log; at most 64, oldest dropped (§1.17). |
| `convars` | `Convars` | private | Server settings shared with the console (`use_convars`, `convars`). |
| `aces` | `crate::ace::Aces` | private | Permissions (`use_permissions`, `permissions`). |
| `joined` | `BTreeSet<u64>` | `pub(crate)` | Players whose games take in-game functions. |
| `http_limits` | `crate::http::Limits` | `pub(crate)` | Limits for scripts' HTTP. |
| `order` | `Vec<String>` | `pub(crate)` | Running resources in the order they started (the order hooks fire in). |
| `now` | `Duration` | `pub(crate)` | The time of the last tick. |
| `last_tick` | `Option<Duration>` | `pub(crate)` | When `Server.OnTick` last fired. |

Besides these the runtime needs (writer chooses names and form): the shared instruction budget
counter (§0.4), the primary initializer and the list of further initializers (§1.8-1.9), the
round-robin position for ticks (§1.15), the runtime's own outgoing queue (§1.11, §1.16, §1.17),
and the last player list given to `set_players` (§1.13). The runtime must stay usable from the
server's resource thread (it is moved there), as today.

### 1.7 `Runtime::new`

`pub fn new() -> Self`: no resources, empty export registry, a budget counter holding
`INSTRUCTIONS`, no initializers, round-robin position 0, empty queues and error list, default
convars, default ACEs, no joined players, default HTTP limits, empty start order, `now` zero,
`last_tick` none, empty player list. `impl Default for Runtime` (kept) calls it.

### 1.8 `Runtime::configure`

`pub fn configure(&mut self, initialize: impl Fn(&str, &mlua::Lua) -> mlua::Result<()> + Send +
Sync + 'static)`: sets the primary initializer, replacing an earlier one given here (not those of
§1.9). It runs for each resource started afterwards, with the resource's name and Lua state
(§1.10). `romevi-server` uses it to add its primitives.

### 1.9 `Runtime::also_configure`

Same signature as §1.8. Appends one more initializer; they run after the primary one, in the
order added, and are never replaced. Each part of the server adds its own classes' primitives
this way. Owner tests: `tests/api.rs::no_part_of_the_api_takes_another_parts_name_on_p` (checks
the owner names `Runtime::configure's initializer` and `Runtime::also_configure's initializer
<n>`, n counting from 1).

### 1.10 `Runtime::start`

`pub fn start(&mut self, bundle: &CachedResource) -> mlua::Result<()>`. Starts the resource whose
files `bundle` holds (`bundle.info.name`, `bundle.files`: path → bytes).

Refusals, before anything is created:

| Case | Error |
|---|---|
| The name fails `romevi_session::resource::check_name` | that error, wrapped as `mlua::Error::external` |
| A resource of that name is running | runtime error `resource already started` |
| No `manifest.lua` among the files | runtime error `the resource has no manifest.lua` |
| `Manifest::parse` refuses it | the `ManifestError`, wrapped as `mlua::Error::external` (its text is `manifest.lua:<line>: <message>`) |

Then a new sandbox is made with the runtime's shared budget counter (§2.4) and a default state,
and the resource is prepared in this order (the order matters to the surviving modules):

1. The state gets a copy of the last player list given to `set_players` and the runtime's
   current `now`, so the resource sees who is here and the time from its first line.
2. `print` is installed (§6).
3. The resource is registered with the export registry under its name (§4.4).
4. `http::setup(resource, http_limits)`.
5. `classes::install(resource, Context { name, bundle, convars, aces, exports, budget })` with
   clones of the runtime's shared convars, ACEs, export registry and budget counter.
6. The primary initializer, if any, through `classes::part(lua, "Runtime::configure's
   initializer", ...)`; then each further initializer i (1-based) through `classes::part(lua,
   "Runtime::also_configure's initializer i", ...)`. Each gets the resource name and its Lua.
7. `classes::load(resource)`.
8. `require` is installed (§1.19); it gives back the shared "scripts that ran" table.
9. `ingame::server::open(resource, scripts)` with, for each path in the manifest's `scripts`
   that is among the files and is valid UTF-8, its text (others are left out here).
10. The state's `functions.joined` becomes a copy of the runtime's `joined`.
11. Each path of the manifest's `scripts`, in order: if it is not among the files, the start fails
    with runtime error `missing script <path>`; if the "scripts that ran" table already has the
    path (an earlier script required it), it is skipped; otherwise the path is marked there and
    the script runs through `classes::exec(resource, bytes, ("@<name>/<path>", path), table)`.
12. `ingame::server::finish(resource, name)` gives warnings; each is queued on the resource as
    `Outbound::Log { resource: name, message: "warning: <text>" }`.

If any step fails: the name is removed from the export registry (should that removal itself fail,
the runtime records `<name> startup cleanup: <error>` with §1.17); the error of the failed step is
returned; nothing of the resource is kept, so its Lua state is freed. A later start of the same
name must work (owner of the test: §12.1, "failed initializer").

On success: the resource is added to `resources`, its name is appended to `order`, and
`Resource.OnStarted` fires for it (`self.started(name)`, classes.rs), in every listening
resource including itself.

### 1.11 `Runtime::stop`

`pub fn stop(&mut self, name: &str) -> mlua::Result<()>`.

- Not running → runtime error `resource is not running`.
- `Resource.OnStopping` fires first (`self.stopping(name)`), while the resource is still running,
  so it hears its own stop; then `self.stop_functions(name)` (its runs fail and games are told to
  forget its functions).
- Its name leaves `order`; the resource leaves `resources`. What it still had queued in
  `outgoing` moves to the runtime's own outgoing queue, so `drain` still returns it. That queue
  holds at most 256 entries: if moving makes it longer, it is cut to 256 and the runtime records
  `resource stop event limit` (§1.17).
- It is removed from the export registry (§4.3) whether or not the previous step failed. The
  result is the first error of the two (a poisoned state lock is an error with the lock's message).
- After `stop` returns, nothing may keep the resource's Lua state alive: its threads, handlers,
  commands, timers go with it, and other resources' imported proxies of its exports hold it only
  weakly (§4). A proxy called afterwards raises `export resource stopped`.

### 1.12 `Runtime::names`

`pub fn names(&self) -> Vec<String>`: the running resources' names in name (byte-wise) order.

### 1.13 `Runtime::set_players`

`pub fn set_players(&self, players: &[ScriptPlayer])` (note: `&self`). Keeps a copy for resources
that start later (§1.10 step 1), and gives each running resource a copy as its `players`. In each
running resource, presence entries (§1.4 `presence`) are dropped unless their key is
`presence::EVERYONE` (-1) or the id of a listed player: a player who left takes their presence
with them. A poisoned lock is skipped silently.

### 1.14 `Runtime::presence`

`pub fn presence(&self, player: u64) -> Option<crate::Presence>`: the Discord presence the running
resources set for `player`. Start from an empty `Presence`; overlay (`Presence::overlay`) every
running resource's entry for `EVERYONE` (resources in name order), then every running resource's
entry for the player's own id (name order). None when the result is empty (`is_empty`), or when
the id does not fit an `i64`. Owner tests: `tests/presence.rs`.

### 1.15 `Runtime::tick`

`pub fn tick(&mut self, now: Duration, budget: Duration)`. `now` is the server's clock; `budget`
the wall time this tick may take for running resources' threads.

1. Note the wall-clock start. Deadline = start + `budget`.
2. `self.deliver_http()` first, so a thread waiting on an HTTP answer goes on in this tick.
3. `self.before_tick(now)` (clock, emitted events, `Server.OnTick`).
4. Visit the running resources in a round robin over `names()`, starting at the remembered
   position. Before each one, stop if the wall time since the start has reached `budget`. For each
   visited resource, in this order: `classes::tick_timers(resource, name)` (error lines as given);
   `scheduler::tick(resource, (now, deadline))` (§3.2), each error becoming
   `failure::in_handler(name, "thread", &error)`; `classes::unhandled_rejections(resource, name)`.
5. Advance the remembered position by the number of resources visited (modulo the count; left
   unchanged when none is running): the next tick begins with the first one left out.
6. Record every collected error line (§1.17), in order.
7. `self.expire_natives(now)`, then `self.expire_profiles(now)`.

### 1.16 `Runtime::drain`

`pub fn drain(&mut self) -> Vec<Outbound>`: everything queued, emptied: first the runtime's own
queue (what stopped resources left, debug lines of §1.17), then each running resource's
`outgoing` in name order, each in queue order. A resource whose lock is poisoned is skipped.

### 1.17 `Runtime::record`

`pub(crate) fn record(&mut self, error: String)`: one error line for the server.

- A line containing `failure::QUIET` is not an error: a waiting thread ended because the player it
  waited on left or the resource is stopping. Its resource is the text before the line's first
  `/`; its message is the first line of the text after `QUIET`. If the runtime's own queue has
  fewer than 256 entries, `Outbound::Debug { resource, message: "a waiting thread ended:
  <message>" }` is added to it; otherwise the line is dropped. (Documented in
  `docs/site/developers/debugging.md`.)
- Any other line is appended to `errors`; when `errors` already holds 64, the oldest goes first.

### 1.18 `Drop for Runtime`

Dropping the runtime stops every running resource, in name order, as `stop` does (so each hears
`Resource.OnStopping`). A failure is written to standard error as `resource <name> teardown
failed: <error>` and the rest still stop. Afterwards no resource's Lua state may remain alive,
even when resources hold each other's functions in a cycle (§12.1).

### 1.19 `require` (the removed `install_require`)

Installed as the global `require` of the resource (the sandbox removed Lua's own, §2.4). Also
creates the "scripts that ran" table that `start` uses (§1.10 steps 8 and 11) and that
`classes::exec` writes a script's return value into; the writer chooses how that table is handed
to `start` (today: returned to it).

`require(name)`, `name` a string:

- The path is `name` as given when it ends in `.lua`; otherwise `name` with every `.` replaced by
  `/`, plus `.lua` (`require('lib.util')` → `lib/util.lua`).
- If the table has an entry for the path, that entry is returned at once (a script that already
  ran gives what it returned, or `true`; a script that is still running gives `true`).
- Only the manifest's `scripts` that exist among the files can be required; any other path raises
  `require is limited to declared resource scripts`.
- Otherwise the path is marked `true` in the table, and the script is compiled as text only
  (bytecode refused) with chunk name `@<resource>/<path>` and run at once inside the call, as
  part of the calling thread's run. If it returns nil, `require` returns `true` and the entry
  stays `true`; if it returns a value, the entry becomes that value and `require` returns it; if
  it fails, the entry is removed and the error propagates.
- A required script runs within the caller; it is not expected to wait (a wait inside it is an
  error of Lua's own; the writer need not shape that message).

Documented behaviour: `docs/design/SCRIPT-API.md` 8.3.2 "A listed script runs once";
`docs/site/developers/server-scripts.md`. Owner test:
`tests/api.rs::a_listed_script_runs_once_however_it_is_required`.

---

## 2. The sandbox (`src/sandbox.rs`)

### 2.1 Limits

| Constant | Type | Value | Meaning |
|---|---|---|---|
| `MEMORY_LIMIT` | `pub const usize` | 16 × 1024 × 1024 (16 MiB) | Memory of one Lua state. |
| `INSTRUCTIONS` | `pub const usize` | 100 000 | Lua instructions one run (one resume of a thread) may execute. |

The budget is charged in steps of **1000 instructions**; a budget counter below 1000 means "out of
instructions" (kept code depends on this number: `exports::step` treats a counter under 1000
after a resume as `resource instruction limit`).

### 2.2 `Sandbox`

`#[derive(Clone)] pub struct Sandbox` with `pub lua: mlua::Lua` (the state), a private
`budget: Arc<AtomicUsize>` (remaining instructions of the current run; shared, see §0.4), and a
private `exhausted: Option<Arc<AtomicBool>>` (set only by the kept `for_game`: "this state ran out
of memory", raised even when the script caught the error). `for_game` reads `budget` and sets
`exhausted`, so both fields keep these names and types.

### 2.3 `Sandbox::new`

`pub fn new() -> mlua::Result<Self>`: a sandbox (§2.4) with a fresh counter of its own holding
`INSTRUCTIONS`. Used to read manifests (§5.3), by `surface.rs` and by tests.

### 2.4 `Sandbox::with_budget`

`pub fn with_budget(budget: Arc<AtomicUsize>) -> mlua::Result<Self>`: the server's sandbox, on the
given counter. `exhausted` is none.

- A Lua 5.4 state with Lua's base functions and only the `table`, `string`, `math`, `utf8`,
  `coroutine` and `os` libraries.
- Memory limit `MEMORY_LIMIT`; past it an allocation fails with mlua's memory error.
- `os` is replaced by a table holding only Lua's own `time`, `clock`, `date` and `difftime`.
- The globals `io`, `debug`, `package`, `require`, `dofile`, `loadfile`, `load` and
  `collectgarbage` are nil; `string.dump` is nil (no bytecode can be made, and none is loaded:
  every loader of this crate uses text mode).
- Instruction metering on the counter: while any Lua code of this state runs, every 1000
  instructions take 1000 from the counter. When the counter cannot cover a step, the running
  coroutine must be stopped in a way that `pcall`, `xpcall` and the coroutine functions inside the
  script cannot catch, and must not go on; the host then discards it. (mlua's instruction hook can
  return a forced yield for this; the writer chooses the means, but an error raised into the
  script is not enough, since a script can catch it.) The counter is not reset here (§2.5 does).

Owner documentation: `docs/site/developers/server-scripts.md` "The sandbox". Owner tests:
`sandbox.rs::tests::a_game_has_no_os_nor_ways_to_load_code_and_running_out_of_memory_stops_the_thread`
(the server part checks `os.time` is a number, `os.execute` and `string.dump` nil),
`pattern.rs` tests.

### 2.5 `Sandbox::resume`

`pub fn resume(&self, thread: &mlua::Thread, args: mlua::MultiValue) ->
mlua::Result<mlua::MultiValue>`: one run of a thread.

1. Set the counter to `INSTRUCTIONS`.
2. Resume the thread with `args`.
3. If the counter is now below 1000: return a runtime error whose message is exactly
   `resource instruction limit` (compared for equality in `ingame/mod.rs`, searched for in
   `failure.rs` and `manifest.rs`), whatever the thread returned.
4. Else, if `exhausted` is set and its flag is true: clear the flag, run a full garbage
   collection (the thread is not resumed again, so what it held can go), and return
   `mlua::Error::MemoryError("the resource used all of its memory")`.
5. Else the thread's own result (its yielded or returned values, or its error).

### 2.6 `Sandbox::exec`

`pub fn exec(&self, bytes: &[u8], name: &str) -> mlua::Result<()>`: compile `bytes` as text only
(a binary chunk is refused) with chunk name `name`, run it as a new thread through §2.5, and fail
with runtime error `top-level code cannot yield` when the thread yielded instead of finishing
(`manifest.rs`'s `located` looks for `cannot yield`). Compile and run errors are returned as they
are.

---

## 3. Waiting threads

### 3.1 `scheduler::Task`

`pub(crate) struct Task { pub thread: mlua::Thread, pub due: Duration }`: a thread of a resource
waiting until the runtime clock reaches `due`. Built by `classes.rs` (`keep_waiting`, the
`Thread.Create` primitive).

### 3.2 `scheduler::tick`

`pub(crate) fn tick(resource: &Resource, clock: (Duration, Instant)) -> Vec<mlua::Error>`:
`clock.0` is the runtime's `now`, `clock.1` the wall-clock deadline.

- Set the state's `now` to `clock.0` and take all its tasks (the lock is not held while threads
  run: they may create threads or queue output themselves).
- For each task in order: if it is not due (`due` later than `now`) or the deadline has passed,
  it waits on unchanged. Otherwise resume it once (§2.5, no arguments):
  - it yielded: its wait is the first yielded value: nothing or nil → 0 ms; a non-negative integer
    → that many ms (the writer may also take a float without fraction, as §3.3 does; the API's
    `Thread.Wait` always yields an integer). It is due again at `now` + wait. Any other first value
    → error `Wait requires nonnegative integer milliseconds`, and the task is dropped;
  - it finished: dropped;
  - it failed: its error is returned and it is dropped.
- Put the tasks back: first those not resumed this tick (their order kept), then those resumed and
  still waiting (order kept), then any tasks created while this tick ran. More than 128 in all →
  keep the first 128 and add error `thread limit`.
- A poisoned lock gives one error with the lock's message.
- Returns the errors in the order they happened.

Owner tests: `scheduler.rs::tests` (both), `tests/api.rs::hook_handlers_run_as_threads_and_may_wait`,
`timers_call_after_a_delay_or_every_so_often`, `the_top_level_may_wait_while_the_resource_loads`.

### 3.3 `classes::delay`

`pub(crate) fn delay(values: &mlua::MultiValue) -> Option<u64>`: the milliseconds a thread asked
to wait, from the first value it yielded: none or nil → `Some(0)`; an integer ≥ 0 → that number; a
float ≥ 0 without a fractional part → that number; anything else (negative, fractional, not a
number) → none. Used by `exports::step` and §3.4.

### 3.4 `classes::keep_waiting`

`pub(crate) fn keep_waiting(state: &Arc<Mutex<State>>, thread: mlua::Thread, values:
&mlua::MultiValue) -> mlua::Result<()>`: a thread that yielded `values` becomes a task.

- No valid wait (§3.3) → runtime error `Wait requires nonnegative integer milliseconds`.
- The state already holds 128 tasks (`classes::THREADS`) → runtime error `thread limit: a
  resource has at most 128 threads, waiting handlers and timers included`.
- Otherwise a `Task` due at the state's `now` + wait is appended. A poisoned lock is a runtime
  error with its message.

---

## 4. Exports between resources (`src/exports.rs`)

Owner documentation: `docs/design/SCRIPT-API.md` 3.14 ("Calls between resources"); the kept
`primitives`/`step` and `api/resource.lua` use the items below.

### 4.1 `Endpoint`

One resource's entry in the registry. Private struct with fields (all used by the kept code):
`lua: WeakLua` (the resource's state, weakly), `functions: BTreeMap<String, mlua::Function>`
(its exports by name), `alive: Arc<AtomicBool>` (true while the resource runs; proxies and
callbacks check it), `waiting: BTreeMap<u64, mlua::Thread>` (export calls that wait, by id),
`next: u64` (last id given).

### 4.2 `ExportRegistry` and `lock`

`#[derive(Clone, Default)] pub(crate) struct ExportRegistry`: one map from resource name to
`Endpoint`, shared by every clone (all resources of a runtime and the class layer see the same
map) and guarded by a mutex. `fn lock(&self) -> mlua::Result<MutexGuard<'_, BTreeMap<String,
Endpoint>>>`: the guard, or a runtime error with the poisoned lock's message. The kept `alive`
uses it.

### 4.3 `ExportRegistry::remove`

`pub fn remove(&self, name: &str) -> mlua::Result<()>`: take the endpoint of `name` out of the
map; if there was one, set its `alive` flag to false, so every proxy and callback that holds the
flag refuses from now on. Not registered → nothing happens. A poisoned lock → runtime error.

### 4.4 `register`

`pub(crate) fn register(resource: &Resource, name: &str, registry: &ExportRegistry) ->
mlua::Result<()>`: put a fresh endpoint for `name` in the map (replacing any): a weak handle of the
resource's Lua state, no exports, a new `alive` flag set to true, nothing waiting, `next` 0.

### 4.5 `Transfer`

`pub(crate) struct Transfer<'a> { pub origin: &'a mlua::Lua, pub target: &'a mlua::Lua, pub alive:
Arc<AtomicBool> }`: values crossing from `origin`'s state to `target`'s. `alive` is the flag that
function proxies made by this transfer will check (the callers pick it: the exporting resource's
flag for export calls, the emitting resource's for events).

### 4.6 `Transfer::values`

`pub fn values(&self, values: MultiValue) -> mlua::Result<MultiValue>`: each value converted by
§4.7 at depth 0, in order; the first failure is the result.

### 4.7 `Transfer::value`

`fn value(&self, value: mlua::Value, depth: usize) -> mlua::Result<mlua::Value>`: one value as the
target's own.

| Value | Result |
|---|---|
| depth > 16 | runtime error `export value nesting limit` (this also stops self-referencing tables) |
| nil, boolean, integer, float | the same value |
| mlua's null placeholder (a light userdata with a null pointer) | nil |
| string | a new string of the target with the same bytes |
| a table whose metatable has a string at the raw key `__class` (an API object) | the kept `Transfer::object(table, depth)` |
| any other table | a new table of the target: every key and value (raw traversal, metatable not copied) converted at depth + 1 |
| function | a new function of the target, described below |
| anything else (userdata, thread, error...) | runtime error `unsupported export value` |

The function proxy holds the origin state only weakly and holds the origin function. When called
from a state `caller` with arguments:

1. If `alive` is false → runtime error `export resource stopped`.
2. If the origin state no longer exists → runtime error `export callback resource stopped`.
3. The arguments cross from `caller` to the origin (a `Transfer` with the same `alive`, depth 0),
   the origin function is called with them, and its results cross back from the origin to
   `caller` (same `alive`, depth 0). An error of the call propagates.

The proxy must not make the origin state outlive its resource: owner tests of §12.1 check that
states are freed with resources that hold each other's functions.

---

## 5. The manifest (`src/manifest.rs`)

The kept parts: `FILE` (`"manifest.lua"`), `ManifestError { line: Option<usize>, message }` and
its `Display` (`manifest.lua:<line>: <message>` or `manifest.lua: <message>`), `LISTS`
(`("scripts","script")`, `("files","file")`, `("dependencies","dependency")`), `TEXTS`
(`description`, `author`, `version`), `KEYS` (all 12 key names), `gone(key)` (messages for old
keys), the reading record `Reading`, `line(lua)` (the manifest line of the current call), `note`,
`near` (closest key name), `kind` (a Lua value described in words, e.g. `a number`), `check(list,
value)` (a script, file or dependency checked with `romevi_session::resource::check_path` or
`check_name`), `check_page_file`, `Manifest::parse` (maps `Read::Manifest(e)` to `e` and
`Read::Lua(e)` to `ManifestError(None, "the manifest could not run: <e>")`), `enum Read`
(`Manifest(ManifestError)`, `Lua(mlua::Error)`) with `From<mlua::Error>`. The writer may use or
replace `Reading` and the helpers (all are private).

Owner documentation: `docs/site/developers/manifest.md`, `docs/design/SCRIPT-API.md` 6. Owner
tests (stay, must pass unchanged): all of `manifest.rs::tests`
(`scripts_files_and_dependencies_are_read_in_the_order_written`,
`every_other_key_is_an_error_that_names_it_and_its_line`,
`a_page_reaches_the_sites_it_lists_and_only_https_ones`,
`refusals_name_the_line_and_what_is_wrong`, `a_page_takes_files_of_any_kind_and_patterns`, the
ignored `manifests_of_a_folder_of_resources_are_read`), and the `romevi-server` catalog tests.

### 5.1 `Manifest`

`#[derive(Clone, Debug, Default, Serialize, Deserialize)] pub struct Manifest`, every field
`pub`:

| Field | Type | serde | Meaning |
|---|---|---|---|
| `scripts` | `Vec<String>` | | Lua scripts, run on the server in this order at start. |
| `files` | `Vec<String>` | | Data files the scripts may read (`.lua`, `.json`, `.txt` paths that pass `check`). |
| `dependencies` | `Vec<String>` | | Resources that must run first. |
| `ui_page` | `Option<String>` | `default` | The page (NUI): an HTML file shown over the game. |
| `ui_files` | `Vec<String>` | `default` | With a page: every `files` entry as written, patterns included (`ui/**/*`); the server expands them. Empty without a page. |
| `ui_sites` | `Vec<String>` | `default` | With a page: web sites it may reach, as `ui::check_site` normalised them. Empty without a page. |
| `description`, `author`, `version` | `Option<String>` | `default` | Text for people. |
| `notes` | `Vec<String>` | `default, skip` | Lines that were read but do nothing, each saying where and why (warnings). |

### 5.2 The keys a manifest calls (the removed `install`)

A manifest is a Lua chunk that calls key functions: `script 'a.lua'`, `files { 'x.json' }`,
`ui_page 'ui/index.html'`... Each key below is a global function of the manifest's state taking
one argument. Each call knows its manifest line (`line(lua)`). On a refusal the call records a
`ManifestError(line, message)` as the manifest's failure (the first one recorded wins) and raises
a Lua runtime error whose text is that error's `Display`, so the chunk stops there. Messages
(quote exactly; backticks are part of the text):

**Lists** — `scripts`/`script`, `files`/`file`, `dependencies`/`dependency` (plural and singular
behave the same; `<name>` below is the plural, `<singular>` the singular):

- The argument is a string (one entry), or a table whose sequence (1, 2, ... up to the first nil)
  holds the entries. A sequence entry that is not a string: `` `<name>` entry <i> is <kind>, not a
  quoted name `` (i from 1). Any other argument: `` `<singular>` takes a quoted name ('<example>') or
  a list ({ 'a', 'b' }), not <kind> `` with example `other` for dependencies and `file.lua`
  otherwise. Strings are read as lossy UTF-8.
- More than 64 entries in one call: `` `<name>` lists <n> entries at once; at most 64 ``.
- `scripts` and `dependencies`: each entry must pass `check(name, entry)` (its message is the
  refusal); entries are appended in order.
- `files`: each entry must first pass `check_page_file` (its message is the refusal). Every entry
  that passes is kept, as written, as a page file. If it also passes `check("files", entry)` it
  is appended to `files`; if not, it is left out of `files` and the first such check failure
  (with its line) is remembered as "page only": it becomes the manifest's refusal at the end only
  when the manifest has no `ui_page` (§5.3).

**Texts** — `description`, `author`, `version`: a string of at most 200 characters (chars, not
bytes) without control characters is stored (a later call replaces it). A longer one or one with
a control character: `` `<name>` is one line of at most 200 characters ``. Not a string:
`` `<name>` takes quoted text ('...'), not <kind> ``.

**`ui_page`** — a string:

- containing `://`: `` `ui_page` is `<path>`: a page on the web cannot be a resource's page; ship
  the page's files with the resource ``;
- when a page is already set: `` `ui_page` is set twice; a resource has one page ``;
- else it must pass `romevi_session::resource::ui::check_path`: refused as `` in `ui_page`, <why> ``.

Kept with its line. Not a string: `` `ui_page` takes a quoted file name ('ui/index.html'), not
<kind> ``.

**`ui_sites` / `ui_site`** (`<name>` is the name called):

- A string (one site) or a table whose sequence holds strings; a sequence entry that is not a
  string: `` `<name>` lists sites in quotes, not <kind> ``; any other argument: `` `<name>` takes
  sites in quotes ({ 'https://cdn.example.com' }), not <kind> ``.
- Each site must pass `ui::check_site`, which also normalises it; refused as `` in `<name>`, <why> ``.
- If the sites already kept plus the sites of this call (before removing duplicates) exceed
  `ui::MAX_SITES`: `a page reaches at most <MAX_SITES> sites`.
- Otherwise the line of the first successful `ui_sites` call is remembered, and each site is
  appended unless already kept (first occurrence order).

### 5.3 `Manifest::read`

`fn read(bytes: &[u8]) -> Result<Manifest, Read>`.

1. A fresh server sandbox (`Sandbox::new`, §2.3); failures creating it or installing the keys are
   `Read::Lua`.
2. Install the keys (§5.2).
3. Every other global name the manifest reads is an unknown key: reading it records and raises
   `ManifestError(line, message)` with message `gone(key)` when that gives one; else
   `unknown key '<key>' (did you mean '<near>'?)` when `near(key, KEYS)` finds one; else
   `unknown key '<key>'`. A key that is not a string is named by `kind`. Lua's own base functions
   (`error`, `pcall`, `print`...) are globals and so are not unknown keys.
4. Run the chunk with `Sandbox::exec(bytes, "@manifest.lua")`.
5. If a failure was recorded, it is the result (even when the chunk caught the raised error).
   Else, if the run failed, `located(error)` (§5.4) is the result.
6. If there is no `ui_page` and a "page only" refusal was remembered, it is the result.
7. `ui_files` is the page files when there is a page, else empty. `ui_sites` is the kept sites
   when there is a page; else empty, and if any sites were given a note is added:
   `note(line, "`ui_sites` does nothing without `ui_page`; ignored")`, which reads
   ``manifest.lua line <n>: `ui_sites` does nothing without `ui_page`; ignored`` (or
   ``manifest.lua: ...`` without a line).
8. If `scripts` plus `files` hold more than 63 entries in all: `ManifestError(None, "it lists <n>
   files; a resource has at most 63 (the manifest is the 64th)")`.
9. Otherwise the `Manifest` with the lists in the order written, the texts, the page, the page's
   files and sites, and the notes.

### 5.4 `located`

`fn located(error: &mlua::Error) -> ManifestError`: a Lua failure of the manifest's run, as a line
and a message.

- A callback error is read through to its cause.
- Out of memory: `ManifestError(None, "the manifest uses too much memory")`.
- The error's text (a syntax error's message, a runtime error's message, else the error's
  `Display`) containing `resource instruction limit` or `cannot yield`: `ManifestError(None, "the
  manifest ran too long; it should only list files (a loop that never ends?)")`.
- Text containing `manifest.lua:` followed by a line number and `:`: that line, and the rest
  trimmed as the message; for a syntax error the message is `this is not valid Lua: <rest>`.
  Example: `script 'server.lua'\nthis is not lua` → `manifest.lua:2: this is not valid Lua: syntax
  error near 'is'`; `error('nope')` → starts with `manifest.lua:1: nope`.
- Otherwise `ManifestError(None, text)`.

---

## 6. `print` (`output::install`)

`pub(crate) fn install(resource: &Resource, name: &str) -> mlua::Result<()>`: sets the global
`print` of the resource's state. Owner documentation: `docs/design/SCRIPT-API.md` 8.3.2
("`print` writes each value as `tostring` does"); `docs/site/developers/server-scripts.md`
"print". Output goes only to the resource's queue, never to the process's standard output.

- The sandbox's own `tostring` is taken when `install` runs, so a script that later assigns the
  global `tostring` does not change `print`.
- The values are joined with one space. Each is written as:

| Value | Text |
|---|---|
| nil | `nil` |
| boolean | `true` / `false` |
| integer | its decimal digits |
| float | as the captured `tostring` writes it (`2.0`) |
| string | its bytes as lossy UTF-8 |
| a table whose metatable has a `__tostring` field | what the captured `tostring` gives (`Player 3 (Ana)`); if that fails, the error is the script's, raised from `print` |
| any other table | `<table>` |
| function | `<function>` |
| thread | `<thread>` |
| userdata, light userdata | `<userdata>` |
| an error value | `<error>` |
| anything else | `<value>` |

- Every control character (newline included) becomes a space.
- The line holds at most 2048 bytes: characters are added while they fit (a character is never
  split), and no further value is added once the line has reached 2048 bytes.
- If the resource's `outgoing` queue already holds 256 entries, `print` raises `output queue
  limit`. Otherwise `Outbound::Log { resource: <name>, message: <line> }` is queued.

---

## 7. Commands (`Runtime::command`)

`pub fn command(&mut self, source: u64, raw: &str, authorized: bool) -> mlua::Result<()>`: run the
command line `raw` for `source` (0: the console or a resource; otherwise a player id).
`authorized` says whether that player may run restricted commands. Owner documentation:
`docs/site/developers/commands.md`; the `options` and parsing rules are `spec.rs` (kept).

- `raw` longer than 4096 bytes → runtime error `command length limit`.
- The line is `raw` without leading whitespace. The command's name is its first word (up to the
  first whitespace character), with any leading `/` characters removed; the rest is everything
  after that first whitespace character (empty when none).
- The running resources are searched in name order; the first that registered the name (in its
  state's `commands`) handles it.
  - If the command is restricted, `source` is not 0 and `authorized` is false → runtime error
    `restricted command`.
  - With a description (`specs` has the name): `spec.parse(name, rest, is_player)`, where
    `is_player(id)` says whether `id` is in that resource's player list; its refusal becomes a
    runtime error with the refusal's text (it contains `usage: `, which `refusal()` (kept) looks
    for). Without one: the args are the rest split on whitespace, and there are no options.
  - `options` is a new table: each option given is set to its value, or `true` when it takes
    none. `args` is a new sequence (from 1): each word converted with the kept `value(lua,
    kind, word)`, the kind being that of the param at the same position, when the command is
    described and has one.
  - The handler runs as a new thread of the resource, made waitable (`classes::waitable`),
    resumed once (§2.5) with: `source` as an integer, `args`, `raw` as given (unchanged), and
    `options`.
  - If that run fails with an error whose text contains `failure::QUIET` (a wait on a player who
    left), the search stops; the runtime records `<resource>/<error text>` (§1.17) and the call
    returns `Ok(())`.
  - Any other error is returned.
  - If the thread yielded, it is kept waiting with `classes::keep_waiting(state, thread, values)`
    (an error there is returned). Then `Ok(())`.
- No running resource registered the name → runtime error `unknown command`.

What a handler returns is its reply; the class layer (`api/command.lua`) handles that, not this
function. Owner tests: `lifecycle_tests::the_api_s_described_commands_options_and_settings`,
`tests/api.rs::commands_register_with_their_parameters_and_may_wait`,
`what_a_command_returns_answers_whoever_ran_it`, `a_text_param_is_the_rest_of_the_line_as_typed`,
and `romevi-server`'s resources tests.

---

## 8. The loader of the Lua runtime DLL (`romevi-script-loader/src/lib.rs`)

The game client loads the optional runtime DLL (built from `romevi-script-plugin`) that the owner
installed, never a downloaded file, and talks to it through the C interface of §9.1. The kept
`load_local` finds it through `ROMEVI_SCRIPT_PLUGIN`; the kept `functions.rs` drives it once a
frame. The crate keeps `ABI_VERSION = 4`.

### 8.1 `NativeBridge`

`pub type NativeBridge = unsafe extern "C" fn(u32, u64, *const u8, usize, *mut u8, usize) ->
isize;` (operation, hash, input, input length, output, output capacity → bytes written, negative
on refusal). Exactly the C type `RomeviNativeBridge` (§9.1).

### 8.2 `Error`

`#[derive(Debug, thiserror::Error)] pub enum Error` with these variants and texts:

| Variant | Source | `Display` |
|---|---|---|
| `Library(libloading::Error)` | `#[from]` | the library error's own text (transparent) |
| `Io(std::io::Error)` | `#[from]` | transparent |
| `Json(serde_json::Error)` | `#[from]` | transparent |
| `Abi` | | `runtime DLL ABI mismatch or invalid reply` |
| `Runtime(String)` | | `runtime command failed: <text>` |
| `Encoding` | | `resource files must be UTF-8` |

### 8.3 Requests (JSON)

What the loader sends: one JSON object per call, tagged by `"op"` (snake_case), with these
fields (the plugin refuses any other field, §9.8):

| `op` | Fields |
|---|---|
| `define` | `resource` (string), `function` (a `romevi_session::packet::Function`) |
| `forget` | `resource` |
| `run` | `resource`, `task` (u64), `function` (string: a hash or a built-in name), `args` (array) |
| `send` | `resource`, `task`, `data` (any JSON) |
| `cancel` | `resource`, `task` |
| `frame` | `milliseconds` (u64: time since the runtime was loaded), `keys` (a `romevi_session::packet::Keys`) |
| `callback` | `resource`, `name`, `id` (u64), `body` (any JSON) |

The writer chooses how they are built (borrowing is fine).

### 8.4 `Callback`

`#[derive(Clone, Debug, PartialEq)] pub struct Callback { pub resource: String, pub name: String,
pub id: u64, pub body: serde_json::Value }`: a page's call that code in the game took
(`Nui.OnCallback` in an in-game function). Built by `romevi-client` (`ingame.rs`).

### 8.5 `Log`

`#[derive(Clone, Debug, Deserialize)] pub struct Log { pub resource: String, pub message: String
}`: `print` in an in-game function, as the reply carries it (§9.9).

### 8.6 `Plugin`

`pub struct Plugin`: one loaded runtime instance: its handle (u64), the resolved `request`,
`read` and `destroy` entry points, and the loaded library, which must stay loaded until after
`destroy` ran. It must be `Send` (the game ticks scripts on whichever worker thread is free;
`functions.rs` checks `Send` at compile time); it need not be `Sync`: every call takes `&mut
self`, so one call at a time.

### 8.7 `Plugin::load`

`pub fn load(path: &Path, bridge: Option<NativeBridge>) -> Result<Self, Error>`:

1. Canonicalise `path` (failure: `Error::Io`).
2. Load the library (failure: `Error::Library`). This is the trusted-module boundary: `unsafe`
   with a `// SAFETY:` comment saying the owner selects a trusted local module and its ABI is
   checked next.
3. Resolve `romevi_script_abi_version`, `romevi_script_create`, `romevi_script_request`,
   `romevi_script_read`, `romevi_script_destroy` with the types of §9.1 (a missing one:
   `Error::Library`).
4. The version is not `ABI_VERSION` (4) → `Error::Abi`.
5. `create(bridge)`; 0 → `Error::Abi`.
6. The `Plugin`.

### 8.8 The operations

Each sends one request (§8.3) through §8.9 and returns its reply:

| Method | Sends |
|---|---|
| `pub fn define(&mut self, resource: &str, function: &Function) -> Result<Output, Error>` | `define` |
| `pub fn forget(&mut self, resource: &str) -> Result<Output, Error>` | `forget` |
| `pub fn run(&mut self, resource: &str, task: u64, function: &str, args: &[serde_json::Value]) -> Result<Output, Error>` | `run` |
| `pub fn send(&mut self, resource: &str, task: u64, data: &serde_json::Value) -> Result<Output, Error>` | `send` |
| `pub fn cancel(&mut self, resource: &str, task: u64) -> Result<Output, Error>` | `cancel` |
| `pub fn frame(&mut self, now: std::time::Duration, keys: &Keys) -> Result<Output, Error>` | `frame`, `milliseconds` = whole milliseconds of `now` (not fitting a u64 → `Error::Abi`) |
| `pub fn callback(&mut self, callback: &Callback) -> Result<Output, Error>` | `callback` with the callback's four fields |

### 8.9 One exchange

1. Serialise the request (failure: `Error::Json`). Longer than 64 MiB (64 × 1024 × 1024 bytes)
   → `Error::Abi`.
2. Call `request(handle, bytes, length)`. Negative status → `Error::Abi`.
3. Ask the reply's length with `read(handle, NULL, 0)`. 0, or more than 1 MiB (1024 × 1024) →
   `Error::Abi`.
4. Read it into a buffer of exactly that length; a different count written → `Error::Abi`.
5. Parse it as `Output` (kept struct: `logs`, `errors`, and `packets`, `pages` which default to
   empty) (failure: `Error::Json`).
6. Status above 0 → `Error::Runtime(<the reply's errors joined with "\n">)` (the rest of that
   reply is dropped). Status 0 → the `Output`.

Every `unsafe` call gets a `// SAFETY:` comment (the module is ABI-checked and alive, the buffers
are owned and live, `&mut self` makes it the only call on the handle, a null buffer only queries
the length).

### 8.10 `Drop for Plugin`

Calls `destroy(handle)`; the library is unloaded only afterwards.

---

## 9. The Lua runtime DLL (`romevi-script-plugin`)

A `cdylib` (and `rlib` for tests) around `romevi_script::ingame::Runner`, the Lua states of
in-game functions in a player's game. No server dependency, no network access. `ABI_VERSION = 4`
(kept, with its comment). Documented in `docs/framework/SECURITY.md` "The Lua sandbox (in-game
functions)".

### 9.1 The C interface (`include/romevi_script.h`)

This is an interface the framework loads; keep names, types and codes exactly.

| Symbol | C signature | Meaning |
|---|---|---|
| `RomeviNativeBridge` | `typedef intptr_t (*RomeviNativeBridge)(uint32_t operation, uint64_t hash, const uint8_t *input, size_t input_length, uint8_t *output, size_t capacity);` | The host's native callback (§9.10). |
| `romevi_script_abi_version` | `uint32_t romevi_script_abi_version(void);` | Returns 4. |
| `romevi_script_create` | `uint64_t romevi_script_create(RomeviNativeBridge bridge);` | A new instance; its handle, or 0 when refused. `NULL` bridge: no natives. |
| `romevi_script_request` | `int32_t romevi_script_request(uint64_t handle, const uint8_t *input, size_t length);` | One UTF-8 JSON request (§9.8). Returns 0 success, 1 command error, -1 invalid call. |
| `romevi_script_read` | `size_t romevi_script_read(uint64_t handle, uint8_t *output, size_t capacity);` | Copies the previous request's reply (§9.9); returns its length. |
| `romevi_script_destroy` | `void romevi_script_destroy(uint64_t handle);` | Ends an instance. |

The header (lines to restore: the includes and C++ guards around the block, part of the comment,
the typedef's parameter line, the closing guards) has:

- include guard `ROMEVI_SCRIPT_H` (kept), `#include <stdint.h>` and `#include <stddef.h>`, and the
  `extern "C"` block opened and closed under `#ifdef __cplusplus`;
- one comment block stating: ABI 4; calls for a handle may come from any thread, one at a time
  (ABI 3 held a handle to its creating thread); the requests and replies (kept lines 14-19); that
  JSON buffers are UTF-8 and borrowed for one call only, that no Rust allocation crosses the
  boundary, that a bridge must never call back into the DLL, and that a `NULL` bridge disables
  natives; operation 1 (kept lines 22-25); that the bridge returns the byte count written, negative
  on refusal, and must check the output capacity;
- the typedef and the five prototypes above (lines 28, 30-34 kept).

### 9.2 Instances

- A process-wide registry of instances by handle, behind one mutex. Every use of an instance's Lua
  states happens under that mutex, so a call may come from any thread (the game moves its script
  tick between worker threads), one at a time.
- At most **16** instances at once.
- Handles come from a process-wide counter starting at 1, increasing; 0 is never a handle; a
  handle is never reused.
- An instance holds its `Runner` and the bytes of its last reply (empty before the first
  request).

### 9.3 `romevi_script_abi_version`

`#[unsafe(no_mangle)] pub extern "C" fn romevi_script_abi_version() -> u32`: `ABI_VERSION`.

### 9.4 `romevi_script_create`

`#[unsafe(no_mangle)] pub extern "C" fn romevi_script_create(bridge: Option<NativeBridge>) ->
u64`: registry lock poisoned → 0; 16 instances already → 0; otherwise a new handle with
`Runner::new(game)`, where `game` is the bridge wrapped as an `Arc<dyn romevi_script::Game>`
(§9.10), or none for a `NULL` bridge; returns the handle.

### 9.5 `romevi_script_request`

`#[unsafe(no_mangle)] pub unsafe extern "C" fn romevi_script_request(handle: u64, data: *const u8,
length: usize) -> i32`. Doc comment with a `# Safety` section: `data` must point to `length`
readable bytes for this call; calls for a handle may come from any thread and are taken one at a
time; the host callback must not re-enter the DLL.

- `data` null, or `length` above **64 MiB** (64 × 1024 × 1024) → -1, before reading anything.
- A panic inside the call → -1 (caught; it must not cross the C boundary).
- Registry lock poisoned → -1; unknown handle (never made, or destroyed) → -1.
- Parse the bytes as a request (§9.8) and apply it. Then build the reply (§9.9) from the
  runner's turn (`Runner::take()`): its packets, pages, errors, and its logs (pairs of resource
  and message, as `Log` entries). A parse or apply failure adds its text as the **last** error.
- Store the encoded reply as the instance's last reply (encoding failure → -1).
- Return 0, or 1 when parsing or applying failed.

### 9.6 `romevi_script_read`

`#[unsafe(no_mangle)] pub unsafe extern "C" fn romevi_script_read(handle: u64, output: *mut u8,
capacity: usize) -> usize`. Doc comment with `# Safety`: a non-null `output` must point to
`capacity` writable bytes not inside the DLL's storage; the pointer is not kept.

- Lock poisoned or unknown handle → 0.
- `output` null or `capacity` below the reply's length → the reply's length, nothing written.
- Otherwise copy the reply and return its length.

### 9.7 `romevi_script_destroy`

`#[unsafe(no_mangle)] pub extern "C" fn romevi_script_destroy(handle: u64)`: remove the instance
if present, from any thread. Unknown handle or poisoned lock: nothing.

### 9.8 Requests in, and what each does

JSON, tagged by `"op"` (snake_case), unknown fields refused (so an unknown `op`, such as the
retired `start`, `stop`, `event`, `tick`, or an extra field is a parse failure: status 1). Fields
as in §8.3. Applying:

| `op` | Runner call |
|---|---|
| `define` | `define(&resource, &function)` |
| `forget` | `forget(&resource)` |
| `run` | `run(&resource, task, &function, args)` |
| `send` | `send(&resource, task, data)` |
| `cancel` | `cancel(&resource, task)` |
| `frame` | `frame(Duration::from_millis(milliseconds), keys, budget)` with a budget of **2 ms** a frame for all in-game functions together |
| `callback` | `callback(&resource, &name, id, &body)` (a call no code here took is answered 404 by the runner) |

Each applies without error of its own; the runner reports problems in its turn.

### 9.9 The reply (JSON out)

One object, always with all four fields:

| Field | Type | Meaning |
|---|---|---|
| `logs` | array of `{resource, message}` (the kept `Log`) | `print` in in-game functions. |
| `errors` | array of strings | What went wrong (outside runs), then the request's own failure. |
| `packets` | array of `romevi_session::packet::ToServer` | For the server (`fn.done`, `fn.failed`, `fn.report`). |
| `pages` | array of `romevi_session::packet::Page` | For the resources' pages in this game. |

### 9.10 The native bridge (`src/native.rs`)

- `pub type NativeBridge` as §8.1 (re-exported from lib.rs). Its doc comment says: operation 1
  runs a game native for a resource's script; the value is its hash; the input is
  `{"resource": <name>, "args": [...]}` (arguments as JSON in the wire form of
  `romevi_session::natives`); the output is its results as a JSON array, or `{"error": <reason>}`
  when the game refused or the native failed; there is no other operation; the return is the JSON
  byte length or a negative value on failure; the output buffer has 64 KiB; callbacks run
  synchronously.
- A private wrapper of the bridge implements `romevi_script::Game`: `invoke(resource, hash,
  args)` calls the bridge with operation **1**, the hash, and the input object above, with an
  output buffer of **65 536** bytes:

| Bridge result | `invoke` gives |
|---|---|
| negative | `Err("host refused native")` |
| larger than the buffer | `Err("host native reply exceeds capacity")` |
| bytes that are not JSON | `Err(<the JSON parser's message>)` |
| a JSON array | `Ok(<its elements>)` |
| an object whose `error` is a string | `Err(<that string>)` |
| any other JSON | `Err("host native reply is malformed")` |

The input is serialised to JSON first (a failure is `Err(<its message>)`). The call is `unsafe`
with a `// SAFETY:` comment (the host guarantees the callback; both buffers are initialised,
disjoint and live for the synchronous call).

---

## 10. Test helpers

### 10.1 Resource builders

Every listed helper builds a `CachedResource` for tests: a `manifest.lua` whose text is
`script '<script file>'` and the script file with the given text, `info.name` the given name (or
the fixed one below), `info.version_hash` the `romevi_session::resource::cache::version_hash` of
the files (the in-game tests may leave it empty, as theirs does). Helpers named `started` also
make a `Runtime::new()`, start that resource (unwrapping) and return the runtime. Write them as
you like (one shared helper per file is fine; `surface::bundle(name, &[(path, text)])` is
available inside the crate).

| File | Helper | Name, script file | Extra |
|---|---|---|---|
| `src/runtime.rs` (`lifecycle_tests`) | `bundle(name, script)` | given name, `main.lua` | |
| `src/scheduler.rs` (`tests`) | `started(script) -> Runtime` | `promises`, `main.lua` | |
| `src/profiles.rs` (`tests`) | `started(script) -> Runtime` | `profiles`, `main.lua` | |
| `src/natives.rs` (`tests`) | `resource(script)` | `game`, `main.lua` | |
| `src/http/tests.rs` | `bundle(name, script)` | given name, `main.lua` | |
| `src/ingame/game/tests.rs` | `bundle(name, script)` | given name, `server.lua` | version hash may be empty |
| `tests/api.rs` | `bundle(name, script)` | given name, `main.lua` | plus `data/hello.txt` holding `hello` (its tests read it) |
| `tests/presence.rs` | `server(name, script)` | given name, `main.lua` | |
| `tests/ready.rs` | `bundle(script)` | `hud`, `main.lua` | |
| `tests/web.rs` | `bundle(name, script)` | given name, `main.lua` | |
| `tests/runtime.rs` | `bundle(name, script)` | given name, `main.lua` | |

`tests/runtime.rs` may also want a variant taking the manifest text (the removed
`with_manifest`); write it if your tests need it.

### 10.2 The plugin's helpers (`src/tests.rs`)

- `submit(handle, text) -> (i32, serde_json::Value)`: call `romevi_script_request` with the text,
  ask the reply's length with a null buffer, read it into a buffer of that length, parse it;
  return the status and the reply.
- `submit_status(handle) -> i32`: send `{"op":"forget","resource":"hud"}` and return only the
  status.

---

## 11. Crate roots and manifests

### 11.1 `romevi-script/src/lib.rs`

Keep: `#![forbid(unsafe_code)]`; the modules `pub mod manifest`, `mod output`, `mod runtime`,
`mod scheduler` (with the others, kept); `pub use mlua;` (romevi-server uses
`romevi_script::mlua`). The crate's first doc line (removed) said what the crate is: write your own
(the Lua 5.4 resource runtime, independent of the game engine).

### 11.2 The three `Cargo.toml` files (shared with package B-i)

Write each anew from the crate's real needs; the facts:

| Crate | Package | Dependencies | Other |
|---|---|---|---|
| `romevi-script` | name `romevi-script`, description of the sandboxed Lua 5.4 resources; `version`, `edition`, `rust-version`, `publish` from the workspace; `license = "LicenseRef-ROMEVI-1.0"` (kept line) | `romevi-session` (path), `mlua` 0.11 with `lua54`, `vendored`, `serialize`, `send`; `serde` 1 with `derive`; `serde_json` 1; `ureq` 3 (kept line). `thiserror` is listed today but no source of the crate uses it: drop it unless you use it | `[lints] workspace = true` |
| `romevi-script-loader` | name, description (host loader of the optional Lua runtime DLL); workspace fields; license as above | `romevi-session` (path), `libloading` 0.8, `serde` 1 `derive`, `serde_json` 1, `thiserror` (workspace) | `[lints] workspace = true` |
| `romevi-script-plugin` | name, description (optional standalone Lua runtime DLL, loaded by the host); workspace fields; license as above | `romevi-script` (path), `romevi-session` (path), `serde` 1 `derive`, `serde_json` 1 | `[lib] crate-type = ["cdylib", "rlib"]`; `[lints] workspace = true` |

---

## 12. Tests

All kept owner tests must pass unchanged: in particular `romevi-script` `lifecycle_tests`
(three kept tests), `sandbox.rs`, `scheduler.rs`, `manifest.rs`, `classes.rs`, `natives.rs`,
`profiles.rs`, `pattern.rs`, `failure.rs`, `http/tests.rs`, `ingame/game/tests.rs` tests, and
`tests/api.rs`, `tests/presence.rs`, `tests/ready.rs`, `tests/web.rs`, `tests/words.rs`,
`tests/runtime.rs::a_resource_is_standard_lua`; the plugin's three kept tests (`an_in_game_function_runs_through_the_abi_and_answers_for_the_server`,
`a_function_of_the_scripting_api_gets_handles_and_vectors_and_gives_back_vectors`,
`a_function_defined_on_one_thread_runs_and_waits_on_others`); and `romevi-server`'s
resources tests. Then `cargo test --workspace`.

Write these (descriptions, not copies; your own names are fine):

### 12.1 Lifecycle (in `runtime.rs`'s test module)

1. **Dropping the runtime frees states held in a cycle.** Start a provider whose export gives a
   table of functions: one adds two numbers, one stores a function it is given, one calls the
   stored function. Start a consumer that imports it, registers a callback that calls the
   provider's adder, checks that firing gives the expected sum, and exports a function of its
   own that fires the callback. Take weak handles of both states; drop the runtime; both must be
   gone.
2. **Stopping a provider frees it, and a kept proxy raises.** A provider exports a table with a
   function; a consumer keeps the imported table and exports a check that `pcall`s the function
   and asserts it failed with text containing `export resource stopped`. Stop the provider: its
   state must be gone (weak handle). A third resource calls the consumer's check and it reports
   the failure.
3. **A failed initializer leaves nothing behind.** A primary initializer that keeps a weak handle
   of each state it sees and fails. Starting a resource fails; `names()` is empty; every seen
   state is gone. Replace the initializer with one that succeeds; the same name now starts and
   can export.
4. **Stopping releases handlers, threads and commands after `OnStopping`.** An initializer adds a
   global that counts calls. A resource registers `Resource.OnStopping` (counting when its own
   name stops), an event handler, a thread that waits forever in a loop, and a command. Stop it:
   the count is 1 and its state is gone. Start a resource of the same name whose `OnStopping`
   counts; drop the runtime: the count is 2.

### 12.2 `tests/runtime.rs`

1. **`print`**: a resource prints a string with a newline, a table with `__tostring` returning
   text with a newline, a plain table, a function, the integer 42 and the float 2.0, then a
   4000-character string. `drain()` gives `Log` from that resource with
   `hello world shown here <table> <function> 42 2.0` and a second `Log` of exactly 2048 bytes. A
   resource whose `print` hits a failing `__tostring` fails to start with the script's message.
2. **Sandbox**: a resource asserts `_VERSION == 'Lua 5.4'`; `io`, `debug`, `package`, `load`,
   `dofile` nil; `pcall(require, 'secret')` fails; `string.dump` nil; `os.execute`, `os.getenv`,
   `os.exit`, `os.remove` nil; integer division and shifts work. A resource whose script is
   bytecode (bytes starting `ESC 'L' 'u' 'a' 0x54`) fails to start. `Manifest::parse` refuses
   `script '../secret.lua'` and `while true do end`.
3. **Limits**: a resource that loops forever inside `pcall` inside a loop fails to start; one that
   builds a 32 MiB string fails to start; after both, a third resource that prints `alive`
   starts and `drain()` holds exactly that one `Log`.
4. **Shared object exports**: `core` exports a function returning a table whose `add(n)` adds to
   a counter kept in `core`; a consumer adds 4 then 3 (gets 4, 7); stop and start the consumer
   again; adding 2 gives 9.

### 12.3 The plugin (`src/tests.rs`)

**ABI 4 takes in-game operations only and refuses bad calls.** `romevi_script_abi_version()` is
4; `create(None)` gives a non-zero handle; `{"op":"forget","resource":"hud"}` gives status 0 and
`logs` `[]`; `start`, `event` and `tick` requests each give status 1; a `callback` for `hud`
named `pick` that nothing took gives `pages[0].status` 404; `{bad` gives 1; a null input pointer
with length 3 gives -1; after `destroy`, a request on the handle gives -1. Also add: 17th
`create` while 16 instances live gives 0 (destroy them after); `read` with a buffer one byte too
short returns the length and writes nothing; a non-null pointer with a length above 64 MiB gives
-1 (§9.5 checks the length before reading the buffer, so a short buffer is safe here).

### 12.4 New tests for parts that had none

- **Loader** (`romevi-script-loader`, unit tests in the crate): each request of §8.3 serialises to
  the exact JSON of the table (e.g. `{"op":"cancel","resource":"hud","task":3}`); the `Display`
  texts of `Error::Abi`, `Error::Runtime("x")`, `Error::Encoding`; `Plugin::load` of a path that
  does not exist gives `Error::Io`.
- **Native bridge** (plugin, unit test): a fake bridge returning a negative number, an
  over-capacity length, `{"error":"no"}`, `{"x":1}` and `[1,2]` gives the five results of §9.10.
- **`require`**: a resource of `scripts { 'a.lua', 'b.lua' }` where `b.lua` is required by
  `a.lua` and returns a table: `b.lua` runs once; `require('b')` and `require('b.lua')` give the
  same table; `require('c')` raises `require is limited to declared resource scripts`; a
  required script that fails can be required again (it runs again).
- **Runtime queue**: `record` with a line `res/x: (ended quietly) gone` gives a `Debug` from `res`
  with `a waiting thread ended: gone` in `drain()`, and `errors` stays empty; 65 ordinary lines
  keep the last 64.
- **Commands**: a line over 4096 bytes → `command length limit`; an unknown name → `unknown
  command`; a restricted command from a player who is not authorised → `restricted command`, from
  the console (source 0) it runs; `/name` and `name` reach the same handler.
- **Tick budget**: with two resources that each have a thread printing once a tick, a tick with
  a zero budget runs no thread (nothing printed); the next tick with a normal budget runs both.
