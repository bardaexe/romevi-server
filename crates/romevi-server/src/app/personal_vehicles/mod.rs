// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' own vehicles, as resources give and use them (the class `PersonalVehicle`).
//!
//! The server holds every one of them ([`Book`]) and keeps them by portal account in the world
//! file ([`store`]). One that is out in the world is an ordinary shared vehicle ([`out`]): its
//! sync, its tank, its damage and its hand-over are the world's, and once a second the server
//! writes down how it stands. A game never says anything about a personal vehicle: there is no
//! packet for it.
//!
//! Everything here runs on the resources' thread. What changed waits in the book until that
//! thread tells the hooks ([`Hub::take_personal_told`]), and a call waits there until every
//! resource was asked ([`Hub::take_personal_calls`]).

mod book;
mod change;
mod out;
mod record;
mod store;
#[cfg(test)]
mod tests;

use std::sync::{Mutex, MutexGuard, PoisonError};

pub(crate) use book::{Book, Call, Told, hook};
pub(crate) use change::Change;
pub(crate) use record::{Record, Spot};
pub(crate) use store::Store;

use crate::app::Hub;
use crate::app::hub::wall_clock;
use crate::world::entities::Refusal;

/// Why something was not done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    /// There is no such vehicle any more.
    Gone,
    /// Its owner has as many as one may have.
    Full,
    /// As many of its owner's as may be are out already.
    ManyOut,
    /// It is a wreck: it is repaired first.
    Destroyed,
    /// Somebody sits in it.
    Occupied,
    /// It is out already.
    Out,
    /// The vehicle in the world is somebody's already.
    Taken,
    /// The vehicle in the world is the streets' own.
    Street,
    /// Its owner is not in the world, so there is no place beside them.
    OwnerAway,
    /// A resource said no.
    Refused,
    /// The world said no.
    World(Refusal),
}

impl From<Refusal> for Problem {
    fn from(refusal: Refusal) -> Self {
        Self::World(refusal)
    }
}

/// The book, and where it is kept.
pub(crate) struct PersonalVehicles {
    book: Mutex<Book>,
    store: Store,
}

impl PersonalVehicles {
    /// The vehicles `store` holds.
    pub(crate) fn load(store: Store) -> anyhow::Result<Self> {
        let (kept, last) = store.load()?;
        Ok(Self {
            book: Mutex::new(Book::new(kept, last)),
            store,
        })
    }

    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes vehicle `id` down, when it is one that is kept.
    fn save(&self, id: u64) {
        let record = self.book().save_now(id);
        if let Some(record) = record {
            self.store.save(id, &record, wall_clock());
        }
    }
}

impl Hub {
    fn personal(&self) -> &PersonalVehicles {
        self.personal_vehicles.get_or_init(|| {
            Store::memory()
                .and_then(PersonalVehicles::load)
                .unwrap_or_else(|error| panic!("an in-memory database: {error}"))
        })
    }

    /// The key `player`'s vehicles are under; none when they have no seat.
    pub(crate) fn personal_owner(&self, player: romevi_session::PlayerId) -> Option<String> {
        self.world(|world| world.owner_key(player))
    }

    /// A new vehicle of `record.owner`: its number.
    pub(crate) fn add_personal(&self, record: Record) -> Result<u64, Problem> {
        if !record.valid() {
            return Err(Problem::World(Refusal::State));
        }
        let id = self.personal().book().add(record)?;
        self.personal().save(id);
        Ok(id)
    }

    pub(crate) fn personal_record(&self, id: u64) -> Option<Record> {
        self.personal().book().record(id).cloned()
    }

    /// The numbers of `owner`'s vehicles, or of all, in order.
    pub(crate) fn personal_list(&self, owner: Option<&str>) -> Vec<u64> {
        self.personal().book().list(owner)
    }

    /// Forgets vehicle `id`. Out in the world, it is deleted there, or left as an ordinary
    /// vehicle with `leave_there`.
    pub(crate) fn remove_personal(&self, id: u64, leave_there: bool) -> Result<(), Problem> {
        let entity = self.personal_entity(id);
        if entity.is_some() {
            self.look_at_personal(id);
        }
        let personal = self.personal();
        personal.book().remove(id, "removed").ok_or(Problem::Gone)?;
        personal.store.remove(id);
        if let Some(entity) = entity {
            self.let_go(entity, leave_there);
        }
        Ok(())
    }

    /// What the hooks are to be told, in order.
    pub(crate) fn take_personal_told(&self) -> Vec<Told> {
        std::mem::take(&mut self.personal().book().told)
    }

    /// The calls the resources are to be asked about, in order.
    pub(crate) fn take_personal_calls(&self) -> Vec<Call> {
        std::mem::take(&mut self.personal().book().calls)
    }
}
