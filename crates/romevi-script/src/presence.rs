//! Discord Rich Presence that server scripts set for their players.
//!
//! The ROME VI launcher keeps the player's Discord up to date, and while they play here it hears
//! from this server every two seconds (the launcher lease). Those answers carry what the running
//! resources set, merged: everyone's layer (`-1`) first, then the player's own; across resources
//! in name order, a later one winning a field both set. Whatever is left unset stays ROME VI's
//! (the server's name, its player count, the time played, a "View server" button). A resource's
//! fields go when it stops, a player's when they leave.
//!
//! The functions keep FiveM's client names for familiarity, with the player first because they
//! run in server scripts: `SetRichPresence(source, "Downtown")`, `-1` for everyone. Each checks
//! Discord's limits and raises an error naming the one broken. Updates are cheap here; the
//! launcher sends a change to Discord at most once per 15 seconds, the latest one winning.

use crate::runtime::Resource;
use std::sync::Arc;

/// The target meaning every player, as `TriggerClientEvent` has it.
pub const EVERYONE: i64 = -1;
/// The most targets (players, or everyone) one resource keeps a presence for.
const TARGETS: usize = 256;

/// One presence: every field optional.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Presence {
    /// A Discord application of the server's own (its name shows as "Playing ..."); the large
    /// and small images then name that application's assets.
    pub app_id: Option<String>,
    /// The first line.
    pub details: Option<String>,
    /// The second line.
    pub state: Option<String>,
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
    /// Up to two buttons: a label and an https address.
    pub buttons: [Option<(String, String)>; 2],
}

impl Presence {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// `over`'s fields replace these where it sets them; its buttons replace both when it sets
    /// any.
    pub fn overlay(&mut self, over: &Presence) {
        let fields = [
            (&mut self.app_id, &over.app_id),
            (&mut self.details, &over.details),
            (&mut self.state, &over.state),
            (&mut self.large_image, &over.large_image),
            (&mut self.large_text, &over.large_text),
            (&mut self.small_image, &over.small_image),
            (&mut self.small_text, &over.small_text),
        ];
        for (mine, theirs) in fields {
            if theirs.is_some() {
                mine.clone_from(theirs);
            }
        }
        if over.buttons.iter().any(Option::is_some) {
            self.buttons.clone_from(&over.buttons);
        }
    }

    /// As the launcher reads it (`"presence"` in the lease's answers).
    pub fn to_json(&self) -> serde_json::Value {
        let mut value = serde_json::Map::new();
        let fields = [
            ("app_id", &self.app_id),
            ("details", &self.details),
            ("state", &self.state),
            ("large_image", &self.large_image),
            ("large_text", &self.large_text),
            ("small_image", &self.small_image),
            ("small_text", &self.small_text),
        ];
        for (key, field) in fields {
            if let Some(text) = field {
                value.insert(key.into(), text.clone().into());
            }
        }
        let buttons: Vec<_> = self
            .buttons
            .iter()
            .flatten()
            .map(|(label, url)| serde_json::json!({ "label": label, "url": url }))
            .collect();
        if !buttons.is_empty() {
            value.insert("buttons".into(), buttons.into());
        }
        value.into()
    }
}

/// Discord's limits, and a size that fits the lease's answer (the launcher checks the same).
pub mod rules {
    /// A Discord application ID: a snowflake, 17 to 20 digits.
    pub fn app_id(text: &str) -> Result<(), &'static str> {
        ((17..=20).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()))
            .then_some(())
            .ok_or("an application id is the 17 to 20 digits Discord shows")
    }

    /// A line or an image's text: 2 to 128 characters, at most 256 bytes, no control characters.
    pub fn text(text: &str) -> Result<(), &'static str> {
        let chars = text.chars().count();
        ((2..=128).contains(&chars) && text.len() <= 256 && !text.chars().any(char::is_control))
            .then_some(())
            .ok_or("a text is 2 to 128 characters without control characters")
    }

    /// An image: an asset key of the application, or an https address.
    pub fn image(text: &str) -> Result<(), &'static str> {
        let key = !text.is_empty()
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
        (text.len() <= 256 && (key || https(text)))
            .then_some(())
            .ok_or("an image is an asset key (letters, digits, _ - .) or an https address, at most 256 characters")
    }

    /// A button's label: 1 to 32 characters, at most 96 bytes, no control characters.
    pub fn label(text: &str) -> Result<(), &'static str> {
        let chars = text.chars().count();
        ((1..=32).contains(&chars) && text.len() <= 96 && !text.chars().any(char::is_control))
            .then_some(())
            .ok_or("a button's label is 1 to 32 characters")
    }

    /// A button's address: https, at most 512 characters.
    pub fn url(text: &str) -> Result<(), &'static str> {
        (text.len() <= 512 && https(text))
            .then_some(())
            .ok_or("a button's address starts with https:// and is at most 512 characters, without spaces or quotes")
    }

    fn https(text: &str) -> bool {
        text.strip_prefix("https://")
            .is_some_and(|rest| rest.len() > 2 && !rest.starts_with('/'))
            && text
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\\'))
    }
}

