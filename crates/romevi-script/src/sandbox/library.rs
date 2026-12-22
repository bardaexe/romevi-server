// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The library additions of Pluto 0.14.0 that a script could end the process or hold it with, as
//! ROME VI's own, with Pluto's arguments and results. Each was found by reading Pluto's sources:
//!
//! - `table.keys`, `values` and `invert` do not check that they were given a table and read any
//!   other value as one;
//! - `table.clone` calls itself on the C stack as deep as its argument says, and `table.slice`
//!   steps through every index from a start however far below 1, both inside one C call;
//! - `table.modget` and `modset` on an empty table, and `math.sdiv`, `smod`, `udiv` and `umod`
//!   with 0, divide by zero in C;
//! - `utonumber`, `utostring` and `string.uformat` change the locale of the whole process, which
//!   other threads read. The process is in the "C" locale already, where they are `tonumber`,
//!   `tostring` and `string.format`;
//! - `compareversions` and `string.fromhex` work in C++ memory outside the state's limit, and
//!   leave it behind when they raise (`strings.rs` says why);
//! - `string.contains`, `split` and `partition` compare a long separator again at every place,
//!   inside one C call: hours for two texts of a few MiB. Here they search in linear time, and
//!   what they go through is charged to the instruction budget.
//!
//! Others keep Pluto's own function, and only what they go through is counted
//! (`romevi_pluto::count_loops`): `table.insert`, `remove`, `move`, `concat`, `unpack`, `sort`,
//! `sorted`, `create`, `string.rep`, `string.levenshtein` and `range` loop as far as an argument
//! or a table's `__len` says, inside one C call.
//!
//! `setmetatable` leaves a `__gc` out (there too): Lua calls one with the instruction hook off, so
//! it could run for ever.
//!
//! They are written in the scripts' own language: the instruction hook counts every step, the
//! memory is the state's, and an error is one `pcall` sees.
use super::pattern::{self, Meter};
use mlua::Lua;
use std::sync::{Arc, atomic::AtomicUsize};

const SOURCE: &str = r#"
local search = ...
local string, table, math = string, table, math
local type, error, next, tostring, tonumber = type, error, next, tostring, tonumber
local rfind, sub, char, gsub, gmatch, match =
    string.rfind, string.sub, string.char, string.gsub, string.gmatch, string.match
local tointeger, fmod, ult = math.tointeger, math.fmod, math.ult

-- An error at the line of the script: `bad` is called by a check that the library function calls.
local function bad(index, name, why)
    error("bad argument #" .. index .. " to '" .. name .. "' (" .. why .. ")", 4)
end
local function kind(value) return value == nil and 'no value' or type(value) end
local function aTable(value, index, name)
    if type(value) ~= 'table' then bad(index, name, 'table expected, got ' .. kind(value)) end
    return value
end
local function text(value, index, name)
    if type(value) == 'number' then return tostring(value) end
    if type(value) ~= 'string' then bad(index, name, 'string expected, got ' .. kind(value)) end
    return value
end
local function integer(value, index, name, default)
    if value == nil and default ~= nil then return default end
    local number = value
    if type(value) == 'string' then number = tonumber(value) end
    if type(number) ~= 'number' then bad(index, name, 'number expected, got ' .. kind(value)) end
    return tointeger(number) or bad(index, name, 'number has no integer representation')
end

function table.keys(t)
    aTable(t, 1, 'keys')
    local out, count = {}, 0
    for key in next, t do count = count + 1 out[count] = key end
    return out
end
function table.values(t)
    aTable(t, 1, 'values')
    local out, count = {}, 0
    for _, value in next, t do count = count + 1 out[count] = value end
    return out
end
function table.invert(t)
    aTable(t, 1, 'invert')
    local out = {}
    for key, value in next, t do out[value] = key end
    return out
end

local function clone(t, depth)
    local out = {}
    for key, value in next, t do
        if depth > 1 and type(value) == 'table' then value = clone(value, depth - 1) end
        out[key] = value
    end
    return out
end
local function atLeastOne(depth)
    if depth < 1 then bad(2, 'clone', 'depth must be at least 1') end
end
function table.clone(t, depth)
    aTable(t, 1, 'clone')
    depth = integer(depth, 2, 'clone', 100)
    atLeastOne(depth)
    local out = clone(t, depth)
    return out
end

function table.slice(t, first, last)
    aTable(t, 1, 'slice')
    local length = #t
    first, last = integer(first, 2, 'slice'), integer(last, 3, 'slice', length)
    if first < 0 then first = length + first + 1 end
    if last < 0 then last = length + last + 1 elseif last > length then last = length end
    local out, count = {}, 0
    for index = first, last do
        local value = t[index]
        if value ~= nil then count = count + 1 out[count] = value end
    end
    return out
end

-- `index` around the end of `t`, with C's remainder as Pluto has it.
local function around(t, index, name)
    local length = #t
    if length == 0 then bad(1, name, 'the table is empty') end
    return fmod(index - 1, length) + 1
end
function table.modget(t, index)
    aTable(t, 1, 'modget')
    index = integer(index, 2, 'modget')
    index = around(t, index, 'modget')
    return t[index]
end
function table.modset(t, index, value)
    aTable(t, 1, 'modset')
    index = integer(index, 2, 'modset')
    index = around(t, index, 'modset')
    t[index] = value
end

local function notZero(divisor, name)
    if divisor == 0 then bad(2, name, 'zero') end
