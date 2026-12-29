// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// What ROME VI adds to the Pluto it builds (crates/romevi-pluto): stand-ins for the libraries the
// build leaves out, the four Soup functions the kept files name from files left out, and the two
// calls mlua has no name for. Pluto's own files (pluto/) are never edited.
#define LUA_CORE
#include <string_view>
#include "lprefix.h"
#include "lua.h"
#include "lauxlib.h"
#include "lualib.h"
#include "lstate.h"
#include "lfunc.h"
#include "lgc.h"
#include "lapi.h"
#include "ltable.h"
#include "lundump.h"
#include "lzio.h"

#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <new>

// ---- Stand-ins for the libraries left out ----

// No function: the parser's table of compile-time calls finds none in a library left out, so
// `$crypto.joaat("x")` fails to compile with Pluto's own error.
static const luaL_Reg no_functions[] = { {NULL, NULL} };

// An empty table in place of a library: what `luaopen_<name>` gives to whoever opens it.
static int empty_library (lua_State *L) {
  lua_newtable(L);
  return 1;
}

// One stand-in per library Pluto preloads (lualib.h, `Pluto::all_preloaded`); the crate's test
// fails when upstream adds a library that has none here.
#define STAND_IN(symbol, libname) \
  LUAMOD_API int luaopen_##symbol (lua_State *L) { return empty_library(L); } \
  const Pluto::PreloadedLibrary Pluto::preloaded_##symbol { libname, no_functions, &luaopen_##symbol };

STAND_IN(crypto, PLUTO_CRYPTOLIBNAME)
STAND_IN(json, PLUTO_JSONLIBNAME)
STAND_IN(base32, PLUTO_BASE32LIBNAME)
STAND_IN(base64, PLUTO_BASE64LIBNAME)
STAND_IN(assert, PLUTO_ASSERTLIBNAME)
STAND_IN(vector3, PLUTO_VECTOR3LIBNAME)
STAND_IN(url, PLUTO_URLLIBNAME)
STAND_IN(star, PLUTO_STARLIBNAME)
STAND_IN(cat, PLUTO_CATLIBNAME)
STAND_IN(http, PLUTO_HTTPLIBNAME)
STAND_IN(scheduler, PLUTO_SCHEDULERLIBNAME)
STAND_IN(bigint, PLUTO_BIGINTLIBNAME)
STAND_IN(xml, PLUTO_XMLLIBNAME)
STAND_IN(regex, PLUTO_REGEXLIBNAME)
STAND_IN(ffi, PLUTO_FFILIBNAME)
STAND_IN(canvas, PLUTO_CANVASLIBNAME)
STAND_IN(buffer, PLUTO_BUFFERLIBNAME)
STAND_IN(wasm, PLUTO_WASMLIBNAME)
STAND_IN(base58, PLUTO_BASE58LIBNAME)
STAND_IN(socket, PLUTO_SOCKETLIBNAME)

// `io` at compile time (`$io.contents(...)`): nothing.
const Pluto::ConstexprLibrary Pluto::constexpr_io { LUA_IOLIBNAME, no_functions };

// `io`, `package` and `debug` are not compiled either; mlua names their openers, and a state made
// with all of mlua's libraries gets an empty table for each. `package` holds one empty table,
// `searchers`, because mlua's safe constructor writes its C-module refusal into it.
LUAMOD_API int luaopen_io (lua_State *L) { return empty_library(L); }
LUAMOD_API int luaopen_debug (lua_State *L) { return empty_library(L); }
LUAMOD_API int luaopen_package (lua_State *L) {
  empty_library(L);
  lua_newtable(L);
  lua_setfield(L, -2, "searchers");
  return 1;
}

// Nothing opens "every library" at once.
LUALIB_API void luaL_openselectedlibs (lua_State *L, uint64_t load, uint64_t preload) {
  (void)load;
  (void)preload;
  luaL_error(L, "ROME VI opens its libraries one by one");
}

// ---- The calls mlua has no name for ----

// The operator `in` on two strings (patches/in-operator.patch): the search Rust hands over before
// the first state is made, whose time is linear in the two lengths.
using Contains = bool (*)(const char *text, size_t length, const char *wanted, size_t wanted_length);
static std::atomic<Contains> contains { nullptr };

extern "C" void romevi_pluto_set_contains (Contains search) {
  contains.store(search, std::memory_order_release);
}

bool romevi_pluto_contains (const char *text, size_t length, const char *wanted, size_t wanted_length) {
  if (const Contains search = contains.load(std::memory_order_acquire))
    return search(text, length, wanted, wanted_length);
  return std::string_view(text, length).find(std::string_view(wanted, wanted_length)) != std::string_view::npos;
}

