// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Resources as the session sees them: bounded metadata, the rules for the names of resources
//! and the paths of their scripts and data, and the framework's events. Pages are in [`ui`].
use crate::{Error, FRAME_LIMIT};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
pub mod cache;
mod requests;
pub use requests::running;
pub mod ui;

/// The most bytes an event's arguments may take, as JSON.
pub const MAX_PAYLOAD: usize = 4096;
/// The most events the server queues for one player; a full queue drops its oldest.
pub const MAX_PENDING: usize = 32;
/// The most `EVENT` requests one player may make in any one second.
pub const MAX_EVENTS_PER_SECOND: usize = 20;
/// The most a resource's script or data file may weigh.
pub const MAX_FILE: usize = 1024 * 1024;
/// The most resources a server starts.
pub const MAX_RESOURCES: usize = 64;
/// The most names one `RESOURCES` answer lists.
pub const MAX_FILES: usize = 64;
/// The longest resource name.
const MAX_NAME: usize = 64;
/// The longest path of a script's file.
const MAX_PATH: usize = 192;
/// The length of a BLAKE3 hash's text: 32 bytes as hex.
const HASH_TEXT_LEN: usize = 64;
/// The longest name of an event.
const MAX_EVENT_NAME: usize = 128;

/// A running resource as `RESOURCES` names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceInfo {
    pub name: String,
    /// 64 lowercase hex digits.
    pub version_hash: String,
}

/// A resource name, as [`check_name`] accepts it.
pub fn validate_name(name: &str) -> Result<(), Error> {
    check_name(name).map_err(|_| Error::BadFrame)
}

/// A path to a resource's script or data file, as [`check_path`] accepts it.
pub fn validate_path(path: &str) -> Result<(), Error> {
    check_path(path).map_err(|_| Error::BadFrame)
}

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
    if name.len() > MAX_NAME {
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
    }
    Ok(())
}

/// Whether `part`, a file or folder name, is a name Windows keeps for a device (`CON`, `PRN`,
/// `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`), whatever its case and extension.
pub(crate) fn is_device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
    match stem.as_bytes() {
        b"CON" | b"PRN" | b"AUX" | b"NUL" => true,
        [b'C', b'O', b'M', digit] | [b'L', b'P', b'T', digit] => (b'1'..=b'9').contains(digit),
        _ => false,
    }
}

/// Whether `path` may name a resource's script or its data, saying what is wrong when not.
/// Paths are stored on Windows too, so names Windows refuses are refused here.
pub fn check_path(path: &str) -> Result<(), PathProblem> {
    let problem = |make: fn(String) -> PathProblem| Err(make(path.to_owned()));
    if path.len() > MAX_PATH {
        return problem(PathProblem::TooLong);
    }
    if path.starts_with('@') {
        return problem(PathProblem::OtherResource);
    }
    if path.contains(['*', '?']) {
        return problem(PathProblem::Wildcard);
    }
    for part in path.split('/') {
        if part.is_empty() {
            return problem(PathProblem::Empty);
        }
        if part == "." || part == ".." {
            return problem(PathProblem::Dots);
        }
        let allowed = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
        if let Some(c) = part.chars().find(|c| !allowed(c)) {
            return Err(PathProblem::Character(path.to_owned(), c));
        }
        if part.ends_with('.') {
            return problem(PathProblem::TrailingDot);
        }
    }
    if !EXTENSIONS.iter().any(|extension| path.ends_with(extension)) {
        return problem(PathProblem::Extension);
    }
    if path.split('/').any(is_device) {
        return problem(PathProblem::Device);
    }
    Ok(())
}

/// A BLAKE3 hash as text: 64 lowercase hex digits.
pub fn validate_hash(hash: &str) -> Result<(), Error> {
    let digit = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    if hash.len() == HASH_TEXT_LEN && hash.bytes().all(digit) {
        Ok(())
    } else {
        Err(Error::BadFrame)
    }
}

/// The BLAKE3 hash of `bytes`, as 64 lowercase hex digits.
pub fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// `bytes` as padded base64 of the standard alphabet.
pub fn encode(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// The bytes of padded standard base64 that fits in one frame.
pub fn decode(text: &str) -> Result<Vec<u8>, Error> {
    if text.len() > FRAME_LIMIT {
        return Err(Error::BadFrame);
    }
    STANDARD.decode(text).map_err(|_| Error::BadFrame)
}

/// One of the framework's events: a name and its arguments. As JSON it is
/// `{"name": ..., "args": [...]}`; other keys are ignored when one is read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub name: String,
    pub args: Vec<serde_json::Value>,
}

/// The compact JSON of `value`.
fn json<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>, Error> {
    serde_json::to_vec(value).map_err(|_| Error::BadFrame)
}

impl Event {
    /// An event named `name` (1 to 128 ASCII letters, digits, `:`, `_`, `-` or `.`) whose
    /// arguments take at most [`MAX_PAYLOAD`] bytes as JSON.
    pub fn new(name: &str, args: Vec<serde_json::Value>) -> Result<Self, Error> {
        let event = Self {
            name: name.to_owned(),
            args,
        };
        event.check()?;
        Ok(event)
    }

