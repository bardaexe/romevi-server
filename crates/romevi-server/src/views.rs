//! What each player is sent of the others (protocol 14): the players near them, as packed binary
//! deltas against the last view their game confirmed.
//!
//! Interest: a player is listed for a viewer once within [`ENTER_RADIUS`], and stays listed until
//! farther than [`LEAVE_RADIUS`], so a player at the edge does not appear and vanish with every
//! step. Pair by pair: with 8 players that is at most 56 distances a turn; a grid of cells
//! replaces it when the player limit grows.

use std::collections::{BTreeMap, BTreeSet};

use romevi_session::{
    Error, PlayerId, Transform,
    state::{Baselines, Packed, Sync, View},
};

/// A player this near a viewer enters their view.
pub(crate) const ENTER_RADIUS: f32 = 250.0;
/// A player in view leaves it when farther than this.
pub(crate) const LEAVE_RADIUS: f32 = 275.0;

/// One viewer's side of the deltas.
#[derive(Default)]
pub(crate) struct Viewer {
    /// The number of the last view made for this viewer.
    number: u32,
    /// What each recent view listed, by number: the baselines of the next deltas.
    sent: Baselines<BTreeMap<PlayerId, Option<Packed>>>,
    /// The viewer's game's own recent samples, by number: the baselines of its deltas.
    samples: Baselines<Option<Packed>>,
    /// The last sample of the game's that was decoded.
    acked: u32,
    /// Who is in view now.
    shown: BTreeSet<PlayerId>,
}

impl Viewer {
    /// Read the game's sync, keeping its sample as a baseline.
    pub(crate) fn read(&mut self, bytes: &[u8]) -> Result<Sync, Error> {
        let sync = Sync::decode(bytes, |number| self.samples.get(number).flatten())?;
        self.samples.keep(sync.sequence, sync.sample);
        self.acked = sync.sequence;
        Ok(sync)
    }

    /// The view to send: `others` near `at` (the viewer's pose; none sees nobody), as a delta
    /// against the view the game last confirmed (`ack`).
    pub(crate) fn view(
        &mut self,
        at: Option<Transform>,
        others: &[(PlayerId, Option<Transform>)],
        header: Header,
        ack: u32,
    ) -> Vec<u8> {
        let mut listed: Vec<(f32, PlayerId, Option<Packed>)> = Vec::new();
        for (id, pose) in others {
            let near = at.zip(*pose).is_some_and(|(at, pose)| {
                let distance = distance(at, pose);
                distance <= ENTER_RADIUS || self.shown.contains(id) && distance <= LEAVE_RADIUS
            });
            if near {
                let distance = at.zip(*pose).map_or(0.0, |(a, b)| distance(a, b));
                listed.push((distance, *id, pose.map(Packed::pack)));
            }
        }
        // Nearest first: if a view ever outgrows a datagram, the near players are its first part.
        listed.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.shown = listed.iter().map(|(_, id, _)| *id).collect();
        self.number = self.number.wrapping_add(1).max(1);
        let view = View {
            number: self.number,
            time: header.time,
            base: ack,
            ack: self.acked,
            revision: header.revision,
            epoch: header.epoch,
            players: listed.into_iter().map(|(_, id, s)| (id, s)).collect(),
        };
        let base = (ack != 0).then(|| self.sent.get(ack)).flatten();
        self.sent.keep(view.number, view.baseline());
        view.encode(base.as_ref())
    }

    /// The seat was taken back: nothing sent before counts.
    pub(crate) fn restart(&mut self) {
        *self = Self::default();
    }

    /// Who this viewer is sent now.
    #[cfg(test)]
    pub(crate) fn shown(&self) -> &BTreeSet<PlayerId> {
        &self.shown
    }
}

/// What every view carries beside the players.
#[derive(Clone, Copy)]
pub(crate) struct Header {
    /// The server's clock in milliseconds.
    pub time: u32,
    pub revision: u64,
    pub epoch: u64,
}

fn distance(a: Transform, b: Transform) -> f32 {
    let [x, y, z] = a.position();
    let [bx, by, bz] = b.position();
    ((x - bx).powi(2) + (y - by).powi(2) + (z - bz).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32) -> Option<Transform> {
        Some(Transform::new([x, 0.0, 0.0], 0.0).unwrap())
    }

    const HEADER: Header = Header {
        time: 0,
        revision: 1,
        epoch: 0,
    };

    #[test]
    fn players_enter_near_and_leave_only_well_beyond() {
        let (a, b) = (PlayerId::new(2), PlayerId::new(3));
        let mut viewer = Viewer::default();
        viewer.view(at(0.0), &[(a, at(260.0)), (b, at(10.0))], HEADER, 0);
        assert_eq!(viewer.shown().iter().copied().collect::<Vec<_>>(), [b]);
        viewer.view(at(0.0), &[(a, at(240.0)), (b, at(10.0))], HEADER, 0);
        assert!(viewer.shown().contains(&a));
        // Between the two radii a player in view stays.
        viewer.view(at(0.0), &[(a, at(270.0)), (b, at(10.0))], HEADER, 0);
        assert!(viewer.shown().contains(&a));
        viewer.view(at(0.0), &[(a, at(280.0)), (b, at(10.0))], HEADER, 0);
        assert!(!viewer.shown().contains(&a));
        // A viewer without a pose sees nobody.
        viewer.view(None, &[(b, at(10.0))], HEADER, 0);
        assert!(viewer.shown().is_empty());
    }

    #[test]
    fn views_are_deltas_against_what_the_game_confirmed() {
        let a = PlayerId::new(2);
        let mut viewer = Viewer::default();
        let mut views = Baselines::default();
        let mut read = |bytes: &[u8]| {
            let view = View::decode(bytes, |n| views.get(n)).unwrap();
            views.keep(view.number, view.baseline());
            view
        };
        let first = viewer.view(at(0.0), &[(a, at(5.0))], HEADER, 0);
        assert_eq!(read(&first).base, 0);
        // Confirmed: the next is a delta, and a still player costs two bytes.
        let second = viewer.view(at(0.0), &[(a, at(5.0))], HEADER, 1);
        let view = read(&second);
        assert_eq!(view.base, 1);
        assert_eq!(second.len(), first.len() - (12 + 2 + 6 + 3 + 8 + 1 + 1));
        assert_eq!(view.players[0].1, Some(Packed::pack(at(5.0).unwrap())));
        // A confirmation the server no longer has gets a full view.
        let third = viewer.view(at(0.0), &[(a, at(5.0))], HEADER, 999);
        assert_eq!(read(&third).base, 0);
        assert_eq!(third.len(), first.len());
    }
}
