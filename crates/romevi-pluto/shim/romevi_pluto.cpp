// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// What ROME VI adds to the Pluto it builds (crates/romevi-pluto): stand-ins for the libraries the
// build leaves out, the four Soup functions the kept files name from files left out, and the two
// calls mlua has no name for. Pluto's own files (pluto/) are never edited.
#define LUA_CORE
#include "lprefix.h"
#include "lua.h"
#include "lauxlib.h"
#include "lualib.h"
#include "lstate.h"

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

// Pluto's compatible mode for the whole state: its new keywords are plain names.
extern "C" void romevi_pluto_set_compatible (lua_State *L, int compatible) {
  G(L)->setCompatibilityMode(compatible != 0);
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