// ---- Library functions that loop as far as an argument says ----
//
// Each keeps Pluto's own function, called in the same frame, so its results and errors stay what
// they are. Before it runs, the places it will go through are counted, and when they are many
// their cost is charged to the instruction limit, which cannot see inside a C function. A table
// with a `__len` of its own is worked on by a function in the scripts' language instead (metered
// like any script): its length could be another one the next time it is asked.

// Places one instruction pays for: a place costs a few nanoseconds, and a script that moves the
// elements of an ordinary list must not notice.
static constexpr lua_Unsigned PLACES_PER_INSTRUCTION = 32;
// Fewer places than this are not charged.
static constexpr lua_Unsigned FREE_PLACES = 64;
// No state has the memory or the stack for more elements at once: Pluto's own function says so.
static constexpr lua_Unsigned MOST_ELEMENTS = 1u << 24;
// Bytes `string.rep` writes for the cost of one place, and the most a state can hold.
static constexpr lua_Unsigned BYTES_PER_PLACE = 16;
static constexpr lua_Unsigned MOST_BYTES = 1u << 24;

// Argument `arg` as an integer, or `otherwise` when it is not one (Pluto's function refuses it).
static lua_Integer integer_or (lua_State *L, int arg, lua_Integer otherwise) {
  int is_integer;
  const lua_Integer value = lua_tointegerx(L, arg, &is_integer);
  return is_integer ? value : otherwise;
}

static lua_Integer length_of (lua_State *L, int arg) {
  return static_cast<lua_Integer>(lua_rawlen(L, arg));
}

// The places from `first` to `last`, both counted.
static lua_Unsigned places (lua_Integer first, lua_Integer last) {
  return last < first ? 0 : static_cast<lua_Unsigned>(last) - static_cast<lua_Unsigned>(first) + 1u;
}

// Places a state cannot hold are not charged: the function fails at once and says why.
static lua_Unsigned held (lua_Unsigned count) {
  return count > MOST_ELEMENTS ? 0 : count;
}

static lua_Unsigned count_insert (lua_State *L) {
  if (lua_gettop(L) != 3)
    return 0;
  const lua_Integer length = length_of(L, 1);
  const lua_Integer at = integer_or(L, 2, 0);
  return at < 1 ? 0 : places(at, length);
}

static lua_Unsigned count_remove (lua_State *L) {
  const lua_Integer length = length_of(L, 1);
  const lua_Integer at = integer_or(L, 2, length);
  return at < 1 ? 0 : places(at, length);
}

static lua_Unsigned count_move (lua_State *L) {
  return places(integer_or(L, 2, 1), integer_or(L, 3, 0));
}

static lua_Unsigned count_concat (lua_State *L) {
  return places(integer_or(L, 3, 1), integer_or(L, 4, length_of(L, 1)));
}

static lua_Unsigned count_unpack (lua_State *L) {
  return held(places(integer_or(L, 2, 1), integer_or(L, 3, length_of(L, 1))));
}

static lua_Unsigned count_sort (lua_State *L) {
  // Its comparisons, about: a quarter each, as cheap as they are beside a call.
  const lua_Unsigned length = static_cast<lua_Unsigned>(length_of(L, 1));
  lua_Unsigned rounds = 1;
  for (lua_Unsigned rest = length; rest > 1; rest >>= 1)
    ++rounds;
  return length / 4 * rounds;
}

static lua_Unsigned count_range (lua_State *L) {
  if (lua_isnoneornil(L, 2))
    return held(places(1, integer_or(L, 1, 0)));
  const lua_Integer step = integer_or(L, 3, 1);
  const lua_Unsigned all = places(integer_or(L, 1, 1), integer_or(L, 2, 0));
  return held(step > 1 ? all / static_cast<lua_Unsigned>(step) : all);
}

static lua_Unsigned count_create (lua_State *L) {
  const lua_Integer list = integer_or(L, 1, 0);
  const lua_Integer rest = integer_or(L, 2, 0);
  return held(places(1, list)) + held(places(1, rest));
}

static lua_Unsigned count_rep (lua_State *L) {
  const lua_Integer times = integer_or(L, 2, 0);
  const lua_Unsigned each = static_cast<lua_Unsigned>(length_of(L, 1)) + static_cast<lua_Unsigned>(length_of(L, 3));
  if (times <= 0 || each == 0 || static_cast<lua_Unsigned>(times) > MOST_BYTES / each)
    return 0;
  return static_cast<lua_Unsigned>(times) * each / BYTES_PER_PLACE;
}

