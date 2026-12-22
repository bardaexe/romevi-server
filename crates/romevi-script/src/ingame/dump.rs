// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a compiled function is made of, read from its binary chunk (`lua_dump`, `ldump.cpp` of
//! Pluto 0.14.0, whose chunks are Lua 5.5's): its code, constants, upvalues and their names, and
//! the functions inside it.
//!
//! The server reads it to check an in-game function: which locals of the server script it
//! captures (its upvalues), which globals it reads and writes, and that the text taken from the
//! script compiles to the same code. Nothing here runs a chunk.

/// One function prototype.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Proto {
    pub line_defined: usize,
    pub last_line_defined: usize,
    pub params: u8,
    /// The function's flags (it takes `...`, and how).
    pub flag: u8,
    pub stack: u8,
    pub code: Vec<u32>,
    pub constants: Vec<Constant>,
    /// `(instack, index, kind)` each.
    pub upvalues: Vec<(u8, u8, u8)>,
    pub protos: Vec<Proto>,
    /// The upvalues' names (empty in a stripped chunk).
    pub upvalue_names: Vec<Option<String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Constant {
    Nil,
    Boolean(bool),
    Integer(i64),
    Number(u64),
    Text(Vec<u8>),
}

const SIGNATURE: &[u8] = b"\x1bLua";
/// The version byte after the signature: Lua 5.5, which Pluto 0.14 is built on.
const LUAC_VERSION: u8 = 0x55;
/// The format byte of a chunk any Lua 5.5 could run.
const LUAC_FORMAT: u8 = 0;
/// The bits a chunk with Pluto's own instructions has set in its format byte; the others are
/// the oldest version of Pluto that runs it.
const PLUTO_FORMAT: u8 = b'P';
/// Bytes a changed line ending or a cut eighth bit would show in.
const LUAC_DATA: &[u8] = b"\x19\x93\r\n\x1a\n";
/// The header's checks: an `int`, an instruction, an integer and a float, each after a byte
/// with its size.
const NUMBER_CHECKS: [usize; 4] = [
    INT_BYTES,
    INSTRUCTION_BYTES,
    size_of::<i64>(),
    size_of::<f64>(),
];
/// Opcodes this reader looks at (lopcodes.h).
const OP_GETTABUP: u32 = 11;
const OP_SETTABUP: u32 = 15;
const OP_ERRNNIL: u32 = 82;
/// Where an instruction's fields sit (lopcodes.h): the opcode's 7 bits at the bottom, then A
/// at bit 7, B at 16 and C at 24, 8 bits each; Bx is everything from bit 15 up.
const OPCODE_MASK: u32 = 0x7F;
const POS_A: u32 = 7;
const POS_BX: u32 = 15;
const POS_B: u32 = 16;
const POS_C: u32 = 24;
const ARGUMENT_MASK: u32 = 0xFF;
/// `dumpVarint`'s bytes: seven bits of value each, most significant first; the top bit is set
/// on every byte but the last.
const VARINT_BITS: u32 = 7;
const VARINT_VALUE_MASK: u8 = 0x7F;
const VARINT_MORE: u8 = 0x80;
/// The bytes of an instruction, and of an `int`: both are aligned to their size in the chunk.
const INSTRUCTION_BYTES: usize = 4;
const INT_BYTES: usize = 4;
/// The `int`s of one entry of the absolute line information.
const ABSOLUTE_LINE_INTS: usize = 2;
/// The tags of a constant (lobject.h's variants): nil, false, true, integer, float, short and
/// long string.
const LUA_VNIL: u8 = 0x00;
const LUA_VFALSE: u8 = 0x01;
const LUA_VTRUE: u8 = 0x11;
const LUA_VNUMINT: u8 = 0x03;
const LUA_VNUMFLT: u8 = 0x13;
const LUA_VSHRSTR: u8 = 0x04;
const LUA_VLNGSTR: u8 = 0x14;

