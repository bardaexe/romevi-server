//! Bounded resource metadata and script events (protocol 10, TCP); pages in `ui` (protocol 11).
use crate::Error;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

pub mod cache;
mod client;
pub mod ui;
pub mod ui_cache;

pub const MAX_PAYLOAD: usize = 4096;
pub const MAX_PENDING: usize = 32;
pub const MAX_EVENTS_PER_SECOND: usize = 20;
pub const MAX_EVENTS_PER_STATE: usize = 16;
pub const MAX_FILE: usize = 1024 * 1024;
pub const MAX_DOWNLOAD: usize = 8 * MAX_FILE;
pub const CHUNK_SIZE: usize = 4096;
pub const MAX_RESOURCES: usize = 64;
pub const MAX_FILES: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceInfo {
    pub name: String,
    pub version_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub path: String,
    pub size: usize,
    pub hash: String,
}

pub fn validate_name(name: &str) -> Result<(), Error> {
    check_name(name).map_err(|_| Error::BadFrame)
}

pub fn validate_path(path: &str) -> Result<(), Error> {
    check_path(path).map_err(|_| Error::BadFrame)
}

/// The extensions a player's game may be sent as scripts and their data. A page's files
/// (`ui_page`) are sent apart and may be of any kind (see [`ui`]).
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
        "`{0}` uses wildcards; list each file by its name (`client/main.lua`). Only the \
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
    }
    Ok(())
}

/// As `validate_path`, saying what is wrong.
pub fn check_path(path: &str) -> Result<(), PathProblem> {
    let owned = || path.to_owned();
    if path.len() > 192 {
        return Err(PathProblem::TooLong(owned()));
    }
    if path.starts_with('@') {
        return Err(PathProblem::OtherResource(owned()));
    }
    if path.contains(['*', '?']) {
        return Err(PathProblem::Wildcard(owned()));
    }
    for part in path.split('/') {
        if part.is_empty() {
            return Err(PathProblem::Empty(owned()));
        }
        if part == "." || part == ".." {
            return Err(PathProblem::Dots(owned()));
        }
        if let Some(c) = part
            .chars()
            .find(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
        {
            return Err(PathProblem::Character(owned(), c));
        }
        if part.ends_with('.') {
            return Err(PathProblem::TrailingDot(owned()));
        }
    }
    if !EXTENSIONS.iter().any(|ext| path.ends_with(ext)) {
        return Err(PathProblem::Extension(owned()));
    }
    // Reject Windows device aliases as caches are also used on Windows.
    for part in path.split('/') {
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && matches!(stem.as_bytes()[3], b'1'..=b'9'))
        {
            return Err(PathProblem::Device(owned()));
        }
    }
    Ok(())
}

pub fn validate_hash(hash: &str) -> Result<(), Error> {
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
    {
        return Err(Error::BadFrame);
    }
    Ok(())
}

pub fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

pub fn encode(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}
pub fn decode(text: &str) -> Result<Vec<u8>, Error> {
    if text.len() > crate::FRAME_LIMIT {
        return Err(Error::BadFrame);
    }
    STANDARD.decode(text).map_err(|_| Error::BadFrame)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub name: String,
    pub args: Vec<serde_json::Value>,
}

impl Event {
    pub fn new(name: &str, args: Vec<serde_json::Value>) -> Result<Self, Error> {
        let valid = !name.is_empty()
            && name.len() <= 128
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b':' | b'_' | b'-' | b'.'));
        if !valid
            || serde_json::to_vec(&args)
                .map_err(|_| Error::BadFrame)?
                .len()
                > MAX_PAYLOAD
        {
            return Err(Error::BadFrame);
        }
        Ok(Self {
            name: name.into(),
            args,
        })
    }

    pub fn token(&self) -> Result<String, Error> {
        Self::new(&self.name, self.args.clone())?;
        Ok(encode(
            &serde_json::to_vec(self).map_err(|_| Error::BadFrame)?,
        ))
    }

    pub fn parse(token: &str) -> Result<Self, Error> {
        let event: Self = serde_json::from_slice(&decode(token)?).map_err(|_| Error::BadFrame)?;
        Self::new(&event.name, event.args)
    }

    pub fn request(&self) -> Result<String, Error> {
        Self::new(&self.name, self.args.clone())?;
        Ok(format!(
            "EVENT {} {}",
            self.name,
            encode(&serde_json::to_vec(&self.args).map_err(|_| Error::BadFrame)?)
        ))
    }

    pub fn from_request(name: &str, payload: &str) -> Result<Self, Error> {
        let bytes = decode(payload)?;
        if bytes.len() > MAX_PAYLOAD {
            return Err(Error::BadFrame);
        }
        Self::new(
            name,
            serde_json::from_slice(&bytes).map_err(|_| Error::BadFrame)?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_names_events_are_bounded() {
        for path in [
            "../server.lua",
            "/a.lua",
            "a\\b.lua",
            "a:stream.lua",
            "a//b.lua",
            "CON.lua",
            "x.exe",
            "a/../x.lua",
            "a./x.lua",
        ] {
            assert!(validate_path(path).is_err(), "{path}");
        }
        for name in ["", "UPPER", "a:b", "../a"] {
            assert!(validate_name(name).is_err());
        }
        assert!(validate_name(&"a".repeat(65)).is_err());
        assert!(validate_path("client/main.lua").is_ok());
        let event = Event::new("chat:send", vec![serde_json::json!({"text":"hello"})]).unwrap();
        assert_eq!(Event::parse(&event.token().unwrap()).unwrap(), event);
        assert!(Event::new("x", vec![serde_json::json!("x".repeat(MAX_PAYLOAD))]).is_err());
        assert!(Event::from_request("x", &encode(b"{}")).is_err());
    }
    #[test]
    fn refusals_say_what_is_wrong() {
        let path = |p: &str| check_path(p).unwrap_err().to_string();
        assert!(path("html/index.html").contains("not a .lua, .json or .txt file"));
        assert!(path("client/*.lua").contains("wildcards"));
        assert!(path("@ox_lib/init.lua").contains("another resource's file"));
        assert!(path("../server.lua").contains("`.` or `..`"));
        assert!(path("my file.lua").contains("contains ` `"));
        let name = |n: &str| check_name(n).unwrap_err().to_string();
        assert_eq!(
            name("PolyZone"),
            "`PolyZone` has capital letters; resource names are lowercase (rename the folder to `polyzone`)"
        );
        assert!(name("my.res").contains("contains `.`"));
        assert!(check_name("ox_lib").is_ok() && check_path("client/main.lua").is_ok());
    }
}
