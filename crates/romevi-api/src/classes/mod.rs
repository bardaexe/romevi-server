// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The classes, groups and value types of the API (docs/design/SCRIPT-API.md, section 8): their
//! reference entries, put together from `[[class]]` and `[[extend]]`, with the shapes, reasons,
//! Lua globals and page members beside them. Checked here:
//!
//! - rule 1, the runtime and the reference agree: every class, function, method, property and
//!   hook the runtime's class helper recorded on a side is described for that side, and the
//!   other way round;
//! - rule 2, naming: classes and members are `PascalCase` (a value type's fields are lower
//!   case), with no two capitals in a row (`Http`, not `HTTP`); hooks start with `On`; a member
//!   that starts with `Is` or `Has` returns one boolean; a property does not start with `Get`; no
//!   two members of a class differ only by case;
//! - rule 3, completeness: every entry has a summary, every parameter and result a type, every
//!   type names a basic type, a class or a shape, every `reasons` word is a `[[reason]]`, every
//!   hook says whether it asks. (That every `see` id exists is checked with the rest, in
//!   `build/`.)
use crate::model;

mod assemble;
mod check;
mod members;
#[cfg(test)]
mod tests;
mod types;

pub(crate) use assemble::*;
use check::*;
use members::*;
pub use types::*;

/// Where a class or a member exists.
pub const SIDES: [&str; 2] = ["server", "ingame"];

/// The types every entry may name besides classes and shapes.
const BASIC: [&str; 12] = [
    "nil", "any", "boolean", "number", "integer", "string", "table", "function", "thread",
    "userdata", "self", "reason",
];

pub(crate) struct Built {
    pub classes: Vec<model::Class>,
    pub shapes: Vec<model::Shape>,
    pub reasons: Vec<model::Reason>,
    pub globals: Vec<model::Global>,
    pub page: Vec<model::PageMember>,
}

/// `ref:<kind>/<Class><sep><Name>`, with `@ingame` for an entry only in games of a class the
/// server has too.
fn member_id(
    kind: &str,
    class: &model::Class,
    sep: char,
    name: &str,
    side: Option<&str>,
) -> String {
    let suffix = match side {
        Some("ingame") if class.sides.iter().any(|s| s == "server") => "@ingame",
        _ => "",
    };
    format!("ref:{kind}/{}{sep}{name}{suffix}", class.name)
}

/// The sides of a member: its own, or its class's.
fn member_sides(class: &model::Class, side: Option<&String>) -> Vec<String> {
    match side {
        Some(side) => vec![side.clone()],
        None => class.sides.clone(),
    }
}

fn pascal(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && name.chars().all(|c| c.is_ascii_alphanumeric())
        && !name
            .as_bytes()
            .windows(2)
            .any(|pair| pair[0].is_ascii_uppercase() && pair[1].is_ascii_uppercase())
}

fn camel(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_alphanumeric())
}
