// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Library functions that do much inside one call, counted against the instruction limit
//! (`romevi-script-loops`): `table.insert`, `remove`, `move`, `concat`, `unpack` and `sort`,
//! `string.rep`, and `string.find` for plain text. Ordinary use costs what it always did, and
//! results and errors are Lua's.
use super::pattern::Meter;
use mlua::Lua;
use std::sync::{Arc, atomic::AtomicUsize};

/// The functions for a table with a `__len` of its own, in the scripts' language, so that the
/// instruction hook counts every step.
const OWN: &str = r#"
local tointeger, mathtype = math.tointeger, math.type
local type, error, tonumber = type, error, tonumber
-- The functions for a table with a `__len` of its own, which is asked once. Called by the counted
-- function the script called, so the script's line is 4 up from `error`.
local concat, sort, unpack, select = table.concat, table.sort, table.unpack, select
local function fail(message) error(message, 4) end
local function whole(value) return tointeger(type(value) == 'string' and tonumber(value) or value) end
local own = {}

local function lengthOf(t)
    local length = #t
    if mathtype(length) ~= 'integer' then error('object length is not an integer', 4) end
    return length
end
function own.insert(t, ...)
    local count, free = select('#', ...), lengthOf(t) + 1
    if count == 1 then t[free] = (...) return end
    if count ~= 2 then fail("wrong number of arguments to 'insert'") end
    local at, value = ...
    at = whole(at)
    if not at then fail("bad argument #2 to 'insert' (number expected, got " .. type((...)) .. ')') end
    if at < 1 or at > free then fail("bad argument #2 to 'insert' (position out of bounds)") end
    for i = free, at + 1, -1 do t[i] = t[i - 1] end
    t[at] = value
end
function own.remove(t, at)
    local length = lengthOf(t)
    local from = at == nil and length or whole(at)
    if not from then fail("bad argument #2 to 'remove' (number expected, got " .. type(at) .. ')') end
    if from ~= length and (from < 1 or from > length + 1) then
        fail("bad argument #2 to 'remove' (position out of bounds)")
    end
    local value = t[from]
    for i = from, length - 1 do t[i] = t[i + 1] end
    t[from < length and length or from] = nil
    return value
end
function own.concat(t, separator, first, last)
    local length = lengthOf(t)
    first, last = first == nil and 1 or whole(first), last == nil and length or whole(last)
    if not first or not last then fail("bad argument to 'concat' (number expected)") end
    local parts, count = {}, 0
    for i = first, last do
        local value = t[i]
        if type(value) ~= 'string' and type(value) ~= 'number' then
            fail('invalid value (' .. type(value) .. ') at index ' .. i .. " in table for 'concat'")
        end
        count = count + 1
        parts[count] = value
    end
    local out = concat(parts, separator, 1, count)
    return out
end
function own.unpack(t, first, last)
    local length = lengthOf(t)
    first, last = first == nil and 1 or whole(first), last == nil and length or whole(last)
    if not first or not last then fail("bad argument to 'unpack' (number expected)") end
    -- More than a stack holds (its size is Lua's own, LUAI_MAXSTACK) fails at once.
    local more = last - first
    if first < last and (more < 0 or more >= 1000000) then fail('too many results to unpack') end
    local parts, count = {}, 0
    for i = first, last do
        count = count + 1
        parts[count] = t[i]
    end
    return unpack(parts, 1, count)
end
function own.sort(t, before)
    local parts, length = {}, lengthOf(t)
    for i = 1, length do parts[i] = t[i] end
    sort(parts, before)
    for i = 1, length do t[i] = parts[i] end
end
return own
"#;

/// Count the loops of `lua`'s library functions against `budget`.
pub(crate) fn install(lua: &Lua, budget: &Arc<AtomicUsize>) -> mlua::Result<()> {
    let budget = Arc::clone(budget);
    let charge = lua.create_function(move |_, instructions: usize| {
        let mut meter = Meter::new(Arc::clone(&budget));
        meter.spend(instructions).map_err(mlua::Error::runtime)
    })?;
    // Named as the API's own code, which errors and tracebacks leave out.
    let own: mlua::Table = lua.load(OWN).set_name("=api/loops").eval()?;
    romevi_script_loops::count_loops(lua, charge, own)
}

#[cfg(test)]
#[path = "loops_tests.rs"]
mod tests;
