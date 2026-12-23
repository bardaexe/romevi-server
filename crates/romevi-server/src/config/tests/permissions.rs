// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `[permissions.<principal>]`.
use super::*;

#[test]
fn a_principal_s_table_says_who_is_in_it_and_what_it_may_do() {
    let settings = read_one(
        "[permissions.group.admin]\nmembers = [\"identifier.account:3f2a\"]\n\
         [permissions.group.mod]\ninherits = [\"group.helper\"]\nmembers = [\"group.admin\"]\n\
         allow = [\"command.kick\", \"Command.Ban\"]\ndeny = [\"command.quit\"]\n\
         [permissions.group.helper]\nallow = [\"help.answer\"]\n\
         [permissions.resource.ox_lib]\nallow = [\"command.add_principal\"]\n\
         [permissions.identifier.\"account:9c1d\"]\nallow = [\"garage.admin\"]\n\
         [permissions.\"group.vip\"]\nallow = [\"queue.skip\"]",
    );
    let permissions = &settings.permissions;
    let may = |principal: &str, object: &str| permissions.allowed(&strings(&[principal]), object);
    let account = "identifier.account:3f2a";
    assert!(permissions.member(&strings(&[account]), "group.admin"));
    // group.admin may run every command, and what group.mod is denied counts for it.
    assert!(may(account, "command.restart") && may(account, "help.answer"));
    assert!(!may(account, "command.quit"), "a deny wins");
    assert!(may("group.mod", "command.ban"), "any case");
    assert!(may("resource.ox_lib", "command.add_principal"));
    assert!(!may("resource.ox_lib", "command.kick"));
    assert!(may("identifier.account:9c1d", "garage.admin"));
    assert!(may("group.vip", "queue.skip"));
}

#[test]
fn a_wrong_principal_or_list_is_said_where_it_is() {
    for (text, place, wanted) in [
        (
            "[permissions]\nallow = [\"command\"]",
            "1:1",
            "these lists belong to a principal",
        ),
        (
            "[permissions.admin]\nallow = [\"command\"]",
            "1:1",
            "`admin` is not a principal",
        ),
        (
            "[permissions.group.mod]\nalow = [\"command\"]",
            "2:1",
            "a principal has no key alow; it takes members, inherits, allow and deny; did you mean allow?",
        ),
        (
            "[permissions.group.mod]\nallow = \"command\"",
            "2:9",
            "allow takes a list of names in quotes, not text",
        ),
        (
            "[permissions.group.mod]\nmembers = [\"group.a\", \"account:3f2a\"]",
            "2:23",
            "`account:3f2a` is not a principal",
        ),
        (
            "[permissions.group.mod]\ninherits = [\"group.mod\"]",
            "2:13",
            "group.mod cannot inherit from itself",
        ),
        (
            "[permissions.group.mod]\ndeny = [\"command..kick\"]",
            "2:9",
            "is not an object",
        ),
    ] {
        let problems = problems_of(text);
        assert_eq!(problems.len(), 1, "{problems:?}");
        let line = &problems[0];
        assert!(
            line.starts_with(&format!("server.toml:{place}: ")) && line.contains(wanted),
            "{line}"
        );
    }
}

#[test]
fn a_change_on_the_console_says_what_keeps_it() {
    let change = |line: &str| to_keep(&romevi_script::ace::Change::parse(line).unwrap().unwrap());
    assert_eq!(
        change("add_principal identifier.account:3f2a group.admin"),
        "add \"identifier.account:3f2a\" to members under [permissions.group.admin] in permissions.toml"
    );
    assert_eq!(
        change("remove_ace identifier.account:3f2a command.kick deny"),
        "take \"command.kick\" out of deny under [permissions.identifier.\"account:3f2a\"] in permissions.toml"
    );
}