/// How the names of the locals start that Pluto adds before a chunk's first line for its own
/// operators (`Pluto_operator_new`, lparser.cpp).
const PRELUDE: &str = "Pluto_operator_";

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// The strings read so far: a later one that is the same names it by its place.
    strings: Vec<Vec<u8>>,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, String> {
        let byte = *self.bytes.get(self.at).ok_or("the chunk ends early")?;
        self.at += 1;
        Ok(byte)
    }

    fn block(&mut self, length: usize) -> Result<&[u8], String> {
        let end = self
            .at
            .checked_add(length)
            .ok_or("the chunk is malformed")?;
        let block = self.bytes.get(self.at..end).ok_or("the chunk ends early")?;
        self.at = end;
        Ok(block)
    }

    /// The signature, the version and the number formats: what this reader was written for.
    fn header(&mut self) -> Result<(), String> {
        const OTHER: &str = "not a chunk of this Pluto";
        if self.block(SIGNATURE.len())? != SIGNATURE || self.byte()? != LUAC_VERSION {
            return Err(OTHER.into());
        }
        let format = self.byte()?;
        if format != LUAC_FORMAT && format & PLUTO_FORMAT != PLUTO_FORMAT {
            return Err(OTHER.into());
        }
        if self.block(LUAC_DATA.len())? != LUAC_DATA {
            return Err(OTHER.into());
        }
        for size in NUMBER_CHECKS {
            if usize::from(self.byte()?) != size {
                return Err(OTHER.into());
            }
            self.block(size)?;
        }
        Ok(())
    }

    /// Skip the zeros before a block that is aligned to `size` bytes from the chunk's start.
    fn align(&mut self, size: usize) -> Result<(), String> {
        let past = self.at % size;
        if past != 0 {
            self.block(size - past)?;
        }
        Ok(())
    }

    /// `dumpVarint`.
    fn varint(&mut self) -> Result<u64, String> {
        let mut value = 0u64;
        loop {
            let byte = self.byte()?;
            if value.leading_zeros() < VARINT_BITS {
                return Err("the chunk is malformed".into());
            }
            value = (value << VARINT_BITS) | u64::from(byte & VARINT_VALUE_MASK);
            if byte & VARINT_MORE == 0 {
                return Ok(value);
            }
        }
    }

    fn size(&mut self) -> Result<usize, String> {
        usize::try_from(self.varint()?).map_err(|_| "the chunk is malformed".to_owned())
    }

    /// `dumpInteger`: 0, -1, 1, -2, ... as 0, 1, 2, 3, ...
    fn integer(&mut self) -> Result<i64, String> {
        let coded = self.varint()?;
        let half = (coded >> 1) as i64;
        Ok(if coded & 1 == 0 { half } else { !half })
    }

    /// `dumpString`: a new string (its size and one, its bytes and a zero), or size 0 and the
    /// place of one read before (0: no string).
    fn string(&mut self) -> Result<Option<Vec<u8>>, String> {
        let size = self.size()?;
        if size == 0 {
            return match self.size()? {
                0 => Ok(None),
                place => match self.strings.get(place - 1) {
                    Some(text) => Ok(Some(text.clone())),
                    None => Err("the chunk is malformed".into()),
                },
            };
        }
        let text = self.block(size)?[..size - 1].to_vec();
        self.strings.push(text.clone());
        Ok(Some(text))
    }

    fn u64(&mut self) -> Result<u64, String> {
        let bytes: [u8; 8] = self
            .block(size_of::<u64>())?
            .try_into()
            .map_err(|_| "the chunk ends early")?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn proto(&mut self) -> Result<Proto, String> {
        let line_defined = self.size()?;
        let last_line_defined = self.size()?;
        let (params, flag, stack) = (self.byte()?, self.byte()?, self.byte()?);
        let code = self.code()?;
        let constants = self.constants()?;
        let mut upvalues = Vec::new();
        for _ in 0..self.size()? {
            upvalues.push((self.byte()?, self.byte()?, self.byte()?));
        }
        let mut protos = Vec::new();
        for _ in 0..self.size()? {
            protos.push(self.proto()?);
        }
        let _source = self.string()?;
        let upvalue_names = self.debug()?;
        Ok(Proto {
            line_defined,
            last_line_defined,
            params,
            flag,
            stack,
            code,
            constants,
            upvalues,
            protos,
            upvalue_names,
        })
    }

    fn code(&mut self) -> Result<Vec<u32>, String> {
        let count = self.size()?;
        self.align(INSTRUCTION_BYTES)?;
        let bytes = count
            .checked_mul(INSTRUCTION_BYTES)
            .ok_or("the chunk is malformed")?;
        Ok(self
            .block(bytes)?
            .as_chunks::<INSTRUCTION_BYTES>()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect())
    }

    fn constants(&mut self) -> Result<Vec<Constant>, String> {
        let mut constants = Vec::new();
        for _ in 0..self.size()? {
            constants.push(match self.byte()? {
                LUA_VNIL => Constant::Nil,
                LUA_VFALSE => Constant::Boolean(false),
                LUA_VTRUE => Constant::Boolean(true),
                LUA_VNUMINT => Constant::Integer(self.integer()?),
                LUA_VNUMFLT => Constant::Number(self.u64()?),
                LUA_VSHRSTR | LUA_VLNGSTR => Constant::Text(self.string()?.unwrap_or_default()),
                other => return Err(format!("a constant of unknown kind {other}")),
            });
        }
        Ok(constants)
    }

    /// The debug information: lines, absolute lines and local variables, all skipped, then the
    /// upvalues' names.
    fn debug(&mut self) -> Result<Vec<Option<String>>, String> {
        let lines = self.size()?;
        self.block(lines)?;
        let absolute = self.size()?;
        if absolute > 0 {
            self.align(INT_BYTES)?;
            let bytes = absolute
                .checked_mul(ABSOLUTE_LINE_INTS * INT_BYTES)
                .ok_or("the chunk is malformed")?;
            self.block(bytes)?;
        }
        for _ in 0..self.size()? {
            self.string()?;
            self.size()?;
            self.size()?;
        }
        let mut names = Vec::new();
        for _ in 0..self.size()? {
            names.push(
                self.string()?
                    .map(|name| String::from_utf8_lossy(&name).into_owned()),
            );
        }
        Ok(names)
    }
}

