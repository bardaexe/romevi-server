// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a native takes and gives: the kinds of its parameters and its result.

use super::layout::Layout;
use super::pools::PoolHandle;

/// What a parameter or a result is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A whole number in one cell: `int`, handles such as `Cam` and `Blip`, `Any`.
    Int,
    /// `int` itself: 32 bits, signed, when it is a result.
    Int32,
    Bool,
    Float,
    /// A 32-bit name hash (joaat).
    Hash,
    /// A 64-bit model key (`Hash64`): one cell, every bit of it.
    Hash64,
    /// A script reference to an entity: two cells.
    Guid,
    /// Three floats in two cells.
    Vector,
    /// `const char*`: plain NUL-terminated characters.
    Text,
    /// `ScriptString`: text the handler reads as the game's script string object (a header,
    /// then the characters), built by the call layer ([`crate::marshal`]). One cell.
    ScriptString,
    /// A pointer to something the native reads or fills.
    Pointer(Pointee),
}

/// What a pointer parameter points at, as far as its type says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointee {
    Int,
    Bool,
    Float,
    Guid,
    Vector,
    /// `Any*`: not known.
    Unknown,
}

impl Kind {
    pub(super) fn of(name: &str) -> Self {
        match name {
            "BOOL" => Self::Bool,
            "float" => Self::Float,
            "int" => Self::Int32,
            "Hash" | "Hash32" => Self::Hash,
            "Hash64" => Self::Hash64,
            "Vector3" => Self::Vector,
            "Entity" | "Ped" | "Vehicle" | "Object" | "Pickup" => Self::Guid,
            "const char*" => Self::Text,
            "ScriptString" => Self::ScriptString,
            _ => match name.strip_suffix('*') {
                Some("int" | "Hash" | "Hash32") => Self::Pointer(Pointee::Int),
                Some("BOOL") => Self::Pointer(Pointee::Bool),
                Some("float") => Self::Pointer(Pointee::Float),
                Some("Vector3") => Self::Pointer(Pointee::Vector),
                Some("Entity" | "Ped" | "Vehicle" | "Object" | "Pickup" | "InventoryGuid") => {
                    Self::Pointer(Pointee::Guid)
                }
                Some(_) => Self::Pointer(Pointee::Unknown),
                None => Self::Int,
            },
        }
    }

    /// How many argument cells it takes.
    pub fn cells(self) -> usize {
        match self {
            Self::Guid | Self::Vector => 2,
            _ => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    pub name: &'static str,
    /// The type as the table writes it (`Ped`, `Any*`, …).
    pub written: &'static str,
    pub kind: Kind,
    /// How its buffer is laid out, for a pointer the table gives a layout ([`Layout`]).
    pub layout: Option<Layout>,
}

impl Parameter {
    /// A `Hash64` parameter that takes a model key (`modelKey`), which a script may also give
    /// as the model's name ([`model_key`](crate::model_key)). The other `Hash64` parameters (a door's handle, an
    /// IPL's key) take a number only.
    pub fn takes_model(&self) -> bool {
        self.kind == Kind::Hash64 && self.name == "modelKey"
    }
}

/// The confidence words of rows whose handler was read cell by cell in the supported build
/// (`docs/design/NATIVES-TRACED.md`, "Reading every handler"): every cell agrees with its type,
/// and an `int` among them is a dword read.
pub(crate) const CELLS_READ: [&str; 2] = ["traced", "traced-descriptive"];

/// One native of the supported game build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Native {
    /// The 64-bit id the game registers it under.
    pub hash: u64,
    /// Its handler's offset from the game's image base.
    pub offset: u64,
    pub namespace: &'static str,
    pub name: &'static str,
    /// How the name is known, in the source's own word.
    pub confidence: &'static str,
    pub parameters: Vec<Parameter>,
    /// The result's type as the table writes it, and how many result cells it fills.
    pub returns: &'static str,
    pub result: Option<Kind>,
    pub result_cells: usize,
    pub aliases: Vec<&'static str>,
    /// Never callable: it crashes the game.
    pub denied: bool,
    /// Refused to resources (flag `framework-only`): only ROME VI's framework calls it, with
    /// cells it lays out itself on its raw path, which reads no refusal (a resource could not
    /// give it a safe argument, such as a script array the game reads).
    pub framework_only: bool,
    /// The parameters that are handles of the game's pools ([`crate::pools`]), in the table's
    /// order.
    pub pools: Vec<PoolHandle>,
}

impl Native {
    /// Whether the native has a name, proven or proposed (`_NAME`). Only those run.
    pub fn named(&self) -> bool {
        self.confidence != "unnamed"
    }

    /// Why a resource's call of this native never runs, if it does not: only natives
    /// registered in the table under a name do, the ones known to crash the game are out, and
    /// so are the ones only the framework calls ([`framework_only`](Self::framework_only)).
    pub fn refusal(&self) -> Option<String> {
        if self.framework_only && !self.denied && self.named() {
            Some(format!(
                "{} is refused: only ROME VI's framework calls it, a resource cannot give it a safe argument",
                self.name
            ))
        } else {
            self.framework_refusal()
        }
    }

    /// Why the framework's own call of this native never runs, if it does not: as
    /// [`refusal`](Self::refusal), except that a `framework-only` native runs.
    pub fn framework_refusal(&self) -> Option<String> {
        if self.denied {
            Some(format!("{} is refused: it crashes the game", self.name))
        } else if !self.named() {
            Some(format!(
                "native 0x{:016X} is refused: it has no name in ROME VI's table, and only named natives run",
                self.hash
            ))
        } else {
            None
        }
    }

    /// Whether parameter `index` itself (not a field of its buffer) is a pool handle: it takes a
    /// whole number only.
    pub fn takes_pool_handle(&self, index: usize) -> bool {
        self.pools
            .iter()
            .any(|entry| entry.parameter == index && entry.offset.is_none())
    }

    /// Whether the native's handler was read cell by cell ([`CELLS_READ`]).
    pub fn cells_read(&self) -> bool {
        CELLS_READ.contains(&self.confidence)
    }

    /// Whether parameter `index` is an `int` the handler reads as 4 bytes or fewer (or not at
    /// all): its value cannot be followed as an address, so it is not checked against memory
    /// ([`Call::numbers`](crate::Call::numbers)). An `Any` or a handle in the same native is a
    /// whole cell not proven a value and stays checked, and so does an `int` of a native whose
    /// handler was not read.
    pub fn reads_number(&self, index: usize) -> bool {
        self.cells_read() && self.parameters[index].kind == Kind::Int32
    }

    /// The argument cells a call fills.
    pub fn cells(&self) -> usize {
        self.parameters.iter().map(|p| p.kind.cells()).sum()
    }

    /// `BOOL IS_PED_IN_ANY_VEHICLE(Ped ped, BOOL atGetIn)`.
    pub fn signature(&self) -> String {
        let parameters: Vec<String> = self
            .parameters
            .iter()
            .map(|p| format!("{} {}", p.written, p.name))
            .collect();
        format!("{} {}({})", self.returns, self.name, parameters.join(", "))
    }
}
