// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a player's game asks of the server's resources on the control stream: which run
//! (`RESOURCES`) and the framework's own events (`EVENT`). Their pages' files come on the files
//! stream ([`crate::files`]).
use super::*;
use crate::{Connection, parse_field};

/// The words of a counted answer, `<expected> <count> <word>...`, or the `ERROR` sent instead.
fn counted<'a>(frame: &'a str, expected: &str) -> Result<Vec<&'a str>, Error> {
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("ERROR") => return Err(fields.next().map_or(Error::BadFrame, Error::from_code)),
        Some(first) if first == expected => {}
        _ => return Err(Error::BadFrame),
    }
    let count: usize = parse_field(fields.next())?;
    if count > MAX_FILES {
        return Err(Error::BadFrame);
    }
    let words: Vec<&str> = fields.take(MAX_FILES + 1).collect();
    if words.len() != count {
        return Err(Error::BadFrame);
    }
    Ok(words)
}

/// The running resources a `RESOURCES` answer lists, in its order.
fn running(frame: &str) -> Result<Vec<ResourceInfo>, Error> {
    let mut resources: Vec<ResourceInfo> = Vec::new();
    for word in counted(frame, "RESOURCES")? {
        let (name, version) = word.split_once(':').ok_or(Error::BadFrame)?;
        validate_name(name)?;
        validate_hash(version)?;
        if resources.iter().any(|resource| resource.name == name) {
            return Err(Error::BadFrame);
        }
        resources.push(ResourceInfo {
            name: name.to_owned(),
            version_hash: version.to_owned(),
        });
    }
    Ok(resources)
}

impl Connection {
    /// The resources running on the server, each with the version of its page.
    pub fn resources(&mut self) -> Result<Vec<ResourceInfo>, Error> {
        self.wire.write("RESOURCES")?;
        running(&self.wire.read()?)
    }

    /// Send the server one of the framework's events and wait until it is taken (`OK`) or
    /// refused (`ERROR rate`, `ERROR resource`, ...). Which events a server takes is its rule.
    pub fn send_event(&mut self, event: &Event) -> Result<(), Error> {
        let request = event.request()?;
        self.wire.write(&request)?;
        self.acknowledged()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resources_answer_is_counted_and_checked() {
        let (a, b) = (hash(b"a"), hash(b"b"));
        let listed = running(&format!("RESOURCES 2 hud:{a} chat:{b}")).unwrap();
        assert_eq!(
            listed,
            [
                ResourceInfo {
                    name: "hud".into(),
                    version_hash: a.clone(),
                },
                ResourceInfo {
                    name: "chat".into(),
                    version_hash: b.clone(),
                },
            ]
        );
        assert!(running("RESOURCES 0").unwrap().is_empty());
        let many: Vec<String> = (0..65).map(|i| format!("r{i}:{a}")).collect();
        for bad in [
            format!("RESOURCES 3 hud:{a} chat:{b}"),
            format!("RESOURCES 1 hud:{a} chat:{b}"),
            format!("RESOURCES 65 {}", many.join(" ")),
            format!("RESOURCES 2 hud:{a} hud:{b}"),
            format!("RESOURCES 1 hud{a}"),
            format!("RESOURCES 1 Hud:{a}"),
            format!("RESOURCES 1 hud:{}", &a[..63]),
            format!("RESOURCE 1 hud:{a}"),
            "RESOURCES".to_string(),
            "ERROR".to_string(),
        ] {
            assert!(matches!(running(&bad), Err(Error::BadFrame)), "{bad}");
        }
        assert!(matches!(running("ERROR resource"), Err(Error::Resource)));
    }
}