/// Which field a setter changes.
#[derive(Clone, Copy)]
enum Field {
    AppId,
    Details,
    State,
    LargeImage,
    LargeText,
    SmallImage,
    SmallText,
}

impl Field {
    fn check(self, text: &str) -> Result<(), &'static str> {
        match self {
            Field::AppId => rules::app_id(text),
            Field::LargeImage | Field::SmallImage => rules::image(text),
            _ => rules::text(text),
        }
    }

    fn of(self, presence: &mut Presence) -> &mut Option<String> {
        match self {
            Field::AppId => &mut presence.app_id,
            Field::Details => &mut presence.details,
            Field::State => &mut presence.state,
            Field::LargeImage => &mut presence.large_image,
            Field::LargeText => &mut presence.large_text,
            Field::SmallImage => &mut presence.small_image,
            Field::SmallText => &mut presence.small_text,
        }
    }
}

/// The player a function is for: `-1` (everyone) or a player's id.
fn target(player: i64, name: &str) -> mlua::Result<i64> {
    if player == EVERYONE || player > 0 {
        Ok(player)
    } else {
        Err(mlua::Error::runtime(format!(
            "{name}: the first argument is a player's id, or -1 for everyone"
        )))
    }
}

/// Text given to a setter: nil or "" clears the field.
fn given(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

/// Changes the resource's presence for `player` with `change`; an emptied one is dropped.
fn edit(
    resource: &Arc<std::sync::Mutex<crate::runtime::State>>,
    player: i64,
    change: impl FnOnce(&mut Presence),
) -> mlua::Result<()> {
    let mut state = resource
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))?;
    if state.presence.len() >= TARGETS && !state.presence.contains_key(&player) {
        return Err(mlua::Error::runtime("presence limit"));
    }
    let presence = state.presence.entry(player).or_default();
    change(presence);
    if presence.is_empty() {
        state.presence.remove(&player);
    }
    Ok(())
}

/// What a value is, in an error: `a number`, `a table`.
fn what(value: &mlua::Value) -> String {
    match value {
        mlua::Value::Integer(_) | mlua::Value::Number(_) => "a number".into(),
        other => format!("a {}", other.type_name()),
    }
}

