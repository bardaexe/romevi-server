// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The money methods, functions and hooks of `Player`, as resources use them: a real resource
//! in the resource host, on a server whose money it changes (`crate::world::money`).
use crate::resources::host::Host;
use crate::world::money::{Balances, Cause, Change, Proposal, Purse};
use romevi_script::ScriptPlayer;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A resource folder of its own, and the server it runs on.
struct Fixture {
    folder: PathBuf,
    server: crate::Server,
}

impl Fixture {
    fn new(script: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-money-resource-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // A folder left by an earlier process of the same id is emptied first.
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let folder = root.join("bank");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.toml"), "scripts = ['server.lua']").unwrap();
        std::fs::write(
            folder.join("server.lua"),
            format!("{}\n{script}", crate::resources::tests::SEEN),
        )
        .unwrap();
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        Self {
            folder: root,
            server,
        }
    }

    fn host(&self) -> Host {
        let host = Host::with_world(
            self.folder.clone(),
            self.folder.join("framework.sqlite"),
            vec!["bank".into()],
            Some(std::sync::Arc::downgrade(&self.server.shared)),
        )
        .unwrap();
        assert!(host.failed.is_empty(), "{:?}", host.failed);
        host
    }

    fn set(&self, name: &str, value: &str) {
        self.server
            .shared
            .convars
            .write()
            .unwrap()
            .insert(name.into(), value.into());
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn player(id: u64, account: Option<&str>) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: Some(format!("romevi:{id}")),
        coords: Some([1.0, 2.0, 10.0]),
        admin: false,
        account: account.map(str::to_owned),
        dead: Some(false),
        health: Some(200.0),
    }
}

/// One turn of the host, after the script errors were checked.
fn turn(host: &mut Host) {
    let errors: Vec<String> = host.runtime.errors.iter().cloned().collect();
    assert!(errors.is_empty(), "{errors:#?}");
    host.outgoing();
}

fn run(host: &mut Host, line: &str) {
    host.console(line).unwrap();
    turn(host);
}

fn seen(host: &mut Host) -> Vec<Vec<Value>> {
    crate::resources::tests::seen(host)
}

const LIMIT: i64 = crate::world::money::MAX;

