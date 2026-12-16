// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::Error;
use serde::{Deserialize, Serialize}; // B-a stub
pub mod cache; // B-a stub
mod requests;
pub mod ui;
pub mod ui_cache;
pub const MAX_PAYLOAD: usize = 4096; // B-a §3.2 limits
pub const MAX_PENDING: usize = 32; // B-a §3.2 limits
pub const MAX_EVENTS_PER_SECOND: usize = 20; // B-a §3.2 limits
/// The most a resource's script or data file may weigh.
pub const MAX_FILE: usize = 1024 * 1024; // B-a §3.2 limits
pub const MAX_RESOURCES: usize = 64; // B-a §3.2 limits
/// The most names one `RESOURCES` answer lists.
pub const MAX_FILES: usize = 64; // B-a §3.2 limits
#[derive(Clone, Debug, PartialEq, Eq)] pub struct ResourceInfo { pub name: String, pub version_hash: String, } // B-a §3.3 ResourceInfo
pub fn validate_name(name: &str) -> Result<(), Error> { let _ = name; todo!("B-a §3.4 validate_name") }

pub fn validate_path(path: &str) -> Result<(), Error> { let _ = path; todo!("B-a §3.5 validate_path") }

/// The extensions of a resource's scripts and their data. A page's files (`ui_page`) are sent
/// to players apart and may be of any kind (see [`ui`]).
pub const EXTENSIONS: [&str; 3] = [".lua", ".json", ".txt"];

/// Why a resource name is refused, in words for whoever named it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NameProblem {
    #[error("a resource name cannot be empty")]
    Empty,
    #[error("`{0}` is longer than 64 characters")]
    TooLong(String),
    #[error("`{0}` has capital letters; resource names are lowercase (rename the folder to `{1}`)")]
    Uppercase(String, String),
    #[error("`{0}` contains `{1}`; resource names use lowercase letters, digits, `_` and `-` only")]
    Character(String, char),
}

/// Why a file path in a resource is refused, in words for whoever wrote it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PathProblem {
    #[error("`{0}` is longer than 192 characters")]
    TooLong(String),
    #[error("`{0}` has an empty folder name (a leading, trailing or doubled `/`)")]
    Empty(String),
    #[error(
        "`{0}` uses `.` or `..`; paths are relative to the resource's folder and stay inside it"
    )]
    Dots(String),
    #[error("`{0}` has a name ending in `.`, which Windows cannot store")]
    TrailingDot(String),
    #[error(
        "`{0}` uses wildcards; list each file by its name (`lib/util.lua`). Only the \
         `files` of a resource with `ui_page` may be patterns"
    )]
    Wildcard(String),
    #[error(
        "`{0}` names another resource's file; ROME VI does not load `@resource/file` paths: \
         add `dependency` on that resource and use its exports"
    )]
    OtherResource(String),
    #[error("`{0}` contains `{1}`; paths use letters, digits, `.`, `_`, `-` and `/` only")]
    Character(String, char),
    #[error(
        "`{0}` is not a .lua, .json or .txt file; scripts and their data are only those. A \
         page's files (HTML, CSS, JavaScript, images, fonts) go in `files` of a resource with \
         `ui_page`"
    )]
    Extension(String),
    #[error("`{0}` uses a Windows device name (CON, PRN, AUX, NUL, COM1-9, LPT1-9)")]
    Device(String),
}

/// As `validate_name`, saying what is wrong.
pub fn check_name(name: &str) -> Result<(), NameProblem> {
    if name.is_empty() {
        return Err(NameProblem::Empty);
    }
    if name.len() > 64 {
        return Err(NameProblem::TooLong(name.into()));
    }
    if let Some(c) = name
        .chars()
        .find(|c| !(c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-')))
    {
        let lower = name.to_ascii_lowercase();
        if c.is_ascii_uppercase() && check_name(&lower).is_ok() {
            return Err(NameProblem::Uppercase(name.into(), lower));
        }
        return Err(NameProblem::Character(name.into(), c));
    } // B-a stub
    Ok(()) // B-a stub
} // B-a stub
pub fn check_path(path: &str) -> Result<(), PathProblem> { let _ = path; todo!("B-a §3.6 check_path") }
pub fn validate_hash(hash: &str) -> Result<(), Error> { let _ = hash; todo!("B-a §3.7 validate_hash") }
pub fn hash(bytes: &[u8]) -> String { let _ = bytes; todo!("B-a §3.8 hash") }
pub fn encode(bytes: &[u8]) -> String { let _ = bytes; todo!("B-a §3.9 encode") }
pub fn decode(text: &str) -> Result<Vec<u8>, Error> { let _ = text; todo!("B-a §3.9 decode") }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] pub struct Event { pub name: String, pub args: Vec<serde_json::Value>, } // B-a §3.10 Event
impl Event { // B-a stub
    pub fn new(name: &str, args: Vec<serde_json::Value>) -> Result<Self, Error> { let _ = (name, args); todo!("B-a §3.11 new") }
    pub fn token(&self) -> Result<String, Error> { todo!("B-a §3.12 token") }
    pub fn parse(token: &str) -> Result<Self, Error> { let _ = token; todo!("B-a §3.13 parse") }
    pub fn request(&self) -> Result<String, Error> { todo!("B-a §3.14 request") }
    pub fn from_request(name: &str, payload: &str) -> Result<Self, Error> { let _ = (name, payload); todo!("B-a §3.15 from_request") }
} // B-a stub
#[cfg(test)] // B-a stub
mod tests { // B-a stub
    use super::*; // B-a stub
    #[test]
    fn refusals_say_what_is_wrong() {
        let path = |p: &str| check_path(p).unwrap_err().to_string();
        assert!(path("html/index.html").contains("not a .lua, .json or .txt file"));
        assert!(path("lib/*.lua").contains("wildcards"));
        assert!(path("@ox_lib/init.lua").contains("another resource's file"));
        assert!(path("../server.lua").contains("`.` or `..`"));
        assert!(path("my file.lua").contains("contains ` `"));
        let name = |n: &str| check_name(n).unwrap_err().to_string();
        assert_eq!(
            name("PolyZone"),
            "`PolyZone` has capital letters; resource names are lowercase (rename the folder to `polyzone`)"
        );
        assert!(name("my.res").contains("contains `.`"));
        assert!(check_name("ox_lib").is_ok() && check_path("lib/main.lua").is_ok());
    }
} // B-a stub