end
local function unsigned(a, b)
    if b < 0 then
        if ult(a, b) then return 0, a end
        return 1, a - b
    end
    if a >= 0 then return a // b, a % b end
    local quotient = ((a >> 1) // b) << 1
    local rest = a - quotient * b
    if not ult(rest, b) then return quotient + 1, rest - b end
    return quotient, rest
end
function math.sdiv(a, b)
    a, b = integer(a, 1, 'sdiv'), integer(b, 2, 'sdiv')
    notZero(b, 'sdiv')
    local quotient = a // b
    if quotient < 0 and quotient * b ~= a then quotient = quotient + 1 end
    return quotient
end
function math.smod(a, b)
    a, b = integer(a, 1, 'smod'), integer(b, 2, 'smod')
    notZero(b, 'smod')
    local rest = fmod(a, b)
    return rest
end
function math.udiv(a, b)
    a, b = integer(a, 1, 'udiv'), integer(b, 2, 'udiv')
    notZero(b, 'udiv')
    local quotient = unsigned(a, b)
    return quotient
end
function math.umod(a, b)
    a, b = integer(a, 1, 'umod'), integer(b, 2, 'umod')
    notZero(b, 'umod')
    local _, rest = unsigned(a, b)
    return rest
end

_G.utonumber, _G.utostring, string.uformat = tonumber, tostring, string.format

function string.contains(s, wanted)
    s, wanted = text(s, 1, 'contains'), text(wanted, 2, 'contains')
    return search(s, wanted, 1) ~= nil
end
function string.partition(s, separator, fromRight)
    s, separator = text(s, 1, 'partition'), text(separator, 2, 'partition')
    local first, last
    if fromRight and separator == '' then return s, '' end
    if fromRight then
        first, last = rfind(s, separator, #s + 1, true)
    else
        first, last = search(s, separator, 1)
    end
    if not first then return nil, nil end
    return sub(s, 1, first - 1), sub(s, last + 1)
end
function string.split(s, separator, limit)
    s, separator = text(s, 1, 'split'), text(separator, 2, 'split')
    limit = integer(limit, 3, 'split', math.maxinteger)
    local out, count = {}, 0
    if separator == '' then
        for index = 1, #s do
            if count >= limit - 1 then break end
            count = count + 1
            out[count] = sub(s, index, index)
        end
        return out
    end
    local from = 1
    while count < limit - 1 do
        local first, last = search(s, separator, from)
        if not first then break end
        count = count + 1
        out[count] = sub(s, from, first - 1)
        from = last + 1
    end
    out[count + 1] = sub(s, from)
    return out
end

local function byte(pair) return char(tonumber(pair, 16)) end
function string.fromhex(s)
    s = gsub(text(s, 1, 'fromhex'), '%X', '')
    -- An odd digit at the end makes no byte.
    if #s % 2 == 1 then s = sub(s, 1, -2) end
    local out = gsub(s, '%x%x', byte)
    return out
end

local function parts(version)
    local out, count = {}, 0
    for part in gmatch(gsub(version, '%-', '.') .. '.', '([^.]*)%.') do
        count = count + 1
        out[count] = match(part, '^%d+$') and tointeger(tonumber(part)) or -1
    end
    return out, count
end
function _G.compareversions(a, b)
    a, b = text(a, 1, 'compareversions'), text(b, 2, 'compareversions')
    local left, lefts = parts(a)
    local right, rights = parts(b)
    for index = 1, lefts > rights and lefts or rights do
        local x, y = left[index] or 0, right[index] or 0
        if x ~= y then return x < y and -1 or 1 end
    end
    return 0
end

-- The functions for a table with a `__len` of its own, which is asked once. Called by the counted
-- function the script called, so the script's line is 4 up from `error`.
local concat, sort, unpack, select = table.concat, table.sort, table.unpack, select
local function fail(message) error(message, 4) end
local function whole(value) return tointeger(type(value) == 'string' and tonumber(value) or value) end
local own = {}

local function lengthOf(t)
    local length = #t
    if math.type(length) ~= 'integer' then error('object length is not an integer', 4) end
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
    return t
end
function own.sorted(t, before)
    local out = {}
    for key, value in next, t do out[key] = value end
    sort(out, before)
    return out
end
return own
"#;

/// Put them in the place of Pluto's. The string functions they use must be the state's final
/// ones already (`pattern.rs`, `strings.rs`).
pub(crate) fn install(lua: &Lua, budget: &Arc<AtomicUsize>) -> mlua::Result<()> {
    let spent = Arc::clone(budget);
    let budget = Arc::clone(budget);
    // Where `wanted` first is in `text` from the place `from`: its first and last place.
    let search = lua.create_function(
        move |_, (text, wanted, from): (mlua::String, mlua::String, usize)| {
            let (text, wanted) = (text.as_bytes(), wanted.as_bytes());
            let before = from.saturating_sub(1).min(text.len());
            let mut meter = Meter::new(Arc::clone(&budget));
            let found = pattern::search(&mut meter, &text[before..], &wanted)
                .map_err(mlua::Error::runtime)?;
            Ok(match found.map(|at| before + at) {
                Some(at) => (Some(at + 1), Some(at + wanted.len())),
                None => (None, None),
            })
        },
    )?;
    let charge = lua.create_function(move |_, instructions: usize| {
        let mut meter = Meter::new(Arc::clone(&spent));
        meter.spend(instructions).map_err(mlua::Error::runtime)
    })?;
    // Named as the API's own code, which errors and tracebacks leave out.
    let source = lua.load(SOURCE).set_name("=api/library");
    let with_own_length: mlua::Table = source.call(search)?;
    romevi_pluto::count_loops(lua, charge, with_own_length)
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
