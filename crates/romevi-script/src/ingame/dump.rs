// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a compiled Lua 5.4 function is made of, read from its binary chunk (`lua_dump`, ldump.c
//! of Lua 5.4.8): its code, constants, upvalues and their names, and the functions inside it.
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
    pub vararg: u8,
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
const HEADER: usize = 4 + 1 + 1 + 6 + 1 + 1 + 1 + 8 + 8;
/// Opcodes of Lua 5.4 (lopcodes.h) this reader looks at.
const OP_GETTABUP: u32 = 11;
const OP_SETTABUP: u32 = 15;
/// Where an instruction's fields sit (lopcodes.h): the opcode's 7 bits at the bottom, then A
/// at bit 7, B at 16 and C at 24, 8 bits each.
const OPCODE_MASK: u32 = 0x7F;
const POS_A: u32 = 7;
const POS_B: u32 = 16;
const POS_C: u32 = 24;
const ARGUMENT_MASK: u32 = 0xFF;
/// The version byte after the signature: Lua 5.4.
const LUAC_VERSION: u8 = 0x54;
/// Where the version byte sits.
const VERSION_AT: usize = 4;
/// `dumpSize`'s bytes (ldump.c): seven bits of value each, so each byte multiplies what came
/// before by 128; the top bit marks the last byte.
const SIZE_BYTE_BASE: usize = 128;
const SIZE_VALUE_MASK: u8 = 0x7F;
const SIZE_LAST: u8 = 0x80;
/// The bytes of an instruction.
const INSTRUCTION_BYTES: usize = 4;
/// The tags of a constant (lobject.h's variants): nil, false, true, integer, float, short and
/// long string.
const LUA_VNIL: u8 = 0x00;
const LUA_VFALSE: u8 = 0x01;
const LUA_VTRUE: u8 = 0x11;
const LUA_VNUMINT: u8 = 0x03;
const LUA_VNUMFLT: u8 = 0x13;
const LUA_VSHRSTR: u8 = 0x04;
const LUA_VLNGSTR: u8 = 0x14;

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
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

    /// `dumpSize`: seven bits a byte, most significant first, the last byte marked.
    fn size(&mut self) -> Result<usize, String> {
        let mut value = 0usize;
        loop {
            let byte = self.byte()?;
            value = value
                .checked_mul(SIZE_BYTE_BASE)
                .ok_or("the chunk is malformed")?
                .checked_add(usize::from(byte & SIZE_VALUE_MASK))
                .ok_or("the chunk is malformed")?;
            if byte & SIZE_LAST != 0 {
                return Ok(value);
            }
        }
    }

    fn string(&mut self) -> Result<Option<Vec<u8>>, String> {
        match self.size()? {
            0 => Ok(None),
            size => Ok(Some(self.block(size - 1)?.to_vec())),
        }
    }

    fn u64(&mut self) -> Result<u64, String> {
        let bytes: [u8; 8] = self
            .block(size_of::<u64>())?
            .try_into()
            .map_err(|_| "the chunk ends early")?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn proto(&mut self) -> Result<Proto, String> {
        let _source = self.string()?;
        let line_defined = self.size()?;
        let last_line_defined = self.size()?;
        let (params, vararg, stack) = (self.byte()?, self.byte()?, self.byte()?);
        let count = self.size()?;
        let code = self
            .block(
                count
                    .checked_mul(INSTRUCTION_BYTES)
                    .ok_or("the chunk is malformed")?,
            )?
            .as_chunks::<INSTRUCTION_BYTES>()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect();
        let mut constants = Vec::new();
        for _ in 0..self.size()? {
            constants.push(match self.byte()? {
                LUA_VNIL => Constant::Nil,
                LUA_VFALSE => Constant::Boolean(false),
                LUA_VTRUE => Constant::Boolean(true),
                LUA_VNUMINT => Constant::Integer(self.u64()? as i64),
                LUA_VNUMFLT => Constant::Number(self.u64()?),
                LUA_VSHRSTR | LUA_VLNGSTR => Constant::Text(self.string()?.unwrap_or_default()),
                other => return Err(format!("a constant of unknown kind {other}")),
            });
        }
        let mut upvalues = Vec::new();
        for _ in 0..self.size()? {
            upvalues.push((self.byte()?, self.byte()?, self.byte()?));
        }
        let mut protos = Vec::new();
        for _ in 0..self.size()? {
            protos.push(self.proto()?);
        }
        // Debug information: line info, absolute line info, local variables, upvalue names.
        let lines = self.size()?;
        self.block(lines)?;
        for _ in 0..self.size()? {
            self.size()?;
            self.size()?;
        }
        for _ in 0..self.size()? {
            self.string()?;
            self.size()?;
            self.size()?;
        }
        let mut upvalue_names = Vec::new();
        for _ in 0..self.size()? {
            upvalue_names.push(
                self.string()?
                    .map(|name| String::from_utf8_lossy(&name).into_owned()),
            );
        }
        Ok(Proto {
            line_defined,
            last_line_defined,
            params,
            vararg,
            stack,
            code,
            constants,
            upvalues,
            protos,
            upvalue_names,
        })
    }
}

/// Read a chunk `Function::dump` wrote.
pub(crate) fn parse(bytes: &[u8]) -> Result<Proto, String> {
    if bytes.len() < HEADER + 1
        || !bytes.starts_with(SIGNATURE)
        || bytes[VERSION_AT] != LUAC_VERSION
    {
        return Err("not a Lua 5.4 chunk".into());
    }
    let mut reader = Reader {
        bytes,
        at: HEADER + 1,
    };
    reader.proto()
}

/// The names a function reads and writes as globals, its nested functions' included.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Globals {
    pub reads: std::collections::BTreeMap<String, usize>,
    pub writes: std::collections::BTreeSet<String>,
}

impl Proto {
    /// The names of the upvalues other than `_ENV`: locals of the code around it.
    pub fn captured(&self) -> Vec<String> {
        self.upvalue_names
            .iter()
            .flatten()
            .filter(|name| *name != "_ENV")
            .cloned()
            .collect()
    }

    /// The globals the function uses: `GETTABUP`/`SETTABUP` on an upvalue named `_ENV`. Reads
    /// come with the first line they are on, as far as the chunk says (its first line else).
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
        self.line_defined == other.line_defined
            && self.last_line_defined == other.last_line_defined
            && self.params == other.params
            && self.vararg == other.vararg
            && self.stack == other.stack
            && self.code == other.code
            && self.constants == other.constants
            && self.upvalues.len() == other.upvalues.len()
            && self.protos.len() == other.protos.len()
            && self
                .protos
                .iter()
                .zip(&other.protos)
                .all(|(a, b)| a.upvalues == b.upvalues && a.same_code(b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upvalues_globals_and_nested_functions_are_read() {
        let lua = mlua::Lua::new();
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
        assert_eq!((proto.params, proto.vararg), (2, 1));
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
}
