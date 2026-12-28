// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The values of the reader's own keys (`keys`): the name, the slots and the address of the
//! server, its lists, its occluder boxes and the variables for resources (the zones free of street
//! events: `event_zone`).
use super::{
    keys::{CENTER, FileKey, HEADING, OCCLUDER_KEYS, SIZE, Shape},
    occluder::OccluderLine,
    problems::Spot,
    statement::Says,
    typed,
    values::{self, MAX_VARIABLE_NAME, MAX_VARIABLE_VALUE},
    walk::{Entry, Walk, entries, joined, meant},
};
use romevi_session::resource;
use toml::{
    Spanned,
    de::{DeTable, DeValue},
};

/// The table of the variables for resources.
const VARIABLES: &str = "variables";

impl Walk<'_> {
    /// `key`, written at `spot`, has `value`.
    pub(super) fn file_key(&mut self, key: &FileKey, spot: &Spot, value: &Spanned<DeValue<'_>>) {
        match key.shape {
            // Read before the rest of the file (`files`).
            Shape::Files => {}
            Shape::Name => self.name(value),
            Shape::Slots => self.slots(value),
            Shape::Address => self.address(value),
            Shape::BlockedNames => self.words(key, value, |word| {
                values::check_blocked_name(word)?;
                Ok(Says::BlockedName(word.to_owned()))
            }),
            Shape::Resources => self.words(key, value, |name| {
                if !values::is_category(name) {
                    resource::check_name(name).map_err(|why| why.to_string())?;
                }
                Ok(Says::Start(name.to_owned()))
            }),
            Shape::Occluders | Shape::EventZones | Shape::Permissions | Shape::Variables => {
                let DeValue::Table(table) = value.get_ref() else {
                    let found = typed::kind(value.get_ref());
                    let message = format!("[{}] is a table, not {found}", key.place);
                    return self.problems.add(spot, message);
                };
                self.owned_table(key.shape, spot, table);
            }
        }
    }

    /// A table whose keys the owner names.
    fn owned_table(&mut self, shape: Shape, spot: &Spot, table: &DeTable<'_>) {
        if shape == Shape::Permissions {
            return self.principals("", spot, table);
        }
        for entry in entries(table) {
            match shape {
                Shape::Occluders => self.occluder(&entry),
                Shape::EventZones => self.event_zone(&entry),
                _ => self.variable(&entry),
            }
        }
    }

    fn name(&mut self, value: &Spanned<DeValue<'_>>) {
        let spot = self.at(value);
        match value.get_ref().as_str() {
            Some(name) if !name.trim().is_empty() && values::valid_hostname(name) => {
                self.say(spot, Says::Name(name.to_owned()));
            }
            _ => {
                let most = values::MAX_HOSTNAME;
                let message =
                    format!("server.name takes 1 to {most} characters on one line, in quotes");
                self.problems.add(&spot, message);
            }
        }
    }

    fn slots(&mut self, value: &Spanned<DeValue<'_>>) {
        let spot = self.at(value);
        let taken = values::MIN_SLOTS..=romevi_session::PLAYER_CEILING;
        let slots = value.get_ref().as_integer().and_then(typed::whole);
        match slots.and_then(|slots| usize::try_from(slots).ok()) {
            Some(slots) if taken.contains(&slots) => self.say(spot, Says::Slots(slots)),
            _ => {
                let (least, most) = taken.into_inner();
                let message =
                    format!("server.max_players must be a whole number, {least} to {most}");
                self.problems.add(&spot, message);
            }
        }
    }

    fn address(&mut self, value: &Spanned<DeValue<'_>>) {
        let spot = self.at(value);
        match value.get_ref().as_str().map(str::parse) {
            Some(Ok(address)) => self.say(spot, Says::Listen(address)),
            _ => self.problems.add(
                &spot,
                "network.listen takes one address and port in quotes, such as \"0.0.0.0:46060\"",
            ),
        }
    }

    /// A list of text in quotes, each item read by `read`.
    fn words(
        &mut self,
        key: &FileKey,
        value: &Spanned<DeValue<'_>>,
        read: impl Fn(&str) -> Result<Says, String>,
    ) {
        let Some(items) = value.get_ref().as_array() else {
            let found = typed::kind(value.get_ref());
            let message = format!(
                "{} takes a list ([\"one\", \"two\"]), not {found}",
                key.place
            );
            let spot = self.at(value);
            return self.problems.add(&spot, message);
        };
        for item in items.iter() {
            let spot = self.at(item);
            let read = match item.get_ref().as_str() {
                Some(word) => read(word),
                None => {
                    let found = typed::kind(item.get_ref());
                    Err(format!("{} lists names in quotes, not {found}", key.place))
                }
            };
            match read {
                Ok(says) => self.say(spot, says),
                Err(why) => self.problems.add(&spot, why),
            }
        }
    }

    /// `[visibility.occluders.<name>]`: a box that blocks sight. Its size is the world's to
    /// check.
    fn occluder(&mut self, entry: &Entry<'_, '_>) {
        let (key, value) = entry;
        let name = key.get_ref().as_ref();
        let spot = self.spot(entry);
        let DeValue::Table(table) = value.get_ref() else {
            let message = format!(
                "a box is a table of its own: [visibility.occluders.{name}], with center and size"
            );
            return self.problems.add(&spot, message);
        };
        let mut line = OccluderLine {
            name: name.to_owned(),
            center: [0.0; 3],
            size: [0.0; 3],
            heading: 0.0,
        };
        let mut missing = vec![CENTER, SIZE];
        for entry in entries(table) {
            let key = entry.0.get_ref().as_ref();
            missing.retain(|needed| *needed != key);
            if let Err((spot, why)) = self.occluder_key(&mut line, &entry) {
                self.problems.add(&spot, why);
            }
        }
        if missing.is_empty() {
            self.say(spot, Says::Occluder(line));
        } else {
            let message = format!("the box {name} needs {} too", missing.join(" and "));
            self.problems.add(&spot, message);
        }
    }

    /// One key of a box's table, put into `line`.
    fn occluder_key(
        &self,
        line: &mut OccluderLine,
        entry: &Entry<'_, '_>,
    ) -> Result<(), (Spot, String)> {
        let key = entry.0.get_ref().as_ref();
        let value = entry.1.get_ref();
        let read = match key {
            CENTER => typed::numbers(value).map(|center| line.center = center),
            SIZE => typed::numbers(value).map(|size| line.size = size),
            HEADING => typed::number(value).map(|heading| line.heading = heading as f32),
            _ => {
                let meant = meant(key, OCCLUDER_KEYS.map(str::to_owned));
                return Err((self.spot(entry), format!("a box has no key {key}{meant}")));
            }
        };
        let wanted = if key == HEADING {
            "a number of degrees"
        } else {
            "three numbers, [x, y, z], in metres"
        };
        read.ok_or_else(|| (self.at(entry.1), format!("a box's {key} takes {wanted}")))
    }

    /// A key of `[variables]`: a variable, or a table of variables, whose names begin with the
    /// table's (`[variables.garage]` with `price` is `garage.price`).
    fn variable(&mut self, entry: &Entry<'_, '_>) {
        let name = entry.0.get_ref().as_ref();
        let DeValue::Table(group) = entry.1.get_ref() else {
            return self.one_variable(name.to_owned(), entry);
        };
        for entry in entries(group) {
            let full = joined(name, entry.0.get_ref());
            if matches!(entry.1.get_ref(), DeValue::Table(_)) {
                let message =
                    format!("[variables.{full}] is one table too deep: write [variables.{name}]");
                let spot = self.spot(&entry);
                self.problems.add(&spot, message);
            } else {
                self.one_variable(full, &entry);
            }
        }
    }

    fn one_variable(&mut self, name: String, entry: &Entry<'_, '_>) {
        if self.retired(VARIABLES, entry) {
            return;
        }
        let spot = self.spot(entry);
        if let Some(place) = self.registry.place_of(&name) {
            let message = format!(
                "{name} is the server's own setting, not a variable; write {} under [{}]",
                place.key, place.table
            );
            return self.problems.add(&spot, message);
        }
        if !values::valid_variable_name(&name) {
            let message = format!(
                "a variable's name, with its table's, is up to {MAX_VARIABLE_NAME} letters, digits, _ - . or :"
            );
            return self.problems.add(&spot, message);
        }
        let text = match entry.1.get_ref() {
            DeValue::String(text) => Some(text.to_string()),
            DeValue::Boolean(on) => Some(on.to_string()),
            DeValue::Integer(number) => typed::whole(number).map(|number| number.to_string()),
            float @ DeValue::Float(_) => typed::number(float).map(|number| number.to_string()),
            _ => None,
        };
        let spot = self.at(entry.1);
        let secret = self.secrets;
        match text {
            Some(value) if values::valid_variable_value(&value) => {
                let says = Says::Variable {
                    name,
                    value,
                    secret,
                };
                self.say(spot, says);
            }
            Some(_) => {
                let message = format!(
                    "the variable {name} takes up to {MAX_VARIABLE_VALUE} characters on one line"
                );
                self.problems.add(&spot, message);
            }
            None => {
                let message =
                    format!("the variable {name} takes text in quotes, a number, true or false");
                self.problems.add(&spot, message);
            }
        }
    }
}