#[test]
fn players_money_changes_by_method_within_its_limits() {
    let fixture = Fixture::new(
        r#"
        local function r(ok, why) return ok and 'ok' or why end
        Command.Register('cash', function()
            local p = Player.Get(1)
            seen('start', p:GetCash(), p:GetBank())
            seen('add', r(p:AddCash(50)), p:GetCash())
            seen('past the limit', r(p:AddCash(2147483647)), p:GetCash())
            seen('at the limit', r(p:SetCash(2147483647)), p:GetCash())
            seen('one over', r(p:SetCash(2147483648)), r(p:AddCash(1)), p:GetCash())
            seen('far over', r(p:SetCash(1e300)), r(p:SetCash(math.huge)), p:GetCash())
            seen('invalid', r(p:SetCash(-1)), r(p:AddCash(1.5)), r(p:RemoveCash(0/0)), r(p:SetCash(-math.huge)))
            seen('too much', r(p:RemoveCash(2147483648)), r(p:SetCash(5)), r(p:RemoveCash(6)), p:GetCash())
            seen('remove', r(p:RemoveCash(5)), p:GetCash(), r(p:AddCash(2.0)), p:GetCash())
        end)
        Command.Register('bank', function()
            local p = Player.Get(1)
            seen('bank', r(p:SetBank(2147483647)), r(p:AddBank(1)), r(p:RemoveBank(2147483648)), p:GetBank())
            seen('emptied', r(p:RemoveBank(2147483647)), p:GetBank(), r(p:AddBank(300)), p:GetBank())
        end)
        Command.Register('moves', function()
            local p = Player.Get(1)
            p:SetCash(10)
            p:SetBank(2147483640)
            seen('deposit', r(p:Deposit(11)), r(p:Deposit(8)), r(p:Deposit(7)), p:GetCash(), p:GetBank())
            seen('withdraw', r(p:Withdraw(2147483648)), r(p:Withdraw(7)), p:GetCash(), p:GetBank())
            p:SetCash(2147483647)
            seen('full', r(p:Withdraw(1)), p:GetCash(), p:GetBank())
        end)
        Command.Register('others', function()
            local none = Player.Get(2)
            seen('no account', none:GetCash(), none:GetBank(), r(none:AddCash(5)), r(none:Deposit(1)))
            seen('invalid first', r(none:AddCash(-5)))
        end)
        local kept
        Command.Register('keep', function() kept = Player.Get(1) end)
        Command.Register('gone', function()
            seen('gone', kept:GetCash(), r(kept:AddCash(5)), r(kept:Withdraw(1)), kept:IsConnected())
        end)
        Command.Register('wrong', function()
            seen('wrong', pcall(Player.Get(1).AddCash, Player.Get(1), 'lots'))
        end)
        "#,
    );
    fixture.set("money_start_cash", "100");
    fixture.set("money_start_bank", "250");
    let mut host = fixture.host();
    host.players(vec![player(1, Some("acc1")), player(2, None)]);
    turn(&mut host);
    run(&mut host, "cash");
    let max = json!(LIMIT);
    let rows = |rows: &[&[Value]]| -> Vec<Vec<Value>> { rows.iter().map(|r| r.to_vec()).collect() };
    let (ok, limit, invalid, short) = (
        json!("ok"),
        json!("limit"),
        json!("invalid"),
        json!("not-enough"),
    );
    assert_eq!(
        seen(&mut host),
        rows(&[
            &[json!("start"), json!(100), json!(250)],
            &[json!("add"), ok.clone(), json!(150)],
            &[json!("past the limit"), limit.clone(), json!(150)],
            &[json!("at the limit"), ok.clone(), max.clone()],
            &[json!("one over"), limit.clone(), limit.clone(), max.clone()],
            &[json!("far over"), limit.clone(), limit.clone(), max.clone()],
            &[
                json!("invalid"),
                invalid.clone(),
                invalid.clone(),
                invalid.clone(),
                invalid.clone()
            ],
            &[
                json!("too much"),
                short.clone(),
                ok.clone(),
                short.clone(),
                json!(5)
            ],
            &[json!("remove"), ok.clone(), json!(0), ok.clone(), json!(2)],
        ])
    );
    run(&mut host, "bank");
    assert_eq!(
        seen(&mut host),
        rows(&[
            &[
                json!("bank"),
                ok.clone(),
                limit.clone(),
                short.clone(),
                max.clone()
            ],
            &[
                json!("emptied"),
                ok.clone(),
                json!(0),
                ok.clone(),
                json!(300)
            ],
        ])
    );
    run(&mut host, "moves");
    assert_eq!(
        seen(&mut host),
        rows(&[
            &[
                json!("deposit"),
                short.clone(),
                limit.clone(),
                ok.clone(),
                json!(3),
                max.clone()
            ],
            &[
                json!("withdraw"),
                short.clone(),
                ok.clone(),
                json!(10),
                json!(LIMIT - 7)
            ],
            &[json!("full"), limit.clone(), max.clone(), json!(LIMIT - 7)],
        ])
    );
    run(&mut host, "others");
    let account = json!("no-account");
    assert_eq!(
        seen(&mut host),
        rows(&[
            &[
                json!("no account"),
                json!(0),
                json!(0),
                account.clone(),
                account.clone()
            ],
            &[json!("invalid first"), account.clone()],
        ])
    );
    // Gone: nothing changes, nothing raises.
    run(&mut host, "keep");
    host.players(vec![player(2, None)]);
    turn(&mut host);
    run(&mut host, "gone");
    let gone = json!("gone");
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("gone"),
            json!(0),
            gone.clone(),
            gone,
            json!(false)
        ]]
    );
    host.players(vec![player(1, Some("acc1"))]);
    turn(&mut host);
    run(&mut host, "wrong");
    let wrong = seen(&mut host);
    assert_eq!(
        wrong[0][1],
        json!(false),
        "a string is a mistake in the script"
    );
    assert!(
        wrong[0][2]
            .as_str()
            .is_some_and(|why| why.contains("amount"))
    );
    // What the methods did is the server's: in its database, by the account.
    assert_eq!(
        fixture.server.shared.money().balances("acc1").unwrap(),
        Some(Balances {
            cash: LIMIT,
            bank: LIMIT - 7
        })
    );
}