/// A presence as `Discord.SetPresence` takes it: one table, its fields in the API's casing.
/// The table's keys are checked by `api/discord.lua`; here each value.
fn read(table: &mlua::Table) -> Result<Presence, String> {
    let mut presence = Presence::default();
    let text = |key: &str| -> Result<Option<String>, String> {
        match table
            .raw_get::<mlua::Value>(key)
            .map_err(|e| e.to_string())?
        {
            mlua::Value::Nil => Ok(None),
            mlua::Value::String(text) => Ok(given(Some(text.to_string_lossy()))),
            other => Err(format!("{key} is a string, not {}", what(&other))),
        }
    };
    for (key, field) in [
        ("appId", Field::AppId),
        ("details", Field::Details),
        ("state", Field::State),
        ("largeImage", Field::LargeImage),
        ("largeText", Field::LargeText),
        ("smallImage", Field::SmallImage),
        ("smallText", Field::SmallText),
    ] {
        if let Some(value) = text(key)? {
            field.check(&value).map_err(|why| format!("{key}: {why}"))?;
            *field.of(&mut presence) = Some(value);
        }
    }
    match table
        .raw_get::<mlua::Value>("buttons")
        .map_err(|e| e.to_string())?
    {
        mlua::Value::Nil => {}
        mlua::Value::Table(list) => {
            if list.raw_len() > 2 {
                return Err("buttons: at most two".into());
            }
            for (slot, button) in list.sequence_values::<mlua::Value>().enumerate() {
                let mlua::Value::Table(button) = button.map_err(|e| e.to_string())? else {
                    return Err("buttons: each is a table { label = ..., url = ... }".into());
                };
                let part = |key: &str| match button.raw_get::<mlua::Value>(key) {
                    Ok(mlua::Value::String(text)) => Ok(text.to_string_lossy().trim().to_owned()),
                    _ => Err(format!("buttons: each has a {key}, a string")),
                };
                let (label, url) = (part("label")?, part("url")?);
                rules::label(&label)
                    .and_then(|()| rules::url(&url))
                    .map_err(|why| format!("buttons: {why}"))?;
                presence.buttons[slot] = Some((label, url));
            }
        }
        other => {
            return Err(format!(
                "buttons is a list of up to two {{ label, url }}, not {}",
                what(&other)
            ));
        }
    }
    Ok(presence)
}

/// The primitive of `Discord` (`api/discord.lua`): `presence(target, table)` sets this
/// resource's presence for player `target` (-1: everyone), replacing what it set before; nil
/// removes it. Returns whether the player is here, and why the table is refused.
pub(crate) fn primitives(resource: &Resource, p: &mlua::Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    p.set(
        "presence",
        lua.create_function(move |_, (target, table): (i64, Option<mlua::Table>)| {
            let presence = match table.as_ref().map(read).transpose() {
                Ok(presence) => presence.unwrap_or_default(),
                Err(why) => return Ok((false, Some(why))),
            };
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if target != EVERYONE && !crate::nui::here(&state, target) {
                return Ok((false, None));
            }
            if presence.is_empty() {
                state.presence.remove(&target);
            } else {
                if state.presence.len() >= TARGETS && !state.presence.contains_key(&target) {
                    return Ok((
                        false,
                        Some(format!(
                            "a resource keeps presences for at most {TARGETS} players"
                        )),
                    ));
                }
                state.presence.insert(target, presence);
            }
            Ok((true, None))
        })?,
    )
}