/// Read a chunk `Function::dump` wrote.
pub(crate) fn parse(bytes: &[u8]) -> Result<Proto, String> {
    let mut reader = Reader {
        bytes,
        at: 0,
        strings: Vec::new(),
    };
    reader.header()?;
    // How many upvalues the function has: its own list says it again.
    reader.byte()?;
    reader.proto()
}

/// The names a function reads and writes as globals, its nested functions' included.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Globals {
    pub reads: std::collections::BTreeMap<String, usize>,
    pub writes: std::collections::BTreeSet<String>,
}

impl Proto {
    /// The names of the upvalues other than `_ENV`: locals of the code around it. Not the helpers
    /// Pluto puts before a chunk that uses `new`, `extends` and the like: a game's has them too.
    pub fn captured(&self) -> Vec<String> {
        self.upvalue_names
            .iter()
            .flatten()
            .filter(|name| *name != "_ENV" && !name.starts_with(PRELUDE))
            .cloned()
            .collect()
    }

    /// The globals the function uses: `GETTABUP`/`SETTABUP` on an upvalue named `_ENV`, and the
    /// ones it declares with a value (`global name = ...`, checked by `ERRNNIL`). Reads come with the first line they are on, as far as the chunk says (its first line else).
    pub fn globals(&self) -> Globals {
        let mut globals = Globals::default();
        self.collect(&mut globals);
        globals
    }

    fn collect(&self, globals: &mut Globals) {
        let env = |index: u32| {
            self.upvalue_names
                .get(index as usize)
                .is_some_and(|name| name.as_deref() == Some("_ENV"))
        };
        let name = |index: u32| match self.constants.get(index as usize) {
            Some(Constant::Text(text)) => Some(String::from_utf8_lossy(text).into_owned()),
            _ => None,
        };
        for word in &self.code {
            let op = word & OPCODE_MASK;
            let (a, b, c) = (
                (word >> POS_A) & ARGUMENT_MASK,
                (word >> POS_B) & ARGUMENT_MASK,
                (word >> POS_C) & ARGUMENT_MASK,
            );
            if op == OP_GETTABUP
                && env(b)
                && let Some(name) = name(c)
            {
                globals.reads.entry(name).or_insert(self.line_defined);
            } else if op == OP_SETTABUP
                && env(a)
                && let Some(name) = name(b)
            {
                globals.writes.insert(name);
            } else if op == OP_ERRNNIL
                && let Some(at) = (word >> POS_BX).checked_sub(1)
                && let Some(name) = name(at)
            {
                globals.writes.insert(name);
            }
        }
        for proto in &self.protos {
            proto.collect(globals);
        }
    }

    /// Whether `other` is the same code: the same instructions, constants and functions inside,
    /// on the same lines. Where its upvalues come from is not compared: that depends on the code
    /// around it.
    pub fn same_code(&self, other: &Proto) -> bool {
        self.last_line_defined == other.last_line_defined && self.same_body(other, true)
    }

    /// [`Proto::same_code`] for a lambda (`|a| -> a + 1`): the last line Pluto gives one is that
    /// of the word after it, which its text alone does not have.
    pub fn same_lambda(&self, other: &Proto) -> bool {
        self.same_body(other, false)
    }

