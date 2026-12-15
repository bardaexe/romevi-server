// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a player's game asks of the server's resources on the control stream: which run
//! (`RESOURCES`) and the framework's own events (`EVENT`). Their pages' files come on the files
//! stream ([`crate::files`]).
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

    pub fn send_event(&mut self, event: &Event) -> Result<(), Error> {
        self.wire.write(&event.request()?)?;
        self.acknowledged()
    }
}
