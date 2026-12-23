# The script runtime: Pluto

Resources and in-game functions are written in Pluto 0.14.0 (https://pluto-lang.org/, MIT), a
superset of Lua 5.5.1. This note says how it is built, with which flags and why, what the sandbox
holds a script to, the binary chunk format the in-game check reads, and how to move to a later
Pluto. The API on top of it is in SCRIPT-API.md; what the sandbox means for players is in
docs/framework/SECURITY.md.

There is one runtime for the server and the game. `romevi-script` holds the sandbox and the API;
`romevi-pluto` builds the language for it.

## The build

`crates/romevi-pluto` compiles Pluto from source and links it for mlua. mlua's `lua55` binding
matches Pluto 0.14.0's C API; mlua-sys's `external` feature tells it that another crate compiles
and links the interpreter. There is no fork of mlua.

| Folder | What |
| --- | --- |
| `pluto/` | Upstream's `src/` tree and `LICENSE`, byte for byte, pinned by a hash (`docs/design/refactor/pins/pluto.txt`). Never edited. `UPSTREAM.md` names the tag and the commit. |
| `patches/` | ROME VI's changes to it, one patch a file. The build applies each to a copy and fails when one does not fit exactly. Today: `in-operator.patch` (`in` on two strings searches in linear time), `interpolated-values.patch` (every value of `$"..."` goes through `tostring`, also one with no text before it) and `safe-navigation-fields.patch` (a keyword is a field's name after `?.`, as after `.`). |
| `shim/romevi_pluto.cpp` | Our C++: stand-ins for the libraries left out, the four functions of Soup's that kept files name in files left out, and the calls mlua has no name for (compatible mode, the search behind `in`, the count of C++ blocks, loading a file of our own that is compiled already). |
| `src/lib.rs` | Those calls for Rust. The script runtime's only `unsafe` is here, so `romevi-script` keeps `#![forbid(unsafe_code)]`. |

`build.rs` makes two static libraries:

- **`soup`**, Pluto's support library, without its OS and network files (`SOUP_LEFT_OUT`). Some of
  those seed their strings from `__TIME__`: they do not compile in a reproducible build, and a build
  seeded by the clock is not one. Their code (sockets, TLS, DNS) has no place in the server or the
  game either.
- **`pluto`**, every file but those in `LEFT_OUT`, with the shim. It is linked whole
  (`+whole-archive`), so the order of crates on the link line does not matter.

MSVC compiles them as C++20 (Soup refuses less there), other compilers as C++17. On Windows the
server and the in-game script DLL then need `MSVCP140.dll` and `VCRUNTIME140_1.dll` beside
`VCRUNTIME140.dll`, all from the Visual C++ redistributable; the owners' install page names it. On
Linux the build needs a C++ compiler and a static C++ library for the target: `cpp_library` names
`c++` under zig and clang's systems and `stdc++` under GCC, and `CXXSTDLIB` overrides it.

### Why the extra libraries are left out

Pluto preloads 20 libraries of its own: `crypto`, `json`, `base32`, `base58`, `base64`, `assert`,
`vector3`, `url`, `*`, `cat`, `http`, `scheduler`, `bigint`, `xml`, `regex`, `ffi`, `canvas`,
`buffer`, `wasm`, `socket`. None is compiled, nor are `io`, `package` and `debug`.

Not opening them is not enough. `$name.func(constants)` runs `func` **while a script compiles**,
from a table built into the parser, whichever libraries the state opened. So the files are not in
the program at all, and the shim gives each name an empty function list: such a call does not
compile.

A library that is to be added later needs an audit for three things first: no access to the
machine, memory inside the state's limit, no unbounded time inside one C call. A test fails when
upstream adds a library that has neither a stand-in nor an audit.

## Build flags

`DEFINES` in `build.rs`:

