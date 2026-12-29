// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use std::sync::mpsc;

fn server() -> crate::Server {
    crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

fn tool() -> Operator {
    Operator::new("a test", Way::Rcon)
}

#[test]
fn a_line_is_answered_with_what_the_console_would_show() {
    let server = server();
    let operate = server.operate();
    let said = operate.run(&tool(), "sv_hostname My server");
    assert!(said.ok, "{said:?}");
    assert_eq!(operate.status().unwrap().name, "My server");
    assert_eq!(operate.status().unwrap().slots, 4);
    let status = operate.run(&tool(), "/status");
    assert!(status.lines.iter().any(|line| line.contains("My server")));
    assert!(status.lines.iter().all(|line| !line.contains('\x1b')));
    let wrong = operate.run(&tool(), "statsu");
    assert!(!wrong.ok);
    assert!(wrong.lines[0].contains("did you mean status"), "{wrong:?}");
    let none = operate.run(&tool(), "start hud");
    assert!(!none.ok && none.lines[0].contains("not running"));
}

#[test]
fn only_one_plain_line_runs() {
    let operate = server().operate();
    let two = "sv_hostname One\nsv_hostname Two";
    assert_eq!(
        operate.run(&tool(), two),
        Answer::refused("the server is closing")
    );
    let server = server();
    let operate = server.operate();
    assert!(!operate.run(&tool(), two).ok);
    assert!(!operate.run(&tool(), &"x".repeat(LONGEST_LINE + 1)).ok);
    let named = Operator::new("Ana\n12:00  rcon  Bo", Way::Panel);
    assert_eq!(named.who(), "Ana12:00  rcon  Bo");
}

#[test]
fn quit_closes_once_the_answer_is_on_its_way() {
    let server = server();
    let (send, closed) = mpsc::channel();
    let quit: super::super::Quit = Arc::new(move |why: &str| {
        let _ = send.send(why.to_owned());
    });
    let _ = server.shared.operators.quit.set(quit);
    let operate = server.operate();
    assert!(operate.run(&tool(), "quit").closes);
    assert!(closed.try_recv().is_err(), "not before the answer went out");
    operate.close();
    assert_eq!(closed.recv().unwrap(), "quit");
}

#[test]
fn a_secret_s_value_is_left_out_of_what_is_written_down() {
    let server = server();
    let shared = &server.shared;
    shared.hide_variable("db");
    assert_eq!(
        unveiled(shared, "set greeting hello you"),
        "set greeting hello you"
    );
    for line in [
        "set db mysql://me:pw@host",
        "SETS bot_token abc",
        "/set api_key abc",
    ] {
        let written = unveiled(shared, line);
        assert!(written.ends_with("(hidden)"), "{written}");
    }
}
