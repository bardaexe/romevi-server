//! Discord presence set by server scripts (presence.rs).
use romevi_script::{Runtime, ScriptPlayer, Side};
use romevi_session::resource::{self, cache::CachedResource};
use std::collections::BTreeMap;

fn server(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        ("manifest.lua".into(), b"script 'main.lua'".to_vec()),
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
        Discord.SetDefaultPresence({
            appId = "123456789012345678",
            details = "Vice Nights RP",
            state = "In the city",
            largeImage = "logo",
            largeText = "Vice Nights",
            buttons = { { label = "Join our Discord", url = "https://discord.gg/vice" } },
        })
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
        Event.On('jobs:duty', function(id)
            Discord.SetPresence(Player.Get(id), { state = "On duty", smallImage = "cop", smallText = "Police" })
        end)
    "#,
            ),
            None,
        )
        .unwrap();
    // A running resource is told of the players; then it sets player 2's own.
    runtime.set_players(&[player(1), player(2)]);
    runtime.fire("event jobs:duty", &[serde_json::json!(2)]);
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
fn a_new_table_replaces_the_old_empty_text_clears_and_clear_takes_only_its_own() {
    let mut runtime = Runtime::new(Side::Server);
    runtime.set_players(&[player(3)]);
    runtime
        .start(
            &server(
                "hud",
                r#"
        Event.On('hud:go', function()
            Discord.SetPresence(3, { state = "Fishing", largeText = "Rod" })
            Discord.SetPresence(3, { state = "", details = "At the pier" })
        end)
    "#,
            ),
            None,
        )
        .unwrap();
    runtime.set_players(&[player(3)]);
    runtime.fire("event hud:go", &[]);
    let presence = runtime.presence(3).unwrap();
    assert_eq!(
        (presence.state.as_deref(), presence.large_text.as_deref()),
        (None, None)
    );
    assert_eq!(presence.details.as_deref(), Some("At the pier"));
    runtime
        .start(
            &server(
                "hud2",
                r#"Event.On('hud2:go', function()
                    assert(Discord.SetPresence(3, { details = "" }) and Discord.ClearPresence(3))
                end)"#,
            ),
            None,
        )
        .unwrap();
    runtime.set_players(&[player(3)]);
    runtime.fire("event hud2:go", &[]);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    assert_eq!(
        runtime.presence(3).unwrap().details.as_deref(),
        Some("At the pier")
    );
}

#[test]
fn values_that_break_discords_rules_raise_an_error() {
    for (name, script) in [
        ("short", r#"Discord.SetPresence(1, { state = "x" })"#),
        (
            "long",
            r#"Discord.SetPresence(1, { state = string.rep("x", 129) })"#,
        ),
        ("app", r#"Discord.SetDefaultPresence({ appId = "my-app" })"#),
        (
            "image",
            r#"Discord.SetDefaultPresence({ largeImage = "not a key" })"#,
        ),
        (
            "http",
            r#"Discord.SetDefaultPresence({ buttons = { { label = "Site", url = "http://example.com" } } })"#,
        ),
        (
            "index",
            r#"local b = { label = "Site", url = "https://example.com" }
               Discord.SetDefaultPresence({ buttons = { b, b, b } })"#,
        ),
        (
            "half",
            r#"Discord.SetDefaultPresence({ buttons = { { label = "Site" } } })"#,
        ),
        (
            "target",
            r#"Discord.SetPresence(0, { state = "Downtown" })"#,
        ),
    ] {
        let mut runtime = Runtime::new(Side::Server);
        let error = runtime
            .start(&server(name, script), None)
            .expect_err(name)
            .to_string();
        assert!(
            error.contains("Discord.SetPresence") || error.contains("Discord.SetDefaultPresence"),
            "{name}: {error}"
        );
    }
}

// phase 6: delete with the old API (client scripts go as a whole)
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
