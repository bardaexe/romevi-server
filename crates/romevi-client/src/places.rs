//! What exists in this game, as the server's owner set it (`romevi:features`,
//! [`romevi_session::features`]): the map, the places, the game's activities and street events.
//! Logged as they arrive; each takes effect when it is released.
//!
//! An older server sends no features: then nothing here changes the game.

use romevi_session::features::Features;

/// From the session thread, after a synchronisation: say what changed.
pub(crate) fn received(before: Option<&Features>, now: Option<&Features>) {
    let Some(now) = now else {
        return;
    };
    if before.is_some_and(|before| before.same_settings(now)) {
        return;
    }
    tracing::info!("{}", describe(now));
}

/// One line for the log: every switch the server sent.
fn describe(features: &Features) -> String {
    let on_off = |on: bool| if on { "on" } else { "off" };
    let list = |on: bool| {
        let names: Vec<&str> = features
            .places
            .iter()
            .filter(|(_, value)| **value == on)
            .map(|(name, _)| name.as_str())
            .collect();
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    };
    format!(
        "the server's features: map_revealed {}, map_idle_entry {}, activities {}, world_events {}; places on: {}; places off: {}",
        on_off(features.map_revealed),
        on_off(features.map_idle_entry),
        on_off(features.activities),
        on_off(features.world_events),
        list(true),
        list(false),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn features(revealed: bool, idle: bool) -> Features {
        Features::parse(&json!({
            "schema": 1, "revision": 1, "mapRevealed": revealed, "mapIdleEntry": idle,
            "places": {"gun_shops": true, "real_estate": false, "banks": true}
        }))
        .unwrap()
    }

    #[test]
    fn the_log_line_names_every_switch() {
        let line = describe(&features(true, false));
        assert!(line.contains("map_revealed on"), "{line}");
        assert!(line.contains("map_idle_entry off"), "{line}");
        assert!(line.contains("places on: banks, gun_shops"), "{line}");
        assert!(line.contains("places off: real_estate"), "{line}");
        assert!(line.contains("activities off") && line.contains("world_events off"));
    }
}
