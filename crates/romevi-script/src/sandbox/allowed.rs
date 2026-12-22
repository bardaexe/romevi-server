// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource's state keeps of Pluto's libraries: one sorted list per table, and every
//! other name is deleted. Pluto adds globals and library functions with its releases, so the
//! sandbox names what it keeps rather than what it removes: an update cannot add a function
//! unseen (the pin `docs/design/refactor/pins/script-globals.txt` and its test name every one).
use mlua::{Table, Value};

/// The base library's globals, and the libraries' tables, a resource keeps. Left out of
/// Pluto's: `load`, `loadfile`, `dofile` (they load code), `collectgarbage` (the collector is
/// the host's), `dumpvar` and `exportvar` (unbounded C++ strings), `wcall` (it takes the state's
/// warning function), `callonce` (registry keys), `newuserdata` (userdata are mlua's), and the
/// deprecated `sdiv`, `udiv`, `smod`, `umod` (the `math` ones stay). `require` is the runtime's
/// own, installed later.
pub(crate) const BASE: &[&str] = &[
    "_G",
    "_PVERSION",
    "_VERSION",
    "assert",
    "compareversions",
    "coroutine",
    "error",
    "getmetatable",
    "ipairs",
    "math",
    "next",
    "os",
    "pairs",
    "pcall",
    "print",
    "range",
    "rawequal",
    "rawget",
    "rawlen",
    "rawset",
    "select",
    "setmetatable",
    "string",
    "table",
    "tonumber",
    "tostring",
    "type",
    "utf8",
    "utonumber",
    "utostring",
    "warn",
    "xpcall",
];

/// `string`: Lua's but `dump`, and Pluto's additions. `lower`, `upper`, the `strip` family,
/// `truncate`, `replace` and `formatint` are ROME VI's own (`strings.rs`); in a player's game
/// `find`, `match`, `gmatch`, `gsub` and `rfind` are the metered ones (`pattern.rs`).
pub(crate) const STRING: &[&str] = &[
    "byte",
    "casefold",
    "char",
    "contains",
    "endswith",
    "find",
    "format",
    "formatint",
    "fromhex",
    "gmatch",
    "gsub",
    "isalnum",
    "isalpha",
    "isascii",
    "islower",
    "isupper",
    "iswhitespace",
    "len",
    "levenshtein",
    "lower",
    "lstrip",
    "match",
    "pack",
    "packsize",
    "partition",
    "rep",
    "replace",
    "reverse",
    "rfind",
    "rstrip",
    "span",
    "split",
    "startswith",
    "strip",
    "sub",
    "tohex",
    "truncate",
    "uformat",
    "unpack",
    "upper",
];

/// `table`: Lua's and all of Pluto's additions (they allocate through the state's allocator;
/// the callbacks they call are metered code).
pub(crate) const TABLE: &[&str] = &[
    "back",
    "checkall",
    "chunk",
    "clear",
    "clone",
    "concat",
    "contains",
    "countvalues",
    "create",
    "dedup",
    "deduped",
    "deduplicate",
    "deduplicated",
    "filter",
    "filtered",
    "find",
    "findindex",
    "findkey",
    "foreach",
    "getn",
    "insert",
    "invert",
    "isarray",
    "keys",
    "map",
    "mapped",
    "max",
    "min",
    "modget",
    "modset",
    "move",
    "pack",
    "reduce",
    "remove",
    "reorder",
    "reordered",
    "reverse",
    "reversed",
    "size",
    "slice",
    "sort",
    "sorted",
    "unpack",
    "values",
];

/// `math`: Lua's and all of Pluto's additions.
pub(crate) const MATH: &[&str] = &[
    "abs",
    "acos",
    "asin",
    "atan",
    "atan2",
    "cbrt",
    "ceil",
    "clz",
    "cos",
    "ctz",
    "deg",
    "exp",
    "floor",
    "fmod",
    "frexp",
    "huge",
    "hypot",
    "inf",
    "isnan",
    "ldexp",
    "log",
    "max",
    "maxinteger",
    "min",
    "mininteger",
    "modf",
    "pi",
    "popcnt",
    "rad",
    "rand",
    "random",
    "randomseed",
    "round",
    "sdiv",
    "sin",
    "smod",
    "sqrt",
    "tan",
    "tointeger",
    "trunc",
    "type",
    "udiv",
    "ult",
    "umod",
];

/// `utf8`: Lua's and Pluto's additions.
pub(crate) const UTF8: &[&str] = &[
    "char",
    "charpattern",
    "codepoint",
    "codes",
    "from16",
    "len",
    "offset",
    "to16",
];

/// `coroutine`: Lua's and `xresume` (the instruction limit passes through it as through
/// `resume`). Not `sleep`, which spins on the wall clock: threads wait with `Thread.Wait`.
pub(crate) const COROUTINE: &[&str] = &[
    "close",
    "create",
    "isyieldable",
    "resume",
    "running",
    "status",
    "wrap",
    "xresume",
    "yield",
];

/// `os` on the server: the clock and Pluto's five clocks, nothing that reaches the machine
/// (never `sleep`, `exit`, `getenv`, `setlocale`, `tmpname`, `dnsresolve`, `execute`,
/// `remove`, `rename`, `platform`, `arch`). A player's game has no `os` at all.
pub(crate) const OS: &[&str] = &[
    "clock",
    "date",
    "difftime",
    "micros",
    "millis",
    "nanos",
    "seconds",
    "time",
    "unixseconds",
];

/// Each library table and the names it keeps.
pub(crate) const LIBRARIES: &[(&str, &[&str])] = &[
    ("string", STRING),
    ("table", TABLE),
    ("math", MATH),
    ("utf8", UTF8),
    ("coroutine", COROUTINE),
    ("os", OS),
];

/// Delete every key of `table` that `names` does not hold; a name `names` holds that the
/// table lacks stays absent.
pub(crate) fn keep_only(table: &Table, names: &[&str]) -> mlua::Result<()> {
    let mut gone = Vec::new();
    for pair in table.pairs::<Value, Value>() {
        let (key, _) = pair?;
        let kept = match &key {
            Value::String(name) => name.to_str().is_ok_and(|name| names.contains(&&*name)),
            _ => false,
        };
        if !kept {
            gone.push(key);
        }
    }
    for key in gone {
        table.raw_set(key, Value::Nil)?;
    }
    Ok(())
}

/// The globals and every library's members of `globals`, one `name` or `library.name` a line,
/// sorted: what the pin compares.
pub(crate) fn listing(globals: &Table) -> mlua::Result<Vec<String>> {
    let mut lines = Vec::new();
    for pair in globals.pairs::<Value, Value>() {
        let (key, value) = pair?;
        let Value::String(name) = key else { continue };
        let name = name.to_str()?.to_owned();
        if let Value::Table(members) = value
            && name != "_G"
        {
            for member in members.pairs::<Value, Value>() {
                if let (Value::String(member), _) = member? {
                    lines.push(format!("{name}.{}", member.to_str()?));
                }
            }
        }
        lines.push(name);
    }
    lines.sort();
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_list_is_sorted_without_repeats() {
        for (name, list) in [("base", BASE)].iter().chain(LIBRARIES.iter()) {
            assert!(
                list.windows(2).all(|pair| pair[0] < pair[1]),
                "{name} is not sorted"
            );
        }
    }
}