#[test]
fn accounts_that_are_not_here_are_read_and_set_by_function() {
    let fixture = Fixture::new(
        r#"
        local function r(ok, why) return ok and 'ok' or why end
        Command.Register('accounts', function()
            seen('never seen', Player.GetMoney('account:someone-else'))
            seen('set', Player.SetMoney('account:someone-else', 70, 2147483647))
            local money = Player.GetMoney('someone-else')
            seen('read', money.cash, money.bank)
            seen('refused', r(Player.SetMoney('someone-else', 2147483648, 0)), r(Player.SetMoney('someone-else', 1, -1)))
            seen('kept', Player.GetMoney('someone-else').cash)
            seen('player', Player.GetMoney('acc1'))
            Player.Get(1):GetCash()
            seen('player seen', Player.GetMoney('account:acc1').cash)
            seen('bad account', pcall(Player.GetMoney, 'not an account'), pcall(Player.SetMoney, '', 1, 1))
            seen('bad amount', pcall(Player.SetMoney, 'x', 'one', 1))
        end)
        "#,
    );
    fixture.set("money_start_cash", "40");
    let mut host = fixture.host();
    host.players(vec![player(1, Some("acc1"))]);
    turn(&mut host);
    run(&mut host, "accounts");
    let found = seen(&mut host);
    assert_eq!(found[0], [json!("never seen"), Value::Null]);
    assert_eq!(found[1], [json!("set"), json!(true), Value::Null]);
    assert_eq!(found[2], [json!("read"), json!(70), json!(LIMIT)]);
    assert_eq!(
        found[3],
        [json!("refused"), json!("limit"), json!("invalid")]
    );
    assert_eq!(found[4], [json!("kept"), json!(70)]);
    assert_eq!(found[5], [json!("player"), Value::Null], "not seen yet");
    assert_eq!(found[6], [json!("player seen"), json!(40)]);
    // A call that is not the last argument gives its first result only: both pcalls failed.
    assert_eq!(found[7][1], json!(false));
    assert_eq!(found[7][2], json!(false));
    assert_eq!(found[8][1], json!(false));
}

#[test]
fn changes_are_heard_with_their_cause() {
    let fixture = Fixture::new(
        r#"
        Player.OnMoneyChanged(function(player, change)
            seen('changed', player.Id, change.account, change.old, change.new, change.cause)
        end)
        Command.Register('pay', function()
            local p = Player.Get(1)
            p:AddCash(10)
            seen('paid', p:GetCash())
            p:Deposit(4)
            p:AddCash(0)
            p:RemoveCash(100)
            Player.SetMoney('acc1', 1, 2)
            Player.SetMoney('elsewhere', 5, 5)
        end)
        "#,
    );
    let mut host = fixture.host();
    host.players(vec![player(1, Some("acc1"))]);
    turn(&mut host);
    run(&mut host, "pay");
    let changed = |purse: &str, old: i64, new: i64, cause: &str| {
        vec![
            json!("changed"),
            json!(1),
            json!(purse),
            json!(old),
            json!(new),
            json!(cause),
        ]
    };
    assert_eq!(
        seen(&mut host),
        [
            // Heard after the call that made it, not in the middle of it.
            vec![json!("paid"), json!(10)],
            changed("cash", 0, 10, "script"),
            changed("cash", 10, 6, "script"),
            changed("bank", 0, 4, "script"),
            changed("cash", 6, 1, "script"),
            changed("bank", 4, 2, "script"),
        ]
    );
    // The console's money is heard as the console's.
    let shared = &fixture.server.shared;
    let (member, _) = shared
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    assert_eq!(member.id.get(), 1);
    shared
        .lobby
        .lock()
        .unwrap()
        .seats
        .get_mut(&member.id)
        .unwrap()
        .account = Some("acc1".into());
    crate::console::execute(shared, "money 1 bank add 98");
    turn(&mut host);
    assert_eq!(seen(&mut host), [changed("bank", 2, 100, "console")]);
    drop(member);
}