    fn check(&self) -> Result<(), Error> {
        let allowed = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-' | b'.');
        let named =
            (1..=MAX_EVENT_NAME).contains(&self.name.len()) && self.name.bytes().all(allowed);
        if !named || json(&self.args)?.len() > MAX_PAYLOAD {
            return Err(Error::BadFrame);
        }
        Ok(())
    }

    /// The event as one word of the push stream's `EVENTS` frame: base64 of its JSON.
    pub fn token(&self) -> Result<String, Error> {
        self.check()?;
        Ok(encode(&json(self)?))
    }

    /// An event from a word [`Event::token`] wrote.
    pub fn parse(token: &str) -> Result<Self, Error> {
        let event: Self = serde_json::from_slice(&decode(token)?).map_err(|_| Error::BadFrame)?;
        event.check()?;
        Ok(event)
    }

    /// The control-stream request that sends this event to the server:
    /// `EVENT <name> <base64 of the arguments' JSON>`.
    pub fn request(&self) -> Result<String, Error> {
        self.check()?;
        Ok(format!(
            "EVENT {} {}",
            self.name,
            encode(&json(&self.args)?)
        ))
    }

    /// The event an `EVENT <name> <payload>` request sends.
    pub fn from_request(name: &str, payload: &str) -> Result<Self, Error> {
        let bytes = decode(payload)?;
        if bytes.len() > MAX_PAYLOAD {
            return Err(Error::BadFrame);
        }
        let args: Vec<serde_json::Value> =
            serde_json::from_slice(&bytes).map_err(|_| Error::BadFrame)?;
        Self::new(name, args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn paths_names_events_are_bounded() {
        assert!(check_path("lib/main.lua").is_ok());
        assert!(check_path("data/console.json").is_ok());
        assert!(check_path("com0.txt").is_ok());
        for (path, expected) in [
            ("lib/../main.lua", PathProblem::Dots(String::new())),
            ("/main.lua", PathProblem::Empty(String::new())),
            ("lib//main.lua", PathProblem::Empty(String::new())),
            ("lib\\main.lua", PathProblem::Character(String::new(), '\\')),
            ("c:/main.lua", PathProblem::Character(String::new(), ':')),
            ("con.lua", PathProblem::Device(String::new())),
            ("data/LPT3.json", PathProblem::Device(String::new())),
            ("lib/main.exe", PathProblem::Extension(String::new())),
            ("lib./main.lua", PathProblem::TrailingDot(String::new())),
            (&*"a".repeat(193), PathProblem::TooLong(String::new())),
        ] {
            let found = check_path(path).unwrap_err();
            assert_eq!(
                std::mem::discriminant(&found),
                std::mem::discriminant(&expected),
                "{path}: {found:?}"
            );
            assert!(validate_path(path).is_err());
        }
        // Every refusal carries the whole path.
        assert_eq!(
            check_path("lib/a b.lua"),
            Err(PathProblem::Character("lib/a b.lua".into(), ' '))
        );

        assert!(validate_name("ox_lib-2").is_ok());
        for bad in ["", "Upper", "a:b", "a/b", &"a".repeat(65)] {
            assert!(matches!(validate_name(bad), Err(Error::BadFrame)), "{bad}");
        }

        let event = Event::new(
            "romevi:spawned",
            vec![serde_json::json!({"x": 1}), 2.into()],
        )
        .unwrap();
        assert_eq!(Event::parse(&event.token().unwrap()).unwrap(), event);
        let big = serde_json::Value::String("x".repeat(MAX_PAYLOAD));
        assert!(Event::new("big", vec![big]).is_err());
        // Exactly at the bound: `["` and `"]` around the text.
        let fits = serde_json::Value::String("x".repeat(MAX_PAYLOAD - 4));
        assert!(Event::new("fits", vec![fits]).is_ok());
        for name in ["", "two words", "a/b", &"n".repeat(129)] {
            assert!(Event::new(name, vec![]).is_err(), "{name}");
        }
        assert!(Event::from_request("x", &encode(b"{}")).is_err());
        assert!(Event::from_request("x", "not base64!").is_err());
        let request = event.request().unwrap();
        let payload = request.strip_prefix("EVENT romevi:spawned ").unwrap();
        assert_eq!(
            Event::from_request("romevi:spawned", payload).unwrap(),
            event
        );
        assert!(Event::parse("e30=").is_err());

        assert!(validate_hash(&"ab".repeat(32)).is_ok());
        assert!(validate_hash(&"AB".repeat(32)).is_err());
        assert!(validate_hash(&"a".repeat(63)).is_err());
        let empty = hash(b"");
        assert!(validate_hash(&empty).is_ok());
        assert_ne!(empty, hash(b"x"));
        assert_eq!(decode(&encode(b"bytes")).unwrap(), b"bytes");
        assert!(decode("Ynl0ZXM").is_err());
        assert!(decode(&"A".repeat(FRAME_LIMIT + 4)).is_err());
    }
}
