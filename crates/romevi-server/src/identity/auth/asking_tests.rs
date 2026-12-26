// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::identity::auth::portal::testing;
use crate::store::accounts::Store;

/// A portal that knows everybody whose id starts with `known`, and counts what it was asked.
#[derive(Default)]
struct Fake {
    asked: Mutex<Vec<usize>>,
    down: bool,
}

impl Source for Fake {
    fn names(&self, accounts: &[String]) -> Result<Found, String> {
        open(&self.asked).push(accounts.len());
        if self.down {
            return Err("no line".into());
        }
        let known = accounts.iter().filter(|id| id.starts_with("known"));
        Ok(known
            .map(|id| {
                let names = Proved {
                    username: format!("name-of-{id}"),
                    ..Proved::default()
                };
                (id.clone(), names)
            })
            .collect())
    }
}

fn asking(fake: Fake) -> (Asker, Arc<Fake>) {
    let (asker, fake) = (Asker::default(), Arc::new(fake));
    asker.ask_of(fake.clone());
    (asker, fake)
}

#[test]
fn everybody_who_arrives_together_is_asked_for_in_few_requests_and_gets_their_own_names() {
    const ARRIVALS: usize = 200;
    let (asker, fake) = asking(Fake::default());
    std::thread::scope(|scope| {
        for number in 0..ARRIVALS {
            let asker = &asker;
            scope.spawn(move || {
                let id = format!("known-{number}");
                let names = asker.names(&id).unwrap().unwrap();
                assert_eq!(names.username, format!("name-of-{id}"));
            });
        }
    });
    let asked = open(&fake.asked);
    assert_eq!(
        asked.iter().sum::<usize>(),
        ARRIVALS,
        "each once: {asked:?}"
    );
    assert!(asked.iter().all(|count| *count <= MOST_AT_ONCE));
    assert!(asked.len() < ARRIVALS / 2, "and together: {asked:?}");
}

#[test]
fn an_account_the_portal_does_not_know_here_and_a_portal_that_is_down_are_told_apart() {
    let (asker, _) = asking(Fake::default());
    assert_eq!(asker.names("stranger"), Ok(None));
    let (asker, _) = asking(Fake {
        down: true,
        ..Fake::default()
    });
    assert!(asker.names("known-1").unwrap_err().contains("no line"));
    let nobody_to_ask = Asker::default();
    assert!(nobody_to_ask.names("known-1").is_err());
}

/// A portal that says what the test last told it to: somebody's names, nobody, or nothing at all.
#[derive(Default)]
struct Said(Mutex<Option<Option<Proved>>>);

impl Said {
    fn now(&self, answer: Option<Option<Proved>>) {
        *open(&self.0) = answer;
    }
}

impl Source for Said {
    fn names(&self, accounts: &[String]) -> Result<Found, String> {
        let answer = open(&self.0).clone().ok_or("down")?;
        let named = |names: Proved| accounts.iter().map(move |id| (id.clone(), names.clone()));
        Ok(answer.into_iter().flat_map(named).collect())
    }
}

fn named(username: &str, nickname: &str) -> Proved {
    Proved {
        username: username.into(),
        nickname: nickname.into(),
        avatar: None,
    }
}

fn account() -> portal::Account {
    portal::Account {
        id: testing::ACCOUNT.into(),
        test_on: None,
        proof: Default::default(),
    }
}

fn signing_in() -> (Auth, Arc<Said>) {
    let auth = testing::auth(Store::in_memory()).unwrap();
    let portal = Arc::new(Said::default());
    auth.asker.ask_of(portal.clone());
    (auth, portal)
}

#[test]
fn a_portal_that_is_down_lets_in_only_whom_this_server_knows_and_by_the_names_it_kept() {
    let (auth, portal) = signing_in();
    let name = |auth: &Auth| auth.known(&account(), 1).map(|profile| profile.name);
    assert_eq!(name(&auth), Err(NO_NAMES));
    assert!(auth.store().profiles().unwrap().is_empty(), "no trace");
    portal.now(Some(Some(named("autumn", "Autumn Leaf"))));
    assert_eq!(name(&auth), Ok("Autumn_Leaf".into()));
    // Down again, and the server started anew: only what it kept is left.
    portal.now(None);
    auth.names.keep(testing::ACCOUNT, Proved::default());
    assert_eq!(name(&auth), Ok("Autumn_Leaf".into()));
    let kept = auth.names.of(testing::ACCOUNT).unwrap();
    assert_eq!(kept, named("autumn", "Autumn Leaf"));
    // Back, with another nickname.
    portal.now(Some(Some(named("autumn", "Winter"))));
    name(&auth).unwrap();
    assert_eq!(auth.names.of(testing::ACCOUNT).unwrap().nickname, "Winter");
}

#[test]
fn a_player_from_before_the_names_were_kept_comes_in_while_the_portal_is_down() {
    let (auth, _) = signing_in();
    let before = auth.store().sign_in(testing::ACCOUNT, "Autumn", 1).unwrap();
    assert_eq!(auth.known(&account(), 2).unwrap().id, before.id);
    assert_eq!(
        auth.names.of(testing::ACCOUNT),
        None,
        "their names are not known"
    );
}

#[test]
fn an_account_the_portal_does_not_see_on_this_server_is_refused_even_when_known() {
    let (auth, portal) = signing_in();
    portal.now(Some(Some(named("autumn", ""))));
    assert_eq!(auth.known(&account(), 1).unwrap().name, "autumn");
    portal.now(Some(None));
    assert_eq!(auth.known(&account(), 2), Err(NO_NAMES));
}
