// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a script changes of a personal vehicle: in the book, and on its vehicle when it is out.

use serde::Deserialize;

use super::record::{Access, Condition};
use super::{Problem, Record};
use crate::app::Hub;
use crate::world::entities::Refusal;

/// One change, as the class sends it. An empty text takes the name or the data away.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Change {
    Name(String),
    Plate(String),
    Parts {
        preset: u32,
        parts: Vec<u32>,
    },
    Data(String),
    Access(Access),
    /// The whole condition, what the script left out filled in by the class.
    Condition(Condition),
    /// Whole again; from the class as the word `repair`.
    Repair,
    /// Another owner, and whether it is kept then.
    Owner {
        owner: String,
        kept: bool,
    },
}

impl Change {
    /// What `PersonalVehicle.OnChanged` says changed.
    fn word(&self) -> &'static str {
        match self {
            Self::Name(_) => "name",
            Self::Plate(_) => "plate",
            Self::Parts { .. } => "parts",
            Self::Data(_) => "data",
            Self::Access(_) => "access",
            Self::Condition(_) | Self::Repair => "state",
            Self::Owner { .. } => "owner",
        }
    }

    fn make(self, record: &mut Record) {
        let some = |text: String| (!text.is_empty()).then_some(text);
        match self {
            Self::Name(name) => record.name = some(name),
            Self::Plate(plate) => record.plate = some(plate),
            Self::Parts { preset, parts } => (record.preset, record.parts) = (preset, parts),
            Self::Data(data) => record.data = some(data),
            Self::Access(access) => record.access = access,
            Self::Condition(condition) => record.condition = condition,
            Self::Repair => record.condition.repair(),
            Self::Owner { owner, .. } => record.owner = owner,
        }
    }
}

impl Hub {
    /// Makes `change` to vehicle `id`; one that is out is changed in the world too.
    pub(crate) fn change_personal(&self, id: u64, change: Change) -> Result<(), Problem> {
        // What the world knows better is read first, so that a change does not put it back.
        self.look_at_personal(id);
        let personal = self.personal();
        let mut wanted = personal.book().record(id).cloned().ok_or(Problem::Gone)?;
        change.clone().make(&mut wanted);
        if !wanted.valid() {
            return Err(Problem::World(Refusal::State));
        }
        let word = change.word();
        if let Change::Owner { owner, kept } = &change {
            personal.book().give(id, owner, *kept)?;
            if !*kept {
                personal.store.remove(id);
            }
        } else {
            let made = wanted.clone();
            personal
                .book()
                .edit(id, Some(word), |record| *record = made)?;
        }
        personal.save(id);
        if let Some(entity) = self.personal_entity(id) {
            self.dress_part(entity, &wanted, &change);
        }
        Ok(())
    }
}
