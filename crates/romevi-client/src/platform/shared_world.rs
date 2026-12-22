// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's world settings as this game holds them ([`Environment`]), shared by the
//! session thread (which receives) and the game's frame (which reads).
use romevi_session::shared_world::Environment;
use romevi_session::{Error, Order};
use std::sync::{Mutex, PoisonError};

/// The world the game holds, shared by the session thread (which receives) and the game's frame
/// (which reads). An update only replaces the value and never calls into the game, so the lock
/// is held for moments.
static HELD: Mutex<Option<Environment>> = Mutex::new(None);

/// The session ended: forget the world.
pub fn clear() {
    *HELD.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// The world the server last sent, if any. An update in progress is waited for, never read as
/// none.
pub fn current() -> Option<Environment> {
    HELD.lock().ok()?.clone()
}

/// Take the world orders among `orders`, in order. A newer revision of the same world, or
/// another world, replaces the one held; an older revision is ignored. The first malformed one
/// fails the call, and those before it stay applied.
pub fn receive(orders: &[Order]) -> Result<(), Error> {
    for order in orders {
        let Order::World(world) = order else {
            continue;
        };
        let world = world.clone().checked()?;
        let mut held = HELD.lock().map_err(|_| Error::BadFrame)?;
        let replaces = held
            .as_ref()
            .is_none_or(|old| old.id != world.id || world.revision >= old.revision);
        if replaces {
            *held = Some(world);
        }
    }
    Ok(())
}

/// Tests of the world the process holds: they share it, so they take turns.
#[cfg(test)]
mod contention_tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    static TURN: Mutex<()> = Mutex::new(());

    fn world(id: char, revision: u64) -> Environment {
        Environment {
            schema: 2,
            id: id.to_string().repeat(32),
            seconds: 3600,
            weather: 0,
            revision,
            crowd: 1.0,
            traffic: 1.0,
            fuel_use: 1.0,
            telemetry: false,
            bucket: 0,
            frozen: false,
            blend: None,
            speed: romevi_session::shared_world::DEFAULT_CLOCK_SPEED,
        }
    }

    fn event(world: &Environment) -> Order {
        Order::World(world.clone())
    }

    #[test]
    fn a_network_update_does_not_make_the_current_world_disappear() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let held = world('a', 1);
        let mut guard = HELD.lock().unwrap();
        *guard = Some(held.clone());
        let (sender, answers) = mpsc::channel();
        let reader = std::thread::spawn(move || sender.send(current()).unwrap());
        // While an update holds the lock, the reader waits rather than reading none.
        assert!(matches!(
            answers.recv_timeout(Duration::from_millis(200)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        drop(guard);
        let read = answers.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(read, Some(held));
        reader.join().unwrap();
        clear();
        assert!(current().is_none());
    }

    #[test]
    fn the_newest_revision_of_a_world_is_kept() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        clear();
        receive(&[event(&world('a', 5))]).unwrap();
        receive(&[event(&world('a', 4))]).unwrap();
        assert_eq!(current().unwrap().revision, 5);
        receive(&[event(&world('a', 5)), event(&world('a', 6))]).unwrap();
        assert_eq!(current().unwrap().revision, 6);
        // Another world replaces it, whatever its revision.
        receive(&[event(&world('b', 1))]).unwrap();
        assert_eq!(current().unwrap(), world('b', 1));
        // Other orders are not looked at.
        let other = Order::Armour(romevi_session::order::Armour { amount: 1 });
        receive(&[other]).unwrap();
        assert_eq!(current().unwrap(), world('b', 1));
        // A world of another schema fails, after the ones before it were applied.
        let unknown = Environment {
            schema: 1,
            ..world('d', 1)
        };
        assert!(receive(&[event(&world('c', 1)), event(&unknown)]).is_err());
        assert_eq!(current().unwrap(), world('c', 1));
        clear();
        assert!(current().is_none());
    }
}
