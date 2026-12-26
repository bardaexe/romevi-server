// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

const ACCOUNT: &str = "0193a2b4-0000-7000-8000-000000000077";

#[test]
fn an_answer_holds_the_three_fields_and_nothing_else_is_read() {
    let reply = json!({ "players": [
        { "account": ACCOUNT, "username": "autumn", "nickname": "~b~Leaf",
          "picture": "https://portal.example/a.png", "email": "a@b.c" },
        { "account": "b", "username": "", "nickname": "x" },
        { "username": "nobody" },
        7
    ] });
    let found = players(&reply);
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[ACCOUNT],
        Proved {
            username: "autumn".into(),
            nickname: "-b-Leaf".into(),
            avatar: Some("https://portal.example/a.png".into()),
        }
    );
    assert!(players(&json!({ "error": "x" })).is_empty());
}

#[test]
fn an_accounts_page_gives_the_same_with_its_picture_on_the_portal() {
    let page = json!({ "username": "autumn", "nickname": "Leaf~",
        "avatar_url": "/api/v1/public/avatars/1.png" });
    let names = from_page("https://portal.example", page).unwrap();
    assert_eq!(names.nickname, "Leaf-");
    assert_eq!(
        names.avatar.as_deref(),
        Some("https://portal.example/api/v1/public/avatars/1.png")
    );
    let none = json!({ "username": "autumn", "nickname": "Leaf", "avatar_url": null });
    assert_eq!(
        from_page("https://portal.example", none).unwrap().avatar,
        None
    );
}

#[test]
fn only_ids_of_the_portals_form_are_asked_for() {
    assert!(is_account(ACCOUNT));
    for odd in [
        "",
        "known-1",
        "0193a2b4-0000-7000-8000-00000000007g",
        "../../me",
    ] {
        assert!(!is_account(odd), "{odd}");
    }
}
