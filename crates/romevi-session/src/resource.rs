//! Bounded resource metadata and script events (protocol 10, TCP).
use crate::Error;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

pub mod cache;
mod client;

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
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
    {
        return Err(Error::BadFrame);
    }
    Ok(())
}

pub fn validate_path(path: &str) -> Result<(), Error> {
    if path.len() > 192
        || !path.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.ends_with('.')
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
        })
    {
        return Err(Error::BadFrame);
    }
    if ![".lua", ".json", ".txt"]
        .iter()
        .any(|ext| path.ends_with(ext))
    {
        return Err(Error::BadFrame);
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
            return Err(Error::BadFrame);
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
}
