// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The money store, its rules and the console's `money`, against real databases.
use super::{Store, command};
use crate::world::money::*;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;
use std::{
    path::PathBuf,
    sync::{Arc, Barrier},
};

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let root = std::env::temp_dir().join(format!(
            "romevi-money-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        // A folder left by an earlier process of the same id is emptied first.
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn world(&self) -> PathBuf {
        self.0.join("world.sqlite")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const NONE: Balances = Balances { cash: 0, bank: 0 };

fn cash(store: &Store, account: &str) -> i64 {
    store.balances(account).unwrap().unwrap().cash
}

#[test]
fn balances_stop_at_the_limit_and_never_go_below_nothing() {
    let store = Store::memory().unwrap();
    let change = |change| store.change("acc", Some(NONE), change, Cause::Script);
    // Exactly the limit is taken; one more is refused and nothing changes.
    assert_eq!(
        change(Change::Set(Purse::Cash, MAX)).unwrap().1,
        Balances { cash: MAX, bank: 0 }
    );
    assert_eq!(change(Change::Add(Purse::Cash, 1)), Err(Refusal::Limit));
    assert_eq!(
        change(Change::Set(Purse::Cash, MAX + 1)),
        Err(Refusal::Limit)
    );
    assert_eq!(
        change(Change::Add(Purse::Cash, i64::MAX)),
        Err(Refusal::Limit)
    );
    assert_eq!(cash(&store, "acc"), MAX, "never clamped");
    assert_eq!(change(Change::Add(Purse::Cash, 0)).unwrap().1.cash, MAX);
    // Taking more than they have takes nothing.
    assert_eq!(change(Change::Set(Purse::Cash, 10)).unwrap().1.cash, 10);
    assert_eq!(
        change(Change::Remove(Purse::Cash, 11)),
        Err(Refusal::NotEnough)
    );
    assert_eq!(cash(&store, "acc"), 10);
    assert_eq!(change(Change::Remove(Purse::Cash, 10)).unwrap().1.cash, 0);
    // A negative amount is not one.
    for refused in [
        Change::Set(Purse::Bank, -1),
        Change::Add(Purse::Bank, -1),
        Change::Remove(Purse::Bank, -1),
        Change::Deposit(-1),
        Change::Withdraw(-1),
        Change::Both(Balances { cash: 1, bank: -1 }),
    ] {
        assert_eq!(change(refused), Err(Refusal::Invalid), "{refused:?}");
    }
    assert_eq!(store.balances("acc").unwrap(), Some(NONE));
    assert_eq!(store.balances("nobody").unwrap(), None);
}

#[test]
fn deposits_and_withdrawals_move_both_balances_or_neither() {
    let store = Store::memory().unwrap();
    let change = |change| store.change("acc", Some(NONE), change, Cause::Transfer);
    change(Change::Both(Balances {
        cash: 500,
        bank: MAX - 100,
    }))
    .unwrap();
    // The receiving side's limit: refused, both stay.
    assert_eq!(change(Change::Deposit(101)), Err(Refusal::Limit));
    assert_eq!(
        store.balances("acc").unwrap(),
        Some(Balances {
            cash: 500,
            bank: MAX - 100
        })
    );
    assert_eq!(
        change(Change::Deposit(100)).unwrap().1,
        Balances {
            cash: 400,
            bank: MAX
        }
    );
    assert_eq!(change(Change::Deposit(401)), Err(Refusal::NotEnough));
    // The receiving side of a withdrawal too.
    assert_eq!(change(Change::Withdraw(MAX)), Err(Refusal::Limit));
    assert_eq!(
        change(Change::Withdraw(MAX - 400)).unwrap().1,
        Balances {
            cash: MAX,
            bank: 400
        }
    );
}

#[test]
fn a_withdrawal_past_the_cash_limit_is_refused() {
    let store = Store::memory().unwrap();
    let change = |change| store.change("acc", Some(NONE), change, Cause::Transfer);
    change(Change::Both(Balances {
        cash: MAX - 5,
        bank: 10,
    }))
    .unwrap();
    assert_eq!(change(Change::Withdraw(6)), Err(Refusal::Limit));
    assert_eq!(change(Change::Withdraw(11)), Err(Refusal::NotEnough));
    assert_eq!(
        change(Change::Withdraw(5)).unwrap().1,
        Balances { cash: MAX, bank: 5 }
    );
}

#[test]
fn the_table_refuses_a_balance_out_of_range_by_itself() {
    let folder = Folder::new();
    drop(Store::open(&folder.world()).unwrap());
    let db = Connection::open(folder.world()).unwrap();
    let insert = |cash: i64, bank: i64| {
        db.execute(
            "INSERT INTO money (account, cash, bank, updated) VALUES ('x', ?1, ?2, 0)",
            params![cash, bank],
        )
    };
    assert!(insert(MAX + 1, 0).is_err());
    assert!(insert(0, -1).is_err());
    assert!(insert(0, MAX + 1).is_err());
    insert(MAX, MAX).unwrap();
    assert!(
        db.execute("UPDATE money SET cash = cash + 1", []).is_err(),
        "the CHECK holds for updates too"
    );
    assert!(
        db.execute("UPDATE money SET bank = 'lots'", []).is_err(),
        "a strict table takes whole numbers only"
    );
}

#[test]
fn balances_survive_a_restart_and_the_start_amounts_come_once() {
    let folder = Folder::new();
    let start = Balances {
        cash: 100,
        bank: 250,
    };
    {
        let store = Store::open(&folder.world()).unwrap();
        assert_eq!(store.seen("acc", start).unwrap(), start);
        store
            .change(
                "acc",
                Some(start),
                Change::Remove(Purse::Cash, 100),
                Cause::Script,
            )
            .unwrap();
        assert_eq!(cash(&store, "acc"), 0);
        // Seen again, with other start amounts: nothing is given twice.
        assert_eq!(
            store.seen("acc", Balances { cash: 9, bank: 9 }).unwrap(),
            Balances { cash: 0, bank: 250 }
        );
    }
    let store = Store::open(&folder.world()).unwrap();
    assert_eq!(
        store.balances("acc").unwrap(),
        Some(Balances { cash: 0, bank: 250 })
    );
    assert_eq!(store.seen("acc", start).unwrap().cash, 0);
    // An account never seen takes only a whole new pair.
    assert_eq!(
        store.change("new", None, Change::Add(Purse::Cash, 1), Cause::Script),
        Err(Refusal::Unknown)
    );
    assert_eq!(store.balances("new").unwrap(), None);
    store
        .change(
            "new",
            None,
            Change::Both(Balances { cash: 1, bank: 2 }),
            Cause::Script,
        )
        .unwrap();
    assert_eq!(
        store.balances("new").unwrap(),
        Some(Balances { cash: 1, bank: 2 })
    );
}

#[test]
fn changes_from_two_connections_at_once_are_each_one_transaction() {
    let folder = Folder::new();
    let first = Arc::new(Store::open(&folder.world()).unwrap());
    let second = Arc::new(Store::open(&folder.world()).unwrap());
    // What is tested is that each change is whole and none is lost, not the disk: without a
    // sync to the disk per commit, a slow disk cannot keep one connection waiting past its
    // timeout while the other one's threads take turns.
    for store in [&first, &second] {
        let db = store.db.lock().unwrap();
        db.execute_batch("PRAGMA synchronous=OFF;").unwrap();
    }
    let start = Balances {
        cash: 1000,
        bank: 1000,
    };
    first.seen("acc", start).unwrap();
    const ROUNDS: i64 = 100;
    let barrier = Arc::new(Barrier::new(4));
    let workers: Vec<_> = [&first, &second, &first, &second]
        .into_iter()
        .enumerate()
        .map(|(at, store)| {
            let (store, barrier) = (Arc::clone(store), Arc::clone(&barrier));
            std::thread::spawn(move || {
                barrier.wait();
                for round in 0..ROUNDS {
                    let change = match (at, round % 2) {
                        // Two add and take cash: as much as they add, they take.
                        (0, 0) | (1, 1) => Change::Add(Purse::Cash, 3),
                        (0, _) | (1, _) => Change::Remove(Purse::Cash, 3),
                        // Two move money between cash and bank, which keeps the total.
                        (2, 0) | (3, 1) => Change::Deposit(7),
                        _ => Change::Withdraw(7),
                    };
                    store
                        .change("acc", Some(start), change, Cause::Script)
                        .unwrap();
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    let after = second.balances("acc").unwrap().unwrap();
    assert_eq!(after.cash + after.bank, 2000, "{after:?}");
    assert_eq!(after, start, "every change came back");
    // Each store heard its own changes: four workers, a hundred each, one or two balances each.
    let heard = first.take_changed().len() + second.take_changed().len();
    assert_eq!(heard, 2 * ROUNDS as usize + 2 * 2 * ROUNDS as usize);
}

#[test]
fn changes_wait_for_the_resources_with_their_cause() {
    let store = Store::memory().unwrap();
    store
        .change(
            "acc",
            Some(NONE),
            Change::Add(Purse::Cash, 5),
            Cause::Console,
        )
        .unwrap();
    store
        .change("acc", Some(NONE), Change::Deposit(5), Cause::Transfer)
        .unwrap();
    // Nothing changed: nothing to hear.
    store
        .change(
            "acc",
            Some(NONE),
            Change::Add(Purse::Bank, 0),
            Cause::Script,
        )
        .unwrap();
    let heard = store.take_changed();
    let shown: Vec<_> = heard
        .iter()
        .map(|c| (c.purse.name(), c.old, c.new, c.cause.name()))
        .collect();
    assert_eq!(
        shown,
        [
            ("cash", 0, 5, "console"),
            ("cash", 5, 0, "transfer"),
            ("bank", 0, 5, "transfer"),
        ]
    );
    assert!(store.take_changed().is_empty());
}

#[test]
fn settings_read_as_the_owner_set_them() {
    let convars = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<BTreeMap<_, _>>()
    };
    assert_eq!(
        Settings::from_convars(&convars(&[])),
        Settings {
            start: NONE,
            from_game: FromGame::Log,
            enabled: true
        }
    );
    let set = Settings::from_convars(&convars(&[
        ("money_start_cash", "2147483647"),
        ("money_start_bank", " 500 "),
        ("money_from_game", "off"),
        ("money_enabled", "off"),
    ]));
    assert_eq!(
        set.start,
        Balances {
            cash: MAX,
            bank: 500
        }
    );
    assert_eq!(set.from_game, FromGame::Off);
    assert!(!set.enabled);
    let odd = Settings::from_convars(&convars(&[
        ("money_start_cash", "2147483648"),
        ("money_start_bank", "-1"),
        ("money_from_game", "maybe"),
        ("money_enabled", "sometimes"),
    ]));
    assert_eq!(odd, Settings::from_convars(&convars(&[])));
    // server.cfg takes the range and nothing past it.
    let check_world_setting =
        |name: &str, value: &str| crate::world::setting(name).unwrap().check(value);
    assert!(check_world_setting("money_start_cash", "2147483647").is_ok());
    assert!(check_world_setting("money_start_cash", "2147483648").is_err());
    assert!(check_world_setting("money_start_bank", "-5").is_err());
    assert!(check_world_setting("money_start_bank", "1.5").is_err());
    assert!(check_world_setting("money_from_game", "off").is_ok());
    assert!(check_world_setting("money_from_game", "2").is_err());
    for (name, default) in [
        ("money_start_cash", "0"),
        ("money_start_bank", "0"),
        ("money_from_game", "log"),
        ("money_enabled", "on"),
    ] {
        assert_eq!(crate::world::default_of(name).as_deref(), Some(default));
    }
}

#[test]
fn accounts_are_keyed_without_their_prefix() {
    assert_eq!(account_key("account:3f2a-77"), Some("3f2a-77"));
    assert_eq!(account_key("3f2a_77"), Some("3f2a_77"));
    assert_eq!(account_key("account:"), None);
    assert_eq!(account_key("a b"), None);
    assert_eq!(account_key(&"x".repeat(65)), None);
    assert_eq!(dollars(0), "$0");
    assert_eq!(dollars(999), "$999");
    assert_eq!(dollars(1000), "$1,000");
    assert_eq!(dollars(MAX), "$2,147,483,647");
}

/// A server with a world file and one signed-in player in its lobby (as `join` makes one): their
/// id.
fn server_with_player(folder: &Folder, account: &str) -> (crate::Server, u64) {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.set_world(&folder.world(), None).unwrap();
    let (member, _) = server
        .shared
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    let id = member.id;
    drop(member);
    {
        // Connected (its connection's end would keep the seat as left), and signed in.
        let mut lobby = server.shared.lobby.lock().unwrap();
        let seat = lobby.seats.get_mut(&id).unwrap();
        seat.left = None;
        seat.account = Some(account.to_owned());
    }
    (server, id.get())
}

#[test]
fn the_console_shows_and_changes_a_player_s_money() {
    let folder = Folder::new();
    let (server, id) = server_with_player(&folder, "acc1");
    let shared = &server.shared;
    shared
        .convars
        .write()
        .unwrap()
        .insert("money_start_cash".into(), "1500".into());
    let run = |line: &str| {
        let words: Vec<&str> = line.split_whitespace().collect();
        command(shared, &words, "a test")
    };
    assert_eq!(
        run(&format!("{id}")).unwrap(),
        format!("p1 · #{id}: cash $1,500 · bank $0")
    );
    assert_eq!(
        run(&format!("{id} bank add 2500")).unwrap(),
        format!("p1 · #{id}: bank $2,500 (was $0)")
    );
    assert!(
        run(&format!("{id} cash remove 1501"))
            .unwrap_err()
            .contains("only $1,500")
    );
    assert!(
        run(&format!("{id} cash set 2147483648"))
            .unwrap_err()
            .contains("at most")
    );
    assert!(run(&format!("{id} cash set 99999999999999999999")).is_err());
    assert!(run(&format!("{id} cash set -1")).is_err());
    assert!(run(&format!("{id} purse set 1")).is_err());
    assert!(run(&format!("{id} cash give 1")).is_err());
    assert!(run(&format!("{id} cash")).is_err());
    assert!(run("99").unwrap_err().contains("no player 99"));
    assert!(run("").is_err());
    run(&format!("{id} cash set 2147483647")).unwrap();
    assert_eq!(
        shared.money().balances("acc1").unwrap(),
        Some(Balances {
            cash: MAX,
            bank: 2500
        })
    );
    let heard: Vec<_> = shared
        .money()
        .take_changed()
        .into_iter()
        .map(|c| (c.purse, c.new, c.cause))
        .collect();
    assert_eq!(
        heard,
        [
            (Purse::Bank, 2500, Cause::Console),
            (Purse::Cash, MAX, Cause::Console)
        ]
    );
    // The console runs it the same way.
    crate::console::execute(shared, &format!("money {id} cash remove 47"));
    assert_eq!(cash(shared.money(), "acc1"), MAX - 47);
    crate::console::execute(shared, &format!("money {id} cash add 1000"));
    assert_eq!(
        cash(shared.money(), "acc1"),
        MAX - 47,
        "refused, not clamped"
    );
    // A player without a portal account has no money.
    shared
        .lobby
        .lock()
        .unwrap()
        .seats
        .values_mut()
        .for_each(|seat| seat.account = None);
    assert!(
        run(&format!("{id}"))
            .unwrap_err()
            .contains("no portal account")
    );
}

#[test]
fn the_world_file_keeps_the_money_across_a_restart() {
    let folder = Folder::new();
    {
        let (server, id) = server_with_player(&folder, "acc7");
        command(
            &server.shared,
            &[&id.to_string(), "bank", "set", "777"],
            "a test",
        )
        .unwrap();
    }
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.set_world(&folder.world(), None).unwrap();
    assert_eq!(
        server.shared.money().balances("acc7").unwrap(),
        Some(Balances { cash: 0, bank: 777 })
    );
}

fn proposal(change: Change, cause: Cause) -> Proposal {
    Proposal {
        player: 1,
        account: "acc1".into(),
        change,
        cause,
        fill_up: None,
    }
}

#[test]
fn a_game_s_own_change_is_made_unless_refused() {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let shared = &server.shared;
    // Without resources nobody asks: it is made at once.
    shared.money_proposed(proposal(Change::Add(Purse::Cash, 40), Cause::Gain));
    assert_eq!(cash(shared.money(), "acc1"), 40);
    // A resource refused: the server's balance stays.
    assert_eq!(
        shared.settle_money(
            proposal(Change::Remove(Purse::Cash, 10), Cause::Spend),
            Answer::REFUSED
        ),
        Err(Refusal::Refused)
    );
    assert_eq!(cash(shared.money(), "acc1"), 40);
    assert_eq!(
        shared
            .settle_money(
                proposal(Change::Deposit(30), Cause::Transfer),
                Answer::SILENT
            )
            .unwrap()
            .1,
        Balances { cash: 10, bank: 30 }
    );
    // More than they have is refused whatever the resources said.
    assert_eq!(
        shared.settle_money(
            proposal(Change::Remove(Purse::Bank, 31), Cause::Spend),
            Answer::SILENT
        ),
        Err(Refusal::NotEnough)
    );
    // With money_from_game off, the game's gains do not count; its spends still do.
    shared
        .convars
        .write()
        .unwrap()
        .insert("money_from_game".into(), "off".into());
    shared.money_proposed(proposal(Change::Add(Purse::Cash, 500), Cause::Gain));
    assert_eq!(cash(shared.money(), "acc1"), 10);
    shared.money_proposed(proposal(Change::Remove(Purse::Cash, 10), Cause::Spend));
    assert_eq!(cash(shared.money(), "acc1"), 0);
    let causes: Vec<_> = shared
        .money()
        .take_changed()
        .into_iter()
        .map(|c| c.cause)
        .collect();
    assert_eq!(
        causes,
        [Cause::Gain, Cause::Transfer, Cause::Transfer, Cause::Spend]
    );
}

#[test]
fn a_gain_counts_by_a_resource_s_yes_when_the_owner_says_spend() {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let shared = &server.shared;
    let gain = || proposal(Change::Add(Purse::Cash, 100), Cause::Gain);
    let agreed = Answer {
        refused: false,
        agreed: true,
    };
    // The default only says so: it counts as it did.
    assert!(shared.settle_money(gain(), Answer::SILENT).is_ok());
    let set = |word: &str| {
        let mut convars = shared.convars.write().unwrap();
        convars.insert(FROM_GAME.into(), word.into());
    };
    set("spend");
    let refused = Err(Refusal::Refused);
    assert_eq!(shared.settle_money(gain(), Answer::SILENT), refused);
    assert!(shared.settle_money(gain(), agreed).is_ok());
    // One handler's no is stronger than another's yes.
    let split = Answer {
        refused: true,
        agreed: true,
    };
    assert_eq!(shared.settle_money(gain(), split), refused);
    let spend = proposal(Change::Remove(Purse::Cash, 50), Cause::Spend);
    assert!(shared.settle_money(spend, Answer::SILENT).is_ok());
    set("off");
    assert_eq!(shared.settle_money(gain(), agreed), refused);
    set("on");
    assert!(shared.settle_money(gain(), Answer::SILENT).is_ok());
    assert_eq!(cash(shared.money(), "acc1"), 250);
}