| Define | Why |
| --- | --- |
| `LUA_USE_LONGJMP` | Errors and yields jump, as mlua's own error handling expects. See below. |
| `PLUTO_NO_FILESYSTEM` | No `io`, no `os.remove` or `os.rename`; `$include` is an error. |
| `PLUTO_NO_OS_EXECUTE` | No `os.execute`, no `io.popen`. |
| `PLUTO_NO_BINARIES` | No C modules through `require`. |
| `PLUTO_SAFE_DEBUG_LIB`, `PLUTO_DISABLE_HTTP_COMPLETELY` | Only for the day one of those files is compiled by mistake. |
| `PLUTO_DISABLE_COMPILED` | The loader refuses bytecode even if a caller forgets text mode. ROME VI's own API files are the one exception, and do not go through it: see [The API's files](#the-apis-files-compiled-once). |
| `PLUTO_DISABLE_UNMODERATED_LOAD` | The base library's `load` refuses at the source. |
| `PLUTO_NO_DEFAULT_TABLE_METATABLE` | Plain tables have no metatable. See below. |
| `PLUTO_SHORT_ERRORS` | One-line errors in Lua's shape, which `sandbox/failure.rs` reads. |
| `PLUTO_WARN_NON_PORTABLE_NAME` | Off upstream. The warning for a keyword used as a name, which an author must see. |
| `PLUTO_NO_WARN_VAR_SHADOW`, `PLUTO_NO_WARN_UNUSED` | On upstream. Plain Lua shadows locals and leaves some unused; those warnings would hide the ones that matter. A script turns them on for itself. |
| `LUA_USE_WINDOWS`, `LUA_USE_LINUX` | By target. |

Left undefined on purpose:

- `PLUTO_COMPATIBLE_MODE`: the mode is a resource's choice (`compatible_mode` in its manifest).
- `PLUTO_ILP_ENABLE`, `PLUTO_ETL_ENABLE`, `PLUTO_MEMORY_LIMIT`: the sandbox has its own instruction
  budget and memory limit. Pluto's are constants for the whole process, and its loop guard is not
  meant for security.
- `PLUTO_ENABLE_TABLE_FREEZING`, `PLUTO_PARANOID_KEYWORD_DETECTION`, `PLUTO_USE_COLORED_OUTPUT`,
  `PLUTO_NO_UTF8`. `LUA_COMPAT_GLOBAL` keeps its default, so `global` still works as a name.

### longjmp

Pluto raises C++ exceptions by default. mlua's error handling is written for `longjmp`, every
`coroutine.yield` passes through the same path, and in the prototype an error or a yield cost 2.2
to 2.5 times more with exceptions.

The price: `longjmp` runs no C++ destructor, on MSVC either. A C++ object alive when an error is
raised is lost on the C++ heap, outside the state's memory limit. So **no function a script can
reach owns a C++ container**:

- the functions of Pluto's that do are ROME VI's own (`sandbox/strings.rs`, `sandbox/library.rs`),
  or are not given to scripts (`dumpvar`, `exportvar`);
- the parser holds some, and frees them on every path;
- tests count the blocks the C++ code holds (`romevi_pluto::cpp_heap_blocks`) before and after
  failing calls, and want no difference.

`/EHsc` is passed on MSVC as a second net. Nothing relies on it.

### No default table metatable

Upstream gives every table one shared metatable, so that `t:insert(x)` works. It is off here:

- `getmetatable({}) == nil` stays true; the API's own code and resources test for "has a metatable";
- that metatable would be one table every other one points to, and a script could change it;
- mlua reads tables without a metatable directly, and others through a protected call.

`sandbox/failure.rs` tells an author who writes `t:insert(x)` to write `table.insert(t, x)`.

## The sandbox

`crates/romevi-script/src/sandbox/`. A state is made by one of the constructors of `Sandbox`, never
by mlua's (clippy refuses it):

| Constructor | For |
| --- | --- |
| `with_budget(budget, compatible)` | A server resource |
| `for_game(budget, compatible)` | A resource's in-game functions in a player's game |
| `scratch(compatible)` | Compiling and inspecting code outside a resource; no instruction limit |

The rules:

- **Allowlists** (`allowed.rs`). Of the globals and of each library, the state keeps what a list
  names; every other name is deleted. Pluto adds functions with its releases, and this way an update
  cannot add one unseen. A pin lists every name both kinds of state have.
- **Our own functions.** `strings.rs` (Rust) and `library.rs` (written in the scripts' own language,
  so the instruction limit sees every step) replace the functions of Pluto's that could hold memory
  outside the limit, end the process or hold it. The head of each file names them and the reasons.
  `string.rfind` is on ROME VI's metered matcher everywhere; in a game, so are `find`, `match`,
  `gmatch` and `gsub` (`pattern.rs`). All take Pluto's arguments and give its results, and raise an
  ordinary error where Pluto's would not.
- **Counted loops.** Library functions that loop as far as an argument or a `__len` says
  (`table.insert`, `remove`, `move`, `concat`, `unpack`, `sort`, `sorted`, `create`, `string.rep`,
  `string.levenshtein`, `range`) stay Pluto's own. The shim counts the places first and charges one
  instruction for 32 of them (`counted` in `shim/romevi_pluto.cpp`), then calls the function in the
  same frame, so results and errors stay the same. A table with its own `__len` goes to a function in
  `library.rs` instead, because its length could change between the count and the loop.
- **Memory.** 16 MiB a state, through mlua's allocator. In a game, running out stops the thread even
  when the script catches the error.
- **Instructions.** 100,000 a run, charged by a hook every 1,000. Wrappers around everything that
  catches errors (`GUARDS`) let the limit's error through.
- **Text only.** Bytecode is refused.
- **Compatible mode** holds for a whole state: every script, every `require`, every in-game
  function. The manifest itself is always read in compatible mode, so that a key can never collide
  with a later keyword. The game compiles a function's text itself, so `fn.define` carries the mode.
- **Warnings** (`warnings.rs`). A server resource prints Pluto's compile warnings and `warn(...)` as
  `warning:` lines. A game drops them: the server compiled the same text first. The keyword warning
  is dropped in compatible mode and shown once per word and file otherwise.
- **The API's own files** (`src/api/*.lua`, `src/ingame/*.lua`) compile in both modes without a
  warning.

### Finding an in-game function's text

`ingame/source.rs` cuts a function's text out of its script. The words (`sandbox/lex.rs`) only
propose where it may start and end; each candidate is compiled and compared with the function
itself, so neither the language mode nor the block syntax needs knowing there. A lambda is found
too.

A script's own `pluto_use`, and a keyword it took as a name, do not reach the text the game
compiles. The server refuses such a function and says why.

## The binary chunk

`ingame/dump.rs` reads what `lua_dump` writes, to compare two functions' code and to list a
function's globals and captured locals. Nothing there runs a chunk. The format is Lua 5.5's with
Pluto's format byte:

| Part | Layout |
| --- | --- |
| Header | `\x1bLua`; version byte `0x55`; format byte (`0`, or `'P'` with the least version of Pluto that runs it, when the function uses one of Pluto's own instructions); `\x19\x93\r\n\x1a\n`; four checks, each a size byte and a value: `int` (-0x5678), instruction (0x12345678), integer (-0x5678), float (-370.5). Then one byte: the main function's upvalue count |
| Varint | Seven bits a byte, most significant first. Every byte but the last has its top bit set |
| Function | First line, last line (varints); parameters, flags, stack size (bytes); code; constants; upvalues; inner functions; source; debug information |
| Code | A count, zero bytes up to a multiple of 4 from the start of the chunk, then the instructions |
| Constants | A tag byte, then: a float as 8 bytes; an integer as a zigzag varint; a string; nothing for nil, false and true |
| Strings | A size varint. 0 is followed by an index: 0 is no string, `n` the nth string of this chunk. Otherwise `size - 1` bytes and a zero byte, and the string takes the next index |
| Upvalues | `instack`, `index` and `kind`, a byte each |
| Debug | Line information; absolute line information (a count, padding to 4, pairs of `int`); local variables; upvalue names |

An instruction has its opcode in the low 7 bits, `A` at bit 7, `k` at 15, `B` at 16 and `C` at 24.
The reader looks at `OP_GETTABUP` (11), `OP_SETTABUP` (15) and `OP_ERRNNIL` (82), each of which
names a global. A test reads chunks of the linked Pluto, so an update that moves the format fails
there.

## The API's files, compiled once

Every resource has a state of its own, and the whole API (`src/api/*.lua`) runs in it. Compiling
those files took 37 of the 45 ms a resource's start took. So a process compiles each file once
(`romevi_pluto::Compiled`, kept by `classes/install.rs`), and every later state, a server resource's
or a game's, loads the compiled form from memory.

- **No other bytecode gets in.** `Compiled` is made from source text only, in the same process; it has
  no constructor from bytes. Pluto's loader goes on refusing every binary chunk
  (`PLUTO_DISABLE_COMPILED`), and nothing a script can reach leads to the shim's
  `romevi_pluto_load_compiled`.
- It keeps the files' names and lines, so errors read as before.
- The files are compiled in Pluto's default mode, for a resource in compatible mode too: that mode
  only changes how a text is read, and theirs is the same in both.
- The process's first start compiles them and takes a little longer.

## Speed

`crates/romevi-script/tests/speed.rs` prints these tables (`speed_report`, an ignored test that
asserts nothing). Measured on 2026-12-23 on Windows (Intel Core i7-9700K, MSVC, release): the last
main with Lua 5.4 (`46cff728`) against the same main with Pluto (`708e7658`), so the API is the
same. Each number is the fastest of five rounds, the two runtimes in turn, and each case runs five
times in a round. Rounds of one build differ by 10 to 20 %, some cases by more: read a ratio near 1
as no difference. The cases run without the sandbox's memory limit.

A server resource:

| Case | Lua 5.4 ms | Pluto ms | Pluto / Lua |
| --- | --- | --- | --- |
| `fib(30)` calls | 121 | 112 | 0.93 |
| integer loop, 20 M | 456 | 416 | 0.91 |
| float math, 5 M | 326 | 320 | 0.98 |
| array appends, 400 k | 15.1 | 11.6 | 0.77 |
| hash writes, 2 M | 265 | 268 | 1.01 |
| field reads, 10 M | 272 | 261 | 0.96 |
| method calls, 5 M | 328 | 322 | 0.98 |
| closures, 3 M | 522 | 555 | 1.06 |
| string building, 100 k | 42.3 | 33.9 | 0.80 |
| `string.format`, 500 k | 311 | 293 | 0.94 |
| `gsub`, 200 k | 103 | 95.9 | 0.93 |
| `pcall`, 3 M | 649 | 579 | 0.89 |
| a call into Rust, 2 M | 72.8 | 70.7 | 0.97 |
| coroutine switches, 1 M | 1448 | 1399 | 0.97 |
| `pairs`, 200 keys x 20 k | 185 | 219 | 1.18 |
| `table.sort`, 200 k | 83.9 | 80.2 | 0.96 |

In a player's game, where every string pattern is metered too:

| Case | Lua 5.4 ms | Pluto ms | Pluto / Lua |
| --- | --- | --- | --- |
| `fib(30)` calls | 121 | 120 | 0.99 |
| integer loop, 20 M | 446 | 444 | 1.00 |
| float math, 5 M | 333 | 342 | 1.03 |
| array appends, 400 k | 16.4 | 12.0 | 0.73 |
| hash writes, 2 M | 270 | 294 | 1.09 |
| field reads, 10 M | 282 | 269 | 0.95 |
| method calls, 5 M | 337 | 324 | 0.96 |
| closures, 3 M | 531 | 536 | 1.01 |
| string building, 100 k | 41.3 | 33.7 | 0.82 |
| `string.format`, 500 k | 297 | 310 | 1.04 |
| `gsub`, 200 k | 279 | 279 | 1.00 |
| `pcall`, 3 M | 951 | 866 | 0.91 |
| a call into Rust, 2 M | 73.0 | 73.2 | 1.00 |
| coroutine switches, 1 M | 1462 | 1500 | 1.03 |
| `pairs`, 200 keys x 20 k | 206 | 207 | 1.00 |
| `table.sort`, 200 k | 91.8 | 79.4 | 0.86 |

Through the API, from the start of a resource until it is done:

| Case | Lua 5.4 ms | Pluto ms | Pluto / Lua |
| --- | --- | --- | --- |
| a resource starts | 15.1 | 39.3 | 2.60 |
| `Hash.Of`, 100 k | 83.6 | 104 | 1.25 |
| `Thread.Wait(0)`, 10 k | 76.3 | 93.6 | 1.23 |

The two cases below the first row hold the same start: without it they are no slower than on Lua 5.4.

These rounds are from before the API's files were compiled once
([above](#the-apis-files-compiled-once)). What that changed was timed on its own, on the same PC
in the night to 2026-12-23, twelve starts in a row, with other builds possibly running (read the
size of the difference, not the tenths):

| A resource's start, ms | Lua 5.4 | Pluto, before | Pluto, compiled once |
| --- | --- | --- | --- |
| Compiling the API | 9 | 37 | once a process |
| Running it | 3 | 4 | not timed alone |
| All of it | 13.5 | 45 | 10 |
| The first in the process | 15 | 68 | 83 |
| In a game, until its first function is ready | 2.2 | not timed | 2.4 |

`pairs` has no plain cause for its 1.18 on the server: the game has the same function and shows
1.00, and a run before this one showed 1.07 and 1.09.

## Updating Pluto

`crates/romevi-pluto/pluto/UPSTREAM.md` has the steps. In short:

1. Replace the vendored folder with the new tag's `src/` and `LICENSE`, record the tag, rewrite the
   pin.
2. Make each patch again against the new file, or drop it when upstream has the change.
3. Build. A test names a preloaded library that is new: leave it out with a stand-in, or audit it.
4. Compare `f_parser` in `ldo.cpp` with the old tag's: `romevi_pluto_load_compiled` in the
   shim does what its part for binary chunks does. Then read the kept libraries for functions that
   own a C++ container, take unbounded time or memory inside one call, or do not check their
   arguments. Replace them or leave them off the allowlist.
5. Run the tests. The allowlist pin names every new function; the chunk and token tests say whether
   `dump.rs` or `lex.rs` must move; the block count must stay at zero.
6. Compare `luaconf.h` with the old tag's: every new `PLUTO_*` macro is defined with its reason, or
   listed above as left undefined. If the Lua version changed, mlua's binding must match it.
7. A new keyword goes into `lex.rs` and the guides. It, or any change of the in-game language,
   raises the protocol; a library addition alone does not.
8. Run the speed report, and update the notices and the version number in the guides.