/// The server scripts' functions.
pub(crate) fn install(resource: &Resource) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let globals = lua.globals();
    for (name, field) in [
        ("SetDiscordAppId", Field::AppId),
        ("SetDiscordRichPresenceDetails", Field::Details),
        ("SetRichPresence", Field::State),
        ("SetDiscordRichPresenceAsset", Field::LargeImage),
        ("SetDiscordRichPresenceAssetText", Field::LargeText),
        ("SetDiscordRichPresenceAssetSmall", Field::SmallImage),
        ("SetDiscordRichPresenceAssetSmallText", Field::SmallText),
    ] {
        let state = Arc::clone(&resource.state);
        globals.set(
            name,
            lua.create_function(move |_, (player, text): (i64, Option<String>)| {
                let player = target(player, name)?;
                let text = given(text);
                if let Some(text) = &text {
                    field
                        .check(text)
                        .map_err(|why| mlua::Error::runtime(format!("{name}: {why}")))?;
                }
                edit(&state, player, |presence| *field.of(presence) = text)
            })?,
        )?;
    }
    let state = Arc::clone(&resource.state);
    globals.set(
        "SetDiscordRichPresenceAction",
        lua.create_function(
            move |_, (player, index, label, url): (i64, i64, Option<String>, Option<String>)| {
                const NAME: &str = "SetDiscordRichPresenceAction";
                let player = target(player, NAME)?;
                let slot = usize::try_from(index)
                    .ok()
                    .filter(|i| *i < 2)
                    .ok_or_else(|| {
                        mlua::Error::runtime(format!("{NAME}: the button's index is 0 or 1"))
                    })?;
                let button = match (given(label), given(url)) {
                    (None, None) => None,
                    (Some(label), Some(url)) => {
                        rules::label(&label)
                            .and_then(|()| rules::url(&url))
                            .map_err(|why| mlua::Error::runtime(format!("{NAME}: {why}")))?;
                        Some((label, url))
                    }
                    _ => {
                        return Err(mlua::Error::runtime(format!(
                            "{NAME}: a button needs a label and an address (both nil remove it)"
                        )));
                    }
                };
                edit(&state, player, |presence| presence.buttons[slot] = button)
            },
        )?,
    )?;
    let state = Arc::clone(&resource.state);
    globals.set(
        "ClearDiscordRichPresence",
        lua.create_function(move |_, player: i64| {
            let player = target(player, "ClearDiscordRichPresence")?;
            edit(&state, player, |presence| *presence = Presence::default())
        })?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worst() -> Presence {
        // Four-byte characters to the byte limit, quotes that JSON escapes, the longest keys.
        let text = "\u{1F600}".repeat(64);
        let label = "\"".repeat(32);
        let url = format!("https://{}", "a".repeat(504));
        Presence {
            app_id: Some("9".repeat(20)),
            details: Some(text.clone()),
            state: Some(text.clone()),
            large_image: Some(format!("https://{}", "b".repeat(248))),
            large_text: Some(text.clone()),
            small_image: Some("c".repeat(256)),
            small_text: Some(text),
            buttons: [Some((label.clone(), url.clone())), Some((label, url))],
        }
    }

    #[test]
    fn the_largest_presence_fits_the_leases_answer() {
        let presence = worst();
        assert!(rules::text(presence.details.as_deref().unwrap()).is_ok());
        assert!(rules::label(&presence.buttons[0].as_ref().unwrap().0).is_ok());
        assert!(rules::url(&presence.buttons[0].as_ref().unwrap().1).is_ok());
        assert!(rules::image(presence.large_image.as_deref().unwrap()).is_ok());
        assert!(rules::image(presence.small_image.as_deref().unwrap()).is_ok());
        let size = presence.to_json().to_string().len();
        // Hex in a frame of 8192 with the lease's other fields: 3072 is the budget.
        assert!(size <= 3072, "{size}");
    }

    #[test]
    fn the_rules_are_discords() {
        assert!(rules::app_id("123456789012345678").is_ok());
        assert!(rules::app_id("1234").is_err());
        assert!(rules::app_id("12345678901234567x").is_err());
        assert!(rules::text("ok").is_ok());
        assert!(rules::text("x").is_err());
        assert!(rules::text(&"x".repeat(129)).is_err());
        assert!(rules::text("tab\there").is_err());
        assert!(rules::image("logo_big-2.png").is_ok());
        assert!(rules::image("https://cdn.example.com/a.png").is_ok());
        assert!(rules::image("not a key").is_err());
        assert!(rules::label("Join our Discord").is_ok());
        assert!(rules::label(&"x".repeat(33)).is_err());
        assert!(rules::url("https://discord.gg/x").is_ok());
        assert!(rules::url("http://discord.gg/x").is_err());
        assert!(rules::url("https://").is_err());
        assert!(rules::url("https://a b").is_err());
        assert!(rules::url(&format!("https://{}", "a".repeat(510))).is_err());
    }

    #[test]
    fn a_layer_over_another_replaces_only_what_it_sets() {
        let mut merged = Presence {
            details: Some("Vice".into()),
            state: Some("Downtown".into()),
            buttons: [Some(("A".into(), "https://a.com".into())), None],
            ..Presence::default()
        };
        merged.overlay(&Presence {
            state: Some("Beach".into()),
            ..Presence::default()
        });
        assert_eq!(merged.details.as_deref(), Some("Vice"));
        assert_eq!(merged.state.as_deref(), Some("Beach"));
        assert!(merged.buttons[0].is_some());
        merged.overlay(&Presence {
            buttons: [None, Some(("B".into(), "https://b.com".into()))],
            ..Presence::default()
        });
        assert_eq!(merged.buttons[0], None);
        assert_eq!(
            merged.to_json(),
            serde_json::json!({
                "details": "Vice",
                "state": "Beach",
                "buttons": [{ "label": "B", "url": "https://b.com" }],
            })
        );
    }
}