static lua_Unsigned count_levenshtein (lua_State *L) {
  // One cell of its table for every pair of characters; a table no state can hold fails at once.
  const lua_Unsigned cells = static_cast<lua_Unsigned>(length_of(L, 1) + 1) * static_cast<lua_Unsigned>(length_of(L, 2) + 1);
  return cells > MOST_BYTES / sizeof(size_t) ? 0 : cells;
}

struct Counted {
  const char *library;  // a global table, or null for a global function
  const char *name;
  lua_Unsigned (*count) (lua_State *L);
};

static const Counted counted[] = {
  { "table", "insert", count_insert },
  { "table", "remove", count_remove },
  { "table", "move", count_move },
  { "table", "concat", count_concat },
  { "table", "unpack", count_unpack },
  { "table", "sort", count_sort },
  { "table", "sorted", count_sort },
  { "table", "create", count_create },
  { "string", "rep", count_rep },
  { "string", "levenshtein", count_levenshtein },
  { nullptr, "range", count_range },
};

// Upvalues: Pluto's function, what charges the limit, the function for tables with a `__len`
// (or nil), and the place in `counted`.
static int run_counted (lua_State *L) {
  if (!lua_isnil(L, lua_upvalueindex(3)) && lua_type(L, 1) == LUA_TTABLE && luaL_getmetafield(L, 1, "__len") != LUA_TNIL) {
    lua_pop(L, 1);
    lua_pushvalue(L, lua_upvalueindex(3));
    lua_insert(L, 1);
    lua_call(L, lua_gettop(L) - 1, LUA_MULTRET);
    return lua_gettop(L);
  }
  const lua_Unsigned count = counted[lua_tointeger(L, lua_upvalueindex(4))].count(L);
  if (count >= FREE_PLACES) {
    luaL_checkstack(L, 2, nullptr);
    lua_pushvalue(L, lua_upvalueindex(2));
    lua_pushinteger(L, static_cast<lua_Integer>(count / PLACES_PER_INSTRUCTION));
    lua_call(L, 1, 0);  /* raises when the limit is reached */
  }
  return lua_tocfunction(L, lua_upvalueindex(1))(L);
}

// `setmetatable` that never takes a `__gc`: Lua calls one with hooks off, so a script's would run
// past the instruction limit, and when the state closes too. The field stays in the metatable, but
// is not there while Pluto's function looks for it. Upvalue: Pluto's function.
static int set_metatable (lua_State *L) {
  const lua_CFunction native = lua_tocfunction(L, lua_upvalueindex(1));
  bool finalizer = false;
  if (lua_type(L, 1) == LUA_TTABLE && lua_type(L, 2) == LUA_TTABLE) {
    lua_pushliteral(L, "__gc");
    finalizer = lua_rawget(L, 2) != LUA_TNIL;
    lua_pop(L, 1);
  }
  // A protected metatable makes Pluto's function raise: the field must not be gone by then.
  if (!finalizer || luaL_getmetafield(L, 1, "__metatable") != LUA_TNIL) {
    lua_settop(L, lua_gettop(L) < 2 ? lua_gettop(L) : 2);
    return native(L);
  }
  lua_settop(L, 2);
  lua_pushliteral(L, "__gc");
  lua_rawget(L, 2);
  lua_pushliteral(L, "__gc");
  lua_pushnil(L);
  lua_rawset(L, 2);
  lua_pushvalue(L, 1);
  lua_pushvalue(L, 2);
  lua_setmetatable(L, -2);
  lua_pushliteral(L, "__gc");
  lua_pushvalue(L, 3);
  lua_rawset(L, 2);
  lua_settop(L, 1);
  return 1;
}

// Stack: what charges the limit, and a table of the functions for tables with a `__len`, by name.
extern "C" void romevi_pluto_count_loops (lua_State *L) {
  luaL_checkstack(L, 8, nullptr);
  const int charge = lua_absindex(L, -2);
  const int own = lua_absindex(L, -1);
  lua_Integer place = 0;
  for (const Counted& entry : counted) {
    lua_pushglobaltable(L);
    if (entry.library != nullptr) {
      lua_getfield(L, -1, entry.library);
      lua_remove(L, -2);
    }
    if (lua_getfield(L, -1, entry.name) != LUA_TFUNCTION || !lua_iscfunction(L, -1))
      luaL_error(L, "the library has no function '%s' to count", entry.name);
    lua_pushvalue(L, charge);
    lua_getfield(L, own, entry.name);
    lua_pushinteger(L, place++);
    lua_pushcclosure(L, run_counted, 4);
    lua_setfield(L, -2, entry.name);
    lua_pop(L, 1);
  }
  lua_getglobal(L, "setmetatable");
  lua_pushcclosure(L, set_metatable, 1);
  lua_setglobal(L, "setmetatable");
}

