//! What a player's game asks of the server's resources: which run (`RESOURCES`), their pages
//! (`UI`, `BLOB`), and the framework's own events (`EVENT`).
use super::*;
use crate::{Connection, parse_field};

fn fields(frame: &str, tag: &str) -> Result<Vec<String>, Error> {
    let mut parts = frame.split_whitespace();
    match parts.next() {
        Some("ERROR") => return Err(Error::from_code(parts.next().ok_or(Error::BadFrame)?)),
        Some(value) if value == tag => {}
        _ => return Err(Error::BadFrame),
    }
    let count: usize = parse_field(parts.next())?;
    let values: Vec<String> = parts.map(str::to_owned).collect();
    if count > MAX_FILES || count != values.len() {
        return Err(Error::BadFrame);
    }
    Ok(values)
}

impl Connection {
    pub fn resources(&mut self) -> Result<Vec<ResourceInfo>, Error> {
        self.wire.write("RESOURCES")?;
        let mut result = Vec::new();
        for token in fields(&self.wire.read()?, "RESOURCES")? {
            let (name, version_hash) = token.split_once(':').ok_or(Error::BadFrame)?;
            validate_name(name)?;
            validate_hash(version_hash)?;
            if result.iter().any(|r: &ResourceInfo| r.name == name) {
                return Err(Error::BadFrame);
            }
            result.push(ResourceInfo {
                name: name.into(),
                version_hash: version_hash.into(),
            });
        }
        Ok(result)
    }

    /// The index of `name`'s page, when it has one (`UI`).
    pub fn ui(&mut self, name: &str) -> Result<Option<ui::UiEntry>, Error> {
        validate_name(name)?;
        self.wire.write(&format!("UI {name}"))?;
        let frame = self.wire.read()?;
        let mut parts = frame.split_whitespace();
        match parts.next() {
            Some("ERROR") => return Err(Error::from_code(parts.next().ok_or(Error::BadFrame)?)),
            Some("UI") => {}
            _ => return Err(Error::BadFrame),
        }
        let size: usize = parse_field(parts.next())?;
        let hash = parts.next().ok_or(Error::BadFrame)?;
        if parts.next().is_some() {
            return Err(Error::BadFrame);
        }
        if size == 0 && hash == "-" {
            return Ok(None);
        }
        validate_hash(hash)?;
        if size == 0 || size > ui::MAX_INDEX {
            return Err(Error::BadFrame);
        }
        Ok(Some(ui::UiEntry {
            size,
            hash: hash.into(),
        }))
    }

    /// The next piece of the blob called `hash`, of `size` bytes, from `offset` (`BLOB`).
    /// At most [`ui::BLOB_CHUNK`] bytes come back, and never none before the end.
    pub fn blob_chunk(&mut self, hash: &str, size: usize, offset: usize) -> Result<Vec<u8>, Error> {
        validate_hash(hash)?;
        if size > ui::MAX_FILE || offset >= size {
            return Err(Error::BadFrame);
        }
        self.wire.write(&format!("BLOB {hash} {offset}"))?;
        let chunk = self.wire.read_data()?;
        if chunk.is_empty() || chunk.len() > ui::BLOB_CHUNK || chunk.len() > size - offset {
            return Err(Error::BadFrame);
        }
        Ok(chunk)
    }

    /// The whole blob called `hash`, checked against its hash.
    pub fn blob(&mut self, hash_: &str, size: usize) -> Result<Vec<u8>, Error> {
        let mut bytes = Vec::with_capacity(size);
        while bytes.len() < size {
            let chunk = self.blob_chunk(hash_, size, bytes.len())?;
            bytes.extend_from_slice(&chunk);
        }
        if hash(&bytes) != hash_ {
            return Err(Error::BadFrame);
        }
        Ok(bytes)
    }

    pub fn send_event(&mut self, event: &Event) -> Result<(), Error> {
        self.wire.write(&event.request()?)?;
        self.acknowledged()
    }
}
