// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_session::action;

use crate::platform::telemetry::{
    Entity, Record, act, actions, consent_answer, off, player_allows,
};

use super::send::{MAX_SPAN_MS, split, token_server};
use super::write::{Header, batch, parse_uuid, uuid};

#[test]
fn a_batch_is_byte_for_byte_the_portal_s_example() {
    let header = Header {
        server: parse_uuid("0193b7d2-4c1e-7a00-8f00-00000000beef").unwrap(),
        session: parse_uuid("6f1c2a9e-0d3b-4a7e-9c55-1b2d3e4f5a6b").unwrap(),
        sequence: 3,
        build: 12,
        joined_unix_ms: 1_765_620_000_000 - 180_000,
    };
    let records = [
        (
            180_000,
            Record::Position {
                at: [100.0, -200.0, 30.5],
                heading: 180.0,
            },
        ),
        (
            180_120,
            Record::Shot {
                weapon: 0x1B06_D571,
                origin: [100.0, -200.0, 31.5],
                direction: [0.6, 0.8, 0.0],
            },
        ),
    ];
    let bytes = batch(&header, &records);
    // The example lists one player with an account; the game knows no accounts yet, so
    // its batch lists none: the same bytes without the 20 of the player.
    let example = "52 56 54 4d 01 00 00 00 01 93 b7 d2 4c 1e 7a 00 \
        8f 00 00 00 00 00 be ef 6f 1c 2a 9e 0d 3b 4a 7e \
        9c 55 1b 2d 3e 4f 5a 6b 03 00 00 00 0c 00 00 00 \
        00 25 27 17 9b 01 00 00 20 bf 02 00 00 00 00 00 \
        02 00 00 00 00 00 00 00 \
        01 00 00 00 00 00 00 c8 42 00 00 48 c3 00 00 f4 41 00 00 34 43 \
        03 78 00 00 00 71 d5 06 1b 00 00 c8 42 00 00 48 c3 00 00 fc 41 \
        9a 99 19 3f cd cc 4c 3f 00 00 00 00";
    let expected: Vec<u8> = example
        .split_whitespace()
        .map(|b| u8::from_str_radix(b, 16).unwrap())
        .collect();
    assert_eq!(bytes, expected);
    assert_eq!(bytes.len(), 146 - 20);
}

#[test]
fn records_the_portal_would_refuse_are_not_kept_and_actions_are_edges() {
    assert!(
        !Record::Shot {
            weapon: 1,
            origin: [0.0; 3],
            direction: [2.0, 0.0, 0.0],
        }
        .valid()
    );
    assert!(
        !Record::Position {
            at: [200_000.0, 0.0, 0.0],
            heading: 0.0,
        }
        .valid()
    );
    let started = actions(0, action::AIMING | action::SHOOTING, 7);
    assert_eq!(started.len(), 2);
    assert_eq!(
        actions(action::AIMING, 0, 7),
        [Record::Action {
            action: act::AIM_STOP,
            weapon: 7,
            entity: Entity::None,
            arg: 0
        }]
    );
    assert!(actions(action::AIMING, action::AIMING, 7).is_empty());
}

#[test]
fn the_player_and_the_server_must_both_allow_it() {
    // The launcher's variable: only an explicit no declines; none is an older launcher.
    assert!(player_allows(None));
    assert!(player_allows(Some("1")));
    for no in ["0", "off", "false", " 0 "] {
        assert!(!player_allows(Some(no)), "{no}");
    }
    // The launcher's live answer.
    assert_eq!(
        consent_answer(&serde_json::json!({"telemetry": false})),
        Some(false)
    );
    assert_eq!(
        consent_answer(&serde_json::json!({"telemetry": true})),
        Some(true)
    );
    assert_eq!(consent_answer(&serde_json::Value::Null), None);
    // On only when nobody said no; the server not heard from yet is not a no (recording
    // waits for it in `allowed`).
    assert!(!off(false, true, Some(true)));
    assert!(!off(false, true, None));
    assert!(off(false, false, Some(true)));
    assert!(off(false, false, None));
    assert!(off(false, true, Some(false)));
    assert!(off(true, true, Some(true)));
}

#[test]
fn the_token_names_its_server_and_batches_stay_within_the_portal_s_limits() {
    use base64::Engine as _;
    let claims = serde_json::json!({"srv": "0193b7d2-4c1e-7a00-8f00-00000000beef", "sub": "x"});
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(serde_json::to_vec(&claims).unwrap());
    assert_eq!(
        token_server(&format!("head.{payload}.sig")),
        parse_uuid("0193b7d2-4c1e-7a00-8f00-00000000beef")
    );
    assert_eq!(token_server("nonsense"), None);
    let id = uuid();
    assert_eq!((id[6] >> 4, id[8] >> 6), (4, 2));
    let spread = vec![
        (
            0,
            Record::Position {
                at: [0.0; 3],
                heading: 0.0,
            },
        ),
        (
            MAX_SPAN_MS + 1,
            Record::Position {
                at: [0.0; 3],
                heading: 0.0,
            },
        ),
    ];
    assert_eq!(split(spread).len(), 2);
}
