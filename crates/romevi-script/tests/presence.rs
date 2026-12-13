//! Discord presence set by server scripts (presence.rs).
use romevi_script::{Runtime, ScriptPlayer, Side};
use romevi_session::resource::{self, cache::CachedResource};
use std::collections::BTreeMap;

fn server(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        ("manifest.lua".into(), b"server_script 'main.lua'".to_vec()),
        ("main.lua".into(), script.as_bytes().to_vec()),
    ]);
    CachedResource {
        info: resource::ResourceInfo {
            name: name.into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    }
}

fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: None,
        coords: None,
        dead: None,
        admin: false,
        account: None,
        health: None,
    }
}

#[test]
fn everyones_presence_then_the_players_own_across_resources() {
    let mut runtime = Runtime::new(Side::Server);
    runtime.set_players(&[player(1), player(2)]);
    runtime
        .start(
            &server(
                "a-base",
                r#"
        SetDiscordAppId(-1, "123456789012345678")
        SetDiscordRichPresenceDetails(-1, "Vice Nights RP")
        SetRichPresence(-1, "In the city")
        SetDiscordRichPresenceAsset(-1, "logo")
        SetDiscordRichPresenceAssetText(-1, "Vice Nights")
        SetDiscordRichPresenceAction(-1, 0, "Join our Discord", "https://discord.gg/vice")
    "#,
            ),
            None,
        )
        .unwrap();
    runtime
        .start(
            &server(
                "b-jobs",
                r#"
        SetRichPresence(2, "On duty")
        SetDiscordRichPresenceAssetSmall(2, "cop")
        SetDiscordRichPresenceAssetSmallText(2, "Police")
    "#,
            ),
            None,
        )
        .unwrap();
    runtime.set_players(&[player(1), player(2)]);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    let one = runtime.presence(1).unwrap().to_json();
    assert_eq!(
        one,
        serde_json::json!({
            "app_id": "123456789012345678",
            "details": "Vice Nights RP",
            "state": "In the city",
            "large_image": "logo",
            "large_text": "Vice Nights",
            "buttons": [{ "label": "Join our Discord", "url": "https://discord.gg/vice" }],
        })
    );
    let two = runtime.presence(2).unwrap();
    assert_eq!(two.state.as_deref(), Some("On duty"));
    assert_eq!(two.small_image.as_deref(), Some("cop"));
    assert_eq!(two.details.as_deref(), Some("Vice Nights RP"));

    // Player 2 leaves: their own presence goes; a stopped resource takes its presence with it.
    runtime.set_players(&[player(1)]);
    runtime.set_players(&[player(1), player(2)]);
    assert_eq!(
        runtime.presence(2).unwrap().state.as_deref(),
        Some("In the city")
    );
    runtime.stop("a-base").unwrap();
    assert_eq!(runtime.presence(1), None);
}

#[test]
fn nil_or_empty_clears_a_field_and_clear_removes_all() {
    let mut runtime = Runtime::new(Side::Server);
    runtime.set_players(&[player(3)]);
    runtime
        .start(
            &server(
                "hud",
                r#"
        SetRichPresence(3, "Fishing")
        SetDiscordRichPresenceDetails(3, "At the pier")
        SetRichPresence(3, nil)
    "#,
            ),
            None,
        )
        .unwrap();
    let presence = runtime.presence(3).unwrap();
    assert_eq!(presence.state, None);
    assert_eq!(presence.details.as_deref(), Some("At the pier"));
    runtime
        .start(
            &server(
                "hud2",
                r#"SetDiscordRichPresenceDetails(3, "") ClearDiscordRichPresence(3)"#,
            ),
            None,
        )
        .unwrap();
    assert_eq!(
        runtime.presence(3).unwrap().details.as_deref(),
        Some("At the pier")
    );
}

#[test]
fn values_that_break_discords_rules_raise_an_error() {
    for (name, script) in [
        ("short", r#"SetRichPresence(1, "x")"#),
        ("long", r#"SetRichPresence(1, string.rep("x", 129))"#),
        ("app", r#"SetDiscordAppId(-1, "my-app")"#),
        ("image", r#"SetDiscordRichPresenceAsset(-1, "not a key")"#),
        (
            "http",
            r#"SetDiscordRichPresenceAction(-1, 0, "Site", "http://example.com")"#,
        ),
        (
            "index",
            r#"SetDiscordRichPresenceAction(-1, 2, "Site", "https://example.com")"#,
        ),
        (
            "half",
            r#"SetDiscordRichPresenceAction(-1, 0, "Site", nil)"#,
        ),
        ("target", r#"SetRichPresence(0, "Downtown")"#),
    ] {
        let mut runtime = Runtime::new(Side::Server);
        let error = runtime
            .start(&server(name, script), None)
            .expect_err(name)
            .to_string();
        assert!(
            error.contains("SetRichPresence") || error.contains("SetDiscord"),
            "{name}: {error}"
        );
    }
}

#[test]
fn client_scripts_have_no_presence_functions() {
    let mut runtime = Runtime::new(Side::Client);
    let files = BTreeMap::from([
        (
            "manifest.lua".into(),
            b"client_script 'main.lua'\nlegacy_client_scripts 'yes'".to_vec(),
        ),
        (
            "main.lua".into(),
            b"assert(SetRichPresence == nil)".to_vec(),
        ),
    ]);
    let bundle = CachedResource {
        info: resource::ResourceInfo {
            name: "client".into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    };
    runtime.start(&bundle, None).unwrap();
}