// Pluto's compatible mode for the whole state: its new keywords are plain names.
extern "C" void romevi_pluto_set_compatible (lua_State *L, int compatible) {
  G(L)->setCompatibilityMode(compatible != 0);
}

// ---- Recording which functions run (src/record/) ----
//
// A state has one hook, and the instruction limit has it. While a resource is recorded, its running
// threads have `record_hook` instead: it hands the counted instructions on to the limit's own hook, and
// tells Rust of every call and return. A coroutine takes the hook of the one that makes it.

struct Moment {
  const void *global;    // the state the thread belongs to
  const void *thread;
  const void *frame;     // the call that starts or ends
  const void *caller;    // the one below it; null at the bottom of the thread
  const void *function;  // what runs in it: the same address for the same function
  int line;              // where the function begins; -1 for a function of the server
  int kind;              // LUA_HOOKCALL, LUA_HOOKTAILCALL or LUA_HOOKRET
};

struct Described {
  const char *source;
  size_t source_size;
  const char *name;  // null when the call has no name for it
};

using OnMoment = bool (*)(lua_State *L, const Moment *moment);
static std::atomic<OnMoment> on_moment { nullptr };
// The instruction limit's hook: mlua's, the same one in every state.
static std::atomic<lua_Hook> limit_hook { nullptr };

static constexpr int RECORDED = LUA_MASKCALL | LUA_MASKRET;

static const void *function_of (const CallInfo *ci, int *line) {
  const TValue *value = s2v(ci->func.p);
  *line = -1;
  if (ttisLclosure(value)) {
    const Proto *proto = clLvalue(value)->p;
    *line = proto->linedefined;
    return proto;
  }
  if (ttisCclosure(value))
    return clCvalue(value);
  if (ttislcf(value))
    return reinterpret_cast<const void *>(fvalue(value));
  return nullptr;
}

static const void *caller_of (const lua_State *L, const CallInfo *ci) {
  const CallInfo *below = ci->previous;
  return below == &L->base_ci ? nullptr : below;
}

extern "C" void romevi_pluto_unrecord (lua_State *L);

static void record_hook (lua_State *L, lua_Debug *ar) {
  if (ar->event == LUA_HOOKCOUNT || ar->event == LUA_HOOKLINE) {
    if (const lua_Hook limit = limit_hook.load(std::memory_order_relaxed))
      limit(L, ar);  /* raises when the limit is reached */
    return;
  }
  const CallInfo *ci = ar->i_ci;
  Moment moment { G(L), L, ci, caller_of(L, ci), nullptr, -1, ar->event };
  moment.function = function_of(ci, &moment.line);
  const OnMoment tell = on_moment.load(std::memory_order_relaxed);
  if (tell == nullptr || !tell(L, &moment))
    romevi_pluto_unrecord(L);  /* a coroutine left over from a recording that ended */
}

extern "C" void romevi_pluto_on_moment (OnMoment tell) {
  on_moment.store(tell, std::memory_order_relaxed);
}

// The thread on top of the stack is recorded from its next call on. Returns its state's address.
extern "C" const void *romevi_pluto_record (lua_State *from) {
  lua_State *L = lua_tothread(from, -1);
  if (L == nullptr)
    return nullptr;
  if (L->hook != record_hook) {
    if (L->hook != nullptr)
      limit_hook.store(L->hook, std::memory_order_relaxed);
    lua_sethook(L, record_hook, L->hookmask | RECORDED, L->basehookcount);
  }
  return G(L);
}

// Gives the thread the instruction limit's hook back.
extern "C" void romevi_pluto_unrecord (lua_State *L) {
  if (L->hook == record_hook)
    lua_sethook(L, limit_hook.load(std::memory_order_relaxed), L->hookmask & ~RECORDED, L->basehookcount);
}

// The innermost call of a thread, and the one below a call; null when there is none.
extern "C" const void *romevi_pluto_top_frame (lua_State *L) {
  return L->ci == &L->base_ci ? nullptr : L->ci;
}

extern "C" const void *romevi_pluto_caller (lua_State *L, const void *frame) {
  return caller_of(L, static_cast<const CallInfo *>(frame));
}

extern "C" const void *romevi_pluto_function (const void *frame, int *line) {
  return function_of(static_cast<const CallInfo *>(frame), line);
}

