// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a run leaves behind: when each thing was sent where, and what the watchers received.

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_session::entity::EntityId;
use romevi_session::{PlayerId, Update};

use super::paths::{Moves, Way};

/// Something that moves and is watched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Subject {
    Player(PlayerId),
    Entity(EntityId),
}

/// What kind of movement a figure is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Walker,
    Runner,
    /// A shared pedestrian one game reports and others watch.
    Pedestrian,
    /// A car seen from outside, from inside, and one whose driver changes every few seconds.
    CarOutside,
    CarInside,
    CarSwapped,
}

/// A pose as its game sent it: when (milliseconds of the tool's clock) and where.
#[derive(Clone, Copy, Debug)]
pub struct Sent {
    pub ms: f64,
    pub at: [f32; 3],
}

/// A view as a watcher received it.
pub struct Received {
    pub ms: f64,
    pub update: Update,
}

/// One watcher's run.
pub struct Watcher {
    pub id: PlayerId,
    /// The car it sat in all the time.
    pub car: Option<EntityId>,
    pub views: Vec<Received>,
}

/// What every bot counted while it was measured.
#[derive(Default)]
pub struct Counts {
    pub syncs: u64,
    pub views: u64,
    /// Views that could not be read.
    pub unread: u64,
    /// From sending an update to its view being there, in milliseconds.
    pub waits: Vec<f32>,
    pub voice: Voice,
}

/// The frames of speech heard.
#[derive(Default)]
pub struct Voice {
    pub sent: u64,
    pub heard: u64,
    /// Frames that came after a later one of the same speaker.
    pub disordered: u64,
    /// From the speaker's game to the listener's, in milliseconds.
    pub ages: Vec<f32>,
}

impl Counts {
    pub fn add(&mut self, other: Counts) {
        self.syncs += other.syncs;
        self.views += other.views;
        self.unread += other.unread;
        self.waits.extend(other.waits);
        self.voice.sent += other.voice.sent;
        self.voice.heard += other.voice.heard;
        self.voice.disordered += other.voice.disordered;
        self.voice.ages.extend(other.voice.ages);
    }
}

/// Everything one watched thing was sent as, oldest first, and what it is.
pub type Track = (Kind, Vec<Sent>);

/// What all bots share: the entities' ways, and everything the watched ones sent.
#[derive(Default)]
pub struct Record {
    ways: Mutex<BTreeMap<EntityId, Way>>,
    pub sent: Mutex<BTreeMap<Subject, Track>>,
    pub watchers: Mutex<Vec<Watcher>>,
}

impl Record {
    /// The way of `entity`: that of the first bot to move it, whoever moves it now.
    pub fn way(&self, entity: EntityId, moves: Moves, from: [f32; 3], ms: f64) -> Way {
        let mut ways = self.ways.lock().expect("no bot panicked");
        *ways.entry(entity).or_insert(Way {
            moves,
            from,
            since: ms,
        })
    }

    /// The way of `entity`, once a bot moved it.
    pub fn known_way(&self, entity: EntityId) -> Option<Way> {
        let ways = self.ways.lock().expect("no bot panicked");
        ways.get(&entity).copied()
    }

    /// `subject` was sent as `sent` says.
    pub fn note(&self, subject: Subject, kind: Kind, sent: Sent) {
        let mut all = self.sent.lock().expect("no bot panicked");
        let (known, list) = all.entry(subject).or_insert((kind, Vec::new()));
        // A car that changed hands once is one that is handed over.
        *known = (*known).max(kind);
        list.push(sent);
    }
}