#[test]
fn a_handler_may_refuse_a_change_the_game_made() {
    let fixture = Fixture::new(
        r#"
        Player.OnMoneyChanging(function(player, change)
            seen('asked', player.Id, change.account, change.old, change.new, change.cause)
            if change.cause == 'gain' and change.new - change.old > 100 then return false end
        end)
        Player.OnMoneyChanging(function(player, change)
            seen('also asked', change.account)
        end)
        "#,
    );
    let mut host = fixture.host();
    host.players(vec![player(1, Some("acc1"))]);
    turn(&mut host);
    let shared = std::sync::Arc::clone(&fixture.server.shared);
    let propose = |host: &mut Host, change: Change, cause: Cause| {
        let proposal = Proposal {
            player: 1,
            account: "acc1".into(),
            change,
            cause,
            event: None,
            fill_up: None,
        };
        let answer = host.money_asked(&proposal);
        turn(host);
        (!answer.refused, shared.settle_money(proposal, answer))
    };
    // A big gain is refused: the server's balance stays.
    let (allowed, settled) = propose(&mut host, Change::Add(Purse::Cash, 500), Cause::Gain);
    assert!(!allowed);
    assert_eq!(settled, Err(crate::world::money::Refusal::Refused));
    assert_eq!(
        seen(&mut host),
        [
            vec![
                json!("asked"),
                json!(1),
                json!("cash"),
                json!(0),
                json!(500),
                json!("gain")
            ],
            vec![json!("also asked"), json!("cash")],
        ]
    );
    assert_eq!(shared.money().balances("acc1").unwrap().unwrap().cash, 0);
    // A small one is made, and heard as made.
    let (allowed, settled) = propose(&mut host, Change::Add(Purse::Cash, 60), Cause::Gain);
    assert!(allowed);
    assert_eq!(settled.unwrap().1.cash, 60);
    // A transfer asks once for each balance.
    let (allowed, _) = propose(&mut host, Change::Deposit(20), Cause::Transfer);
    assert!(allowed);
    turn(&mut host);
    let asked: Vec<_> = seen(&mut host)
        .into_iter()
        .filter(|values| values[0] == "asked")
        .map(|values| (values[2].clone(), values[5].clone()))
        .collect();
    assert_eq!(
        asked,
        [
            (json!("cash"), json!("gain")),
            (json!("cash"), json!("transfer")),
            (json!("bank"), json!("transfer")),
        ]
    );
    // One the server refuses anyway is not put to the resources.
    let (allowed, settled) = propose(&mut host, Change::Remove(Purse::Bank, 21), Cause::Spend);
    assert!(allowed);
    assert_eq!(settled, Err(crate::world::money::Refusal::NotEnough));
    assert!(seen(&mut host).is_empty());
}

#[test]
fn players_allowed_command_money_run_it() {
    let fixture = Fixture::new(
        r#"
        Command.OnReply(function(player, text) seen('reply', player.Id, text) end)
        "#,
    );
    let shared = &fixture.server.shared;
    let (member, _) = shared
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    shared
        .lobby
        .lock()
        .unwrap()
        .seats
        .get_mut(&member.id)
        .unwrap()
        .account = Some("acc1".into());
    let mut host = fixture.host();
    host.players(vec![player(1, Some("acc1"))]);
    turn(&mut host);
    host.player_command(1, "/money 1 cash add 5");
    turn(&mut host);
    let replies = seen(&mut host);
    assert_eq!(replies.len(), 1);
    assert_ne!(
        replies[0][2],
        json!("p1 · #1: cash $5 (was $0)"),
        "not allowed"
    );
    assert_eq!(shared.money().balances("acc1").unwrap(), None);
    host.runtime
        .permissions()
        .write()
        .unwrap()
        .apply(
            &romevi_script::ace::Change::parse("add_ace player.1 command.money allow")
                .unwrap()
                .unwrap(),
        )
        .unwrap();
    host.player_command(1, "/money 1 cash add 5");
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("reply"),
            json!(1),
            json!("p1 · #1: cash $5 (was $0)")
        ]]
    );
    host.player_command(1, "/money 1 cash remove 6");
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("reply"),
            json!(1),
            json!("p1 · #1 has only $5 cash; nothing was taken")
        ]]
    );
    drop(member);
}

