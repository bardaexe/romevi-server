// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The roster as `STATE` carries it.

use super::Connection;
use super::requests::ask;
use crate::{
    Error, MODE, PLAYER_CEILING, PLAYER_ROLE, Player, PlayerId, parse_field, validate_name,
};

/// The roster as `STATE` carries it.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// Grows each time someone joins or leaves.
    pub revision: u64,
    pub world_epoch: u64,
    /// The server's seats.
    pub capacity: usize,
    /// In the order the frame lists them.
    pub players: Vec<Player>,
}

impl Connection {
    /// The roster as the server has it now (`POLL`, answered `STATE`).
    pub fn snapshot(&mut self) -> Result<Snapshot, Error> {
        parse_snapshot(&ask(&mut self.wire, "POLL")?)
    }
}

/// Read a `STATE` frame (the answer to `POLL` and `INSPECT`), or the `ERROR` sent instead:
/// `STATE free-roam <revision> <world_epoch> <capacity> [<id>:guest:<name>]...`.
pub fn parse_snapshot(frame: &str) -> Result<Snapshot, Error> {
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("STATE") => {}
        Some("ERROR") => return Err(fields.next().map_or(Error::BadFrame, Error::from_code)),
        _ => return Err(Error::BadFrame),
    }
    if fields.next() != Some(MODE) {
        return Err(Error::BadFrame);
    }
    let revision = parse_field(fields.next())?;
    let world_epoch = parse_field(fields.next())?;
    let capacity: usize = parse_field(fields.next())?;
    let mut players: Vec<Player> = Vec::new();
    for field in fields {
        if players.len() == PLAYER_CEILING {
            return Err(Error::BadFrame);
        }
        let mut parts = field.split(':');
        let id = PlayerId::new(parse_field(parts.next())?);
        if parts.next() != Some(PLAYER_ROLE) {
            return Err(Error::BadFrame);
        }
        let name = parts.next().ok_or(Error::BadFrame)?;
        if parts.next().is_some() || players.iter().any(|player| player.id == id) {
            return Err(Error::BadFrame);
        }
        validate_name(name)?;
        players.push(Player {
            id,
            name: name.to_owned(),
            motion: None,
        });
    }
    if !(2..=PLAYER_CEILING).contains(&capacity) || players.len() > capacity {
        return Err(Error::BadFrame);
    }
    Ok(Snapshot {
        revision,
        world_epoch,
        capacity,
        players,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resource;

    #[test]
    fn state_carries_only_the_players() {
        let snapshot = parse_snapshot("STATE free-roam 3 1 4 1:guest:alpha").unwrap();
        assert_eq!(snapshot.players.len(), 1);
        // What protocol 11 and older added after the players is not part of it any more.
        let event = resource::Event::new("x", vec![]).unwrap().token().unwrap();
        for frame in [
            "STATE free-roam 3 1 4 1:guest:alpha +3".to_string(),
            format!("STATE free-roam 3 1 4 1:guest:alpha ~{event}"),
            "STATE free-roam 3 1 4 1:guest:alpha ^1".to_string(),
            "STATE free-roam 3 1 4 1:guest:alpha *9:40".to_string(),
        ] {
            assert!(parse_snapshot(&frame).is_err(), "{frame}");
        }
    }

    #[test]
    fn state_has_one_mode_and_one_role() {
        assert!(parse_snapshot("STATE free-roam 3 1 4 1:guest:alpha").is_ok());
        for bad in [
            "STATE story 3 1 2 1:guest:alpha",
            "STATE free-roam 3 1 4 1:host:alpha",
        ] {
            assert!(matches!(parse_snapshot(bad), Err(Error::BadFrame)), "{bad}");
        }
    }

    #[test]
    fn a_roster_is_bounded() {
        let roster = |capacity: usize, players: &str| {
            parse_snapshot(&format!("STATE free-roam 1 2 {capacity} {players}"))
        };
        let snapshot = roster(128, "5:guest:b 3:guest:a").unwrap();
        assert_eq!(
            (snapshot.revision, snapshot.world_epoch, snapshot.capacity),
            (1, 2, 128)
        );
        let ids: Vec<u64> = snapshot.players.iter().map(|p| p.id.get()).collect();
        assert_eq!(ids, [5, 3]);
        assert!(snapshot.players.iter().all(|p| p.motion.is_none()));
        assert!(roster(2, "").unwrap().players.is_empty());
        for (capacity, players) in [
            (1, ""),
            (129, ""),
            (2, "1:guest:a 2:guest:b 3:guest:c"),
            (4, "1:guest:a 1:guest:b"),
            (4, "1:guest:a:x"),
            (4, "1:guest"),
            (4, "x:guest:a"),
        ] {
            assert!(
                matches!(roster(capacity, players), Err(Error::BadFrame)),
                "{capacity} {players}"
            );
        }
        let many: Vec<String> = (1..=129).map(|id| format!("{id}:guest:p{id}")).collect();
        assert!(matches!(roster(128, &many.join(" ")), Err(Error::BadFrame)));
        assert!(roster(128, &many[..128].join(" ")).is_ok());
        assert!(matches!(roster(4, "1:guest:bad!name"), Err(Error::Name)));
        assert!(matches!(parse_snapshot("ERROR banned"), Err(Error::Banned)));
        assert!(matches!(parse_snapshot(""), Err(Error::BadFrame)));
        assert!(matches!(
            parse_snapshot("STATE free-roam 1 2"),
            Err(Error::BadFrame)
        ));
    }
}
