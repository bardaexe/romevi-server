// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How a pointer parameter's buffer is laid out: the table's tenth column (`layout`).
//!
//! The column holds entries separated by `;`, each `parameterName=token,token,...`:
//!
//! | Token | Meaning |
//! |---|---|
//! | `at8` | The buffer's address is 8 past a 16-byte boundary (default: on the boundary). |
//! | `in<hex>` | A resource may fill the first `<hex>` bytes; without it the buffer is zeroed and only read back. |
//! | `ptr<hex>` | The 8 bytes at this offset are a pointer the game follows after a null test: always zero in, zeroed in what goes back. |
//! | `size<hex>` | Offset 0 gets the address of a class block whose word at [`CLASS_SIZE_AT`] is `<hex>`. |
//! | `class<hash>\|<hash>...` | Offset 0 gets the address of a class block whose dword at [`CLASS_HASH_AT`] is the hash the resource gave, one of these. |
//!
//! Script structs are objects of the game's script heap: 8 bytes of header (the class pointer)
//! at offset 0, fields from offset 8, and the object's address 8 past a 16-byte boundary, so the
//! 16-byte fields at 8, 0x18, 0x28... are aligned for the game's `vmovaps` (build 1.0.2.1,
//! `TASK_FOLLOW_NAV_MESH_TO_COORD`'s worker `+0x56DCF50`).

/// The bytes of a class block the call layer makes: room for every field read of it.
pub const CLASS_BYTES: usize = 0x80;
/// The class's instance size without the header, a `u16`: `ATTACH_ENTITY_TO_ENTITY_PHYSICALLY`
/// compares it at `+0x5DAB37A`, `_CONSTRAIN_ENTITY_TO_ENTITY` at `+0x3C35D00`.
pub const CLASS_SIZE_AT: usize = 0x70;
/// The class's name hash, a `u32`: the script areas switch on it at `+0x3C1C5F0`.
pub const CLASS_HASH_AT: usize = 0x18;
/// A script object's header: the class pointer at offset 0.
pub const HEADER_BYTES: usize = 8;
/// Every buffer a native gets: more than any known native reads or fills.
pub const OUT_BYTES: usize = 512;
/// The one placement besides the 16-byte boundary: a script object's address.
pub const SCRIPT_OBJECT_RESIDUE: usize = 8;

/// The class header the call layer makes at offset 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Class {
    /// The instance size the native checks.
    Size(u16),
    /// The name hashes the native takes; the resource names one.
    Hashes(Vec<u32>),
}

/// One pointer parameter's layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// How far past a 16-byte boundary the buffer is: 0 or [`SCRIPT_OBJECT_RESIDUE`].
    pub at: usize,
    /// How many leading bytes a resource may fill (0: none).
    pub fill: usize,
    /// Offsets of the 8-byte pointer fields, kept zero.
    pub pointers: Vec<usize>,
    pub class: Option<Class>,
}

impl Layout {
    /// The 8-byte ranges that are never a resource's: the pointer fields, and the header when
    /// the call layer makes a class block there.
    pub fn zeroed(&self) -> impl Iterator<Item = usize> + '_ {
        self.class
            .is_some()
            .then_some(0)
            .into_iter()
            .chain(self.pointers.iter().copied())
    }

    /// Whether byte `at` may be non-zero in what a resource gives.
    pub fn fillable(&self, at: usize) -> bool {
        at < self.fill
            && !self
                .zeroed()
                .any(|field| (field..field + size_of::<u64>()).contains(&at))
    }
}

fn hex(text: &str, what: &str) -> Result<usize, String> {
    usize::from_str_radix(text, 16).map_err(|_| format!("{what}: `{text}` is not hexadecimal"))
}

/// One parameter's tokens (`at8,in78,ptr70`).
pub fn parse(tokens: &str) -> Result<Layout, String> {
    let mut layout = Layout::default();
    for token in tokens.split(',') {
        if let Some(residue) = token.strip_prefix("at") {
            layout.at = hex(residue, "at")?;
            if layout.at != 0 && layout.at != SCRIPT_OBJECT_RESIDUE {
                return Err(format!(
                    "`{token}`: a buffer is at 0 or 8 past a 16-byte boundary"
                ));
            }
        } else if let Some(bytes) = token.strip_prefix("in") {
            layout.fill = hex(bytes, "in")?;
            if layout.fill == 0 || layout.fill > OUT_BYTES {
                return Err(format!("`{token}`: 1 to {OUT_BYTES:#x} bytes"));
            }
        } else if let Some(offset) = token.strip_prefix("ptr") {
            let offset = hex(offset, "ptr")?;
            if offset + size_of::<u64>() > OUT_BYTES {
                return Err(format!("`{token}`: past the buffer"));
            }
            layout.pointers.push(offset);
        } else if let Some(size) = token.strip_prefix("size") {
            let size =
                u16::try_from(hex(size, "size")?).map_err(|_| format!("`{token}`: 16 bits"))?;
            layout.class = Some(Class::Size(size));
        } else if let Some(hashes) = token.strip_prefix("class") {
            let hashes = hashes
                .split('|')
                .map(|hash| {
                    u32::from_str_radix(hash, 16)
                        .map_err(|_| format!("`{token}`: a hash is 8 hex digits"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            layout.class = Some(Class::Hashes(hashes));
        } else {
            return Err(format!("`{token}` is not a layout token"));
        }
    }
    Ok(layout)
}

/// The column: `(parameter name, layout)` per entry.
pub fn parse_column(column: &str) -> Result<Vec<(&str, Layout)>, String> {
    column
        .split(';')
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let (name, tokens) = entry
                .split_once('=')
                .ok_or_else(|| format!("`{entry}`: parameter=tokens"))?;
            Ok((name, parse(tokens)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_token_parses() {
        let layout = parse("at8,in78,ptr70,ptr34").unwrap();
        assert_eq!(
            layout,
            Layout {
                at: 8,
                fill: 0x78,
                pointers: vec![0x70, 0x34],
                class: None
            }
        );
        assert_eq!(parse("size60").unwrap().class, Some(Class::Size(0x60)));
        assert_eq!(
            parse("classD6B16E1E|2E7790AD").unwrap().class,
            Some(Class::Hashes(vec![0xD6B1_6E1E, 0x2E77_90AD]))
        );
        assert_eq!(parse("at0").unwrap(), Layout::default());
        assert_eq!(parse("in10").unwrap().fill, 16);
    }

    #[test]
    fn bad_tokens_are_refused() {
        for bad in [
            "at4",
            "at10",
            "atx",
            "in0",
            "in201",
            "ptr1fc",
            "sizeffff1",
            "classXYZ",
            "class",
            "outward",
            "",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_column_names_each_parameter() {
        let column = parse_column("a=at8;b=in10").unwrap();
        assert_eq!(column[0].0, "a");
        assert_eq!(column[1].1.fill, 16);
        assert!(parse_column("").unwrap().is_empty());
        assert!(parse_column("noequals").is_err());
    }

    #[test]
    fn pointer_fields_and_the_header_are_never_fillable() {
        let layout = parse("at8,in60,size60,ptr20").unwrap();
        for at in 0..8 {
            assert!(!layout.fillable(at));
        }
        assert!(layout.fillable(8));
        assert!(!layout.fillable(0x20) && !layout.fillable(0x27));
        assert!(layout.fillable(0x28) && layout.fillable(0x5F));
        assert!(!layout.fillable(0x60));
    }
}