#[test]
fn a_handler_that_returns_true_agrees_and_silence_does_not() {
    let fixture = Fixture::new(
        r#"
        Player.OnMoneyChanging(function(player, change)
            if change.new - change.old == 10 then return true end
        end)
        "#,
    );
    let mut host = fixture.host();
    host.players(vec![player(1, Some("acc1"))]);
    turn(&mut host);
    let mut answer = |amount| {
        let proposal = Proposal {
            player: 1,
            account: "acc1".into(),
            change: Change::Add(Purse::Cash, amount),
            cause: Cause::Gain,
            event: None,
            fill_up: None,
        };
        let answer = host.money_asked(&proposal);
        (answer.refused, answer.agreed)
    };
    assert_eq!(answer(10), (false, true));
    assert_eq!(answer(20), (false, false));
}

#[test]
fn with_money_off_nothing_is_read_changed_or_heard_and_the_balances_stay() {
    let fixture = Fixture::new(
        r#"
        local function r(ok, why) return ok and 'ok' or why end
        Player.OnMoneyChanged(function(player, change) seen('changed', change.account) end)
        Player.OnMoneyChanging(function(player, change) seen('asked', change.account) end)
        Command.Register('again', function()
            local p = Player.Get(1)
            seen('again', r(p:AddCash(5)), p:GetCash(), p:GetBank())
        end)
        Command.Register('money', function()
            local p = Player.Get(1)
            seen('read', p:GetCash(), p:GetBank(), Player.GetMoney(p.Account))
            seen('changes', r(p:AddCash(5)), r(p:SetBank(5)), r(p:Deposit(1)), r(p:Withdraw(1)),
                r(Player.SetMoney(p.Account, 1, 1)), r(p:AddCash(-1)))
        end)
        "#,
    );
    fixture.set("money_start_cash", "100");
    let shared = std::sync::Arc::clone(&fixture.server.shared);
    shared
        .money()
        .change(
            "acc1",
            Some(Balances { cash: 0, bank: 0 }),
            Change::Set(Purse::Bank, 700),
            Cause::Console,
        )
        .unwrap();
    shared.money().take_changed();
    fixture.set("money_enabled", "off");
    let mut host = fixture.host();
    host.players(vec![player(1, Some("acc1")), player(2, Some("acc2"))]);
    turn(&mut host);
    // Not first seen: no start amounts.
    shared.money_seen("acc2");
    assert_eq!(shared.money().balances("acc2").unwrap(), None);
    run(&mut host, "money");
    let unsupported = json!("unsupported");
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("read"), json!(0), json!(0), Value::Null],
            vec![
                json!("changes"),
                unsupported.clone(),
                unsupported.clone(),
                unsupported.clone(),
                unsupported.clone(),
                unsupported.clone(),
                unsupported.clone()
            ],
        ]
    );
    // The game's own change is refused without asking anyone.
    shared.money_proposed(Proposal {
        player: 1,
        account: "acc1".into(),
        change: Change::Add(Purse::Cash, 40),
        cause: Cause::Gain,
        event: None,
        fill_up: None,
    });
    turn(&mut host);
    assert!(seen(&mut host).is_empty());
    // The money HUD is off in every game, whatever was set.
    fixture.set("money_hud", "on");
    assert_eq!(shared.features().switch("money_hud"), Some(false));
    // The console says why.
    assert_eq!(
        crate::app::money::command(&shared, &["1"], "a test"),
        Err("Money is off on this server (set money_enabled on).".to_owned())
    );
    // Back on, the balances are as they were.
    fixture.set("money_enabled", "on");
    assert_eq!(shared.features().switch("money_hud"), Some(true));
    assert_eq!(
        shared.money().balances("acc1").unwrap(),
        Some(Balances { cash: 0, bank: 700 })
    );
    assert!(shared.money().take_changed().is_empty());
    // The methods work again, and an account first seen now gets the start amounts.
    run(&mut host, "again");
    let found = seen(&mut host);
    assert_eq!(
        found[0],
        [json!("again"), json!("ok"), json!(5), json!(700)]
    );
    shared.money_seen("acc2");
    assert_eq!(
        shared.money().balances("acc2").unwrap(),
        Some(Balances { cash: 100, bank: 0 })
    );
}