    fn same_body(&self, other: &Proto, last_lines: bool) -> bool {
        self.line_defined == other.line_defined
            && self.params == other.params
            && self.flag == other.flag
            && self.stack == other.stack
            && self.code == other.code
            && self.constants == other.constants
            && self.upvalues.len() == other.upvalues.len()
            && self.protos.len() == other.protos.len()
            && self.protos.iter().zip(&other.protos).all(|(a, b)| {
                a.upvalues == b.upvalues
                    && (!last_lines || a.last_line_defined == b.last_line_defined)
                    && a.same_body(b, last_lines)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upvalues_globals_and_nested_functions_are_read() {
        let lua = crate::Sandbox::scratch(false).unwrap().lua;
        let function: mlua::Function = lua
            .load(
                r#"
                local count, name = 1, "x"
                return function(a, b, ...)
                    local inner = function() return count + Helper(a) end
                    Shared = name
                    print(string.format("%d", 3.5), 2^53, true, nil)
                    return inner
                end
                "#,
            )
            .eval()
            .unwrap();
        let proto = parse(&function.dump(false)).unwrap();
        assert_eq!(proto.params, 2);
        assert_ne!(proto.flag, 0, "it takes `...`");
        assert_eq!(proto.line_defined, 3);
        assert_eq!(proto.protos.len(), 1);
        let mut captured = proto.captured();
        captured.sort();
        assert_eq!(captured, ["count", "name"]);
        let globals = proto.globals();
        assert_eq!(
            globals.reads.keys().collect::<Vec<_>>(),
            ["Helper", "print", "string"]
        );
        assert_eq!(globals.writes.iter().collect::<Vec<_>>(), ["Shared"]);
        // The same text compiled on its own is the same code; a stripped chunk reads too.
        let again: mlua::Function = lua
            .load("\n\nreturn function(a, b, ...)\n local inner = function() return count + Helper(a) end\n Shared = name\n print(string.format(\"%d\", 3.5), 2^53, true, nil)\n return inner\n end")
            .eval()
            .unwrap();
        let stripped = parse(&again.dump(true)).unwrap();
        assert!(stripped.upvalue_names.is_empty());
        assert!(
            !proto.same_code(&stripped),
            "count and name are globals there"
        );
        assert!(parse(b"not a chunk").is_err());
        assert!(parse(&function.dump(false)[..40]).is_err());
    }
    #[test]
    fn the_header_and_every_kind_of_constant_read() {
        let lua = crate::Sandbox::scratch(false).unwrap().lua;
        let compile = |text: &str| lua.load(text).into_function().unwrap().dump(false);
        let bytes = compile("return 'twice', 'twice', 1 << 40, -(1 << 40) - 1, 0.1, 'a\\0b'");
        assert_eq!(&bytes[..6], b"\x1bLua\x55\x00");
        assert_eq!(&bytes[6..12], b"\x19\x93\r\n\x1a\n");
        let constants = parse(&bytes).unwrap().constants;
        for expected in [
            Constant::Text(b"twice".to_vec()),
            Constant::Text(b"a\0b".to_vec()),
            Constant::Integer(1 << 40),
            Constant::Integer(-(1 << 40) - 1),
            Constant::Number(0.1f64.to_bits()),
        ] {
            assert!(
                constants.contains(&expected),
                "{expected:?} in {constants:?}"
            );
        }
        // Pluto's own instruction (`in`) gives the chunk Pluto's format byte.
        let bytes = compile("local text = ... return 'a' in text");
        assert_eq!(bytes[5] & PLUTO_FORMAT, PLUTO_FORMAT);
        parse(&bytes).unwrap();
        // A string used twice in a dump is written once: the second function names it.
        let nested = "Shared = 'text' return function() return Shared, 'text' end";
        let nested = parse(&compile(nested)).unwrap();
        assert!(nested.globals().reads.contains_key("Shared"));
        assert!(
            nested.protos[0]
                .constants
                .contains(&Constant::Text(b"text".to_vec()))
        );
        // Many lines: the absolute line information is there and is skipped.
        let long = parse(&compile(&"Total = (Total or 0) + 1\n".repeat(400))).unwrap();
        assert!(long.globals().writes.contains("Total"));
    }

    #[test]
    fn a_declared_global_is_a_write() {
        let lua = crate::Sandbox::scratch(false).unwrap().lua;
        let function = lua.load("global Count = 3").into_function().unwrap();
        let globals = parse(&function.dump(false)).unwrap().globals();
        assert!(globals.writes.contains("Count"), "{globals:?}");
    }
}