extern "C" void romevi_pluto_describe (lua_State *L, const void *frame, Described *out) {
  lua_Debug ar;
  ar.name = nullptr;
  ar.i_ci = const_cast<CallInfo *>(static_cast<const CallInfo *>(frame));
  lua_getinfo(L, "Sn", &ar);
  *out = Described { ar.source, ar.srclen, ar.name };
}

// ---- ROME VI's own compiled files ----

// A chunk in memory, handed to Pluto's reader in one piece.
struct Chunk {
  const char *bytes;
  size_t size;
};

static const char *read_chunk (lua_State *L, void *data, size_t *size) {
  (void)L;
  Chunk *chunk = static_cast<Chunk *>(data);
  *size = chunk->size;
  chunk->size = 0;
  return *size == 0 ? nullptr : chunk->bytes;
}

// Pushes the function of a binary chunk this process made from its own source (`Compiled` in
// src/lib.rs). Pluto's loader refuses every binary chunk (`PLUTO_DISABLE_COMPILED`), and goes on
// doing so: this calls the step behind that refusal, as `f_parser` in ldo.cpp would, and nothing a
// script can reach leads here. A damaged chunk could do anything, so never give it bytes from
// elsewhere.
extern "C" void romevi_pluto_load_compiled (lua_State *L, const char *bytes, size_t size, const char *name) {
  luaL_checkstack(L, 4, nullptr);
  Chunk chunk { bytes, size };
  ZIO stream;
  luaZ_init(L, &stream, read_chunk, &chunk);
  if (zgetc(&stream) != LUA_SIGNATURE[0])
    luaL_error(L, "not a compiled file");
  Table *anchor = luaH_new(L);  /* holds what is loaded until the function does */
  sethvalue2s(L, L->top.p, anchor);
  api_incr_top(L);
  LClosure *function = luaU_undump(L, &stream, anchor, name, 0);
  setclLvalue2s(L, L->top.p, function);
  api_incr_top(L);
  luaF_initupvals(L, function);
  lua_remove(L, -2);
  lua_pushglobaltable(L);  /* its first upvalue is the globals, as `lua_load` sets it */
  if (lua_setupvalue(L, -2, 1) == nullptr)
    lua_pop(L, 1);
}

// The blocks Pluto's C++ code holds on the C++ heap, outside the state's memory limit. The
// server and the game's script module hold no other C++, so the count is Pluto's.
static std::atomic<long long> live_blocks{0};

static void* counted_new (std::size_t size) {
  void* block = std::malloc(size ? size : 1);
  if (!block) throw std::bad_alloc();
  live_blocks.fetch_add(1, std::memory_order_relaxed);
  return block;
}

static void counted_delete (void* block) noexcept {
  if (block) {
    live_blocks.fetch_sub(1, std::memory_order_relaxed);
    std::free(block);
  }
}

void* operator new (std::size_t size) { return counted_new(size); }
void* operator new[] (std::size_t size) { return counted_new(size); }
void operator delete (void* block) noexcept { counted_delete(block); }
void operator delete[] (void* block) noexcept { counted_delete(block); }
void operator delete (void* block, std::size_t) noexcept { counted_delete(block); }
void operator delete[] (void* block, std::size_t) noexcept { counted_delete(block); }

extern "C" long long romevi_pluto_cpp_blocks (void) {
  return live_blocks.load(std::memory_order_relaxed);
}

// ---- Soup functions defined in files left out ----

// Declared by Soup's own headers, so a changed signature fails to compile.
#include "vendor/Soup/soup/os.hpp"
#include "vendor/Soup/soup/dnsOsResolver.hpp"

NAMESPACE_SOUP
{
  // `os.sleep` is not given to scripts: sleeping does nothing.
#if SOUP_WINDOWS
  void os::fastSleep (unsigned int ms) noexcept { (void)ms; }
#else
  void os::sleep (unsigned int ms) noexcept { (void)ms; }
#endif

  // Soup's own (base.cpp, left out) throw; under longjmp the process stops with the message.
  void throwAssertionFailed () {
    std::fputs("Soup assertion failed\n", stderr);
    std::abort();
  }

  void throwAssertionFailed (const char* what) {
    std::fprintf(stderr, "Soup assertion failed: %s\n", what ? what : "");
    std::abort();
  }

  // `os.dnsresolve` is not given to scripts: no record is ever found.
  Optional<std::vector<UniquePtr<dnsRecord>>> dnsOsResolver::staticLookup (dnsType qtype, const std::string& name) {
    (void)qtype;
    (void)name;
    return {};
  }
}
