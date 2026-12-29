// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::store::database::Wants;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};

/// A database that answers each statement with its own text, or as the text says.
struct Fake(Option<mpsc::Receiver<()>>);

impl Link for Fake {
    fn run(&mut self, job: &Job, limit: Duration) -> Result<Json, Fault> {
        let Job::One(_, statement) = job else {
            return Ok(Json::Null);
        };
        match statement.sql.as_str() {
            "SELECT lost" => Err(Fault::Lost("gone".into())),
            "SELECT late" => Err(Fault::late(limit)),
            "SELECT panic" => panic!("a mistake of ours"),
            "SELECT wait" => {
                if let Some(gate) = &self.0 {
                    gate.recv().unwrap();
                }
                Ok(Json::from("waited"))
            }
            other => Ok(Json::from(other)),
        }
    }

    fn answers(&mut self) -> bool {
        true
    }

    fn version(&self) -> String {
        "a fake".into()
    }
}

fn select(what: &str) -> Job {
    Job::One(
        Wants::First,
        Statement::new(format!("SELECT {what}"), vec![]),
    )
}

fn options() -> Options {
    Options::sqlite(Path::new("unused"))
}

/// A database of fakes, and how often one was connected to.
fn fakes() -> (Arc<Database>, Arc<AtomicUsize>) {
    let made = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&made);
    let connect = Arc::new(move || {
        count.fetch_add(1, Ordering::AcqRel);
        Ok(Box::new(Fake(None)) as Box<dyn Link>)
    });
    (Database::with(options(), connect).unwrap(), made)
}

#[test]
fn a_broken_connection_is_made_again_and_its_job_is_not_done_twice() {
    let (database, made) = fakes();
    assert!(database.now(select("1")).is_ok());
    for (count, what) in [(2, "lost"), (3, "late"), (4, "panic")] {
        let fault = database.now(select(what)).unwrap_err();
        assert!(!fault.is_harmless(), "{what}");
        assert!(database.now(select("1")).is_ok());
        assert_eq!(made.load(Ordering::Acquire), count, "{what}");
    }
    let status = database.status();
    assert_eq!((status.statements, status.connections), (7, 1));
    assert!(status.last_error.is_some());
}

#[test]
fn asking_does_not_wait_and_the_answer_wakes_the_asker() {
    let (open, gate) = mpsc::channel();
    let gate = Mutex::new(Some(gate));
    let connect =
        Arc::new(move || Ok(Box::new(Fake(gate.lock().unwrap().take())) as Box<dyn Link>));
    let database = Database::with(options(), connect).unwrap();
    let (woken, wakes) = mpsc::channel();
    let woken = Mutex::new(woken);
    database.when_answered(move || woken.lock().unwrap().send(()).unwrap());
    let ticket = database.ask(select("wait"));
    assert!(ticket.take().is_none());
    open.send(()).unwrap();
    wakes.recv().unwrap();
    assert_eq!(ticket.take(), Some(Ok(Json::from("waited"))));
    assert!(ticket.take().is_none(), "once");
}

#[test]
fn a_database_that_cannot_be_reached_fails_at_once_and_says_why() {
    let tried = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&tried);
    let connect = Arc::new(move || {
        count.fetch_add(1, Ordering::AcqRel);
        Err(NoLink {
            why: "no such user".into(),
            lasting: true,
        })
    });
    let database = Database::with(options(), connect).unwrap();
    let error = database.ready().unwrap_err().to_string();
    assert!(error.contains("no such user"), "{error}");
    assert_eq!(tried.load(Ordering::Acquire), 1);
    assert!(!database.status().connected);
}

#[test]
fn stopping_does_what_waits_and_takes_nothing_new() {
    let (database, _) = fakes();
    let tickets: Vec<_> = (0..20)
        .map(|n| database.ask(select(&n.to_string())))
        .collect();
    assert!(database.finish(Duration::from_secs(60)));
    assert!(
        tickets
            .iter()
            .all(|ticket| matches!(ticket.take(), Some(Ok(_))))
    );
    assert!(database.now(select("1")).is_err());
}
