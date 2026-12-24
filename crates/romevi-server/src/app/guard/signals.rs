// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Signals about players: from the anti-cheat and from resources, recorded, and made flags as
//! the owner's settings have it. The resources hear of a flag first (`AntiCheat.OnFlag`), then
//! the server does what the owner set. The player is never told why.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use romevi_guard_api::Signal;
use romevi_guard_api::facts::name_key;
use romevi_guard_api::signal::{Category, Level, RESOURCE_CODES, Source};
use romevi_session::PlayerId;

use crate::app::Hub;
use crate::guard::flagged::Flagged;
use crate::guard::flags::{Flag, State, Who, category_named, category_word};
use crate::guard::rates::Lane;
use crate::guard::settings::Rules;
use crate::store::flags::{Flag as KeptFlag, Signal as KeptSignal, Store};

/// The most reports a resource makes of one player in a minute.
const MAX_REPORTS_PER_MINUTE: usize = 20;

/// Unix milliseconds now (0 before 1970).
fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0))
}

/// `flag` as the store keeps it.
fn kept(account: u64, category: Category, flag: &Flag) -> KeptFlag {
    KeptFlag {
        account,
        category: category_word(category).to_owned(),
        state: flag.state.word().to_owned(),
        count: flag.count,
        first_at: flag.first_at,
        last_at: flag.last_at,
        fades_in: flag
            .fades_in
            .map(|left| u64::try_from(left.as_millis()).unwrap_or(u64::MAX)),
    }
}

/// A failed write is said, and the flag holds until the server stops.
fn written(result: rusqlite::Result<()>) {
    if let Err(error) = result {
        warn!("guard", "the anti-cheat's records were not saved: {error}");
    }
}

impl Hub {
    /// The records of the flags. A server given no world file keeps them in memory.
    pub(crate) fn flag_store(&self) -> &Store {
        self.flag_store.get_or_init(|| {
            Store::memory().unwrap_or_else(|error| panic!("an in-memory database: {error}"))
        })
    }

    /// Takes up the flags kept in the world file.
    pub(crate) fn open_flags(
        &self,
        file: &std::sync::Arc<crate::store::world_file::WorldFile>,
    ) -> anyhow::Result<()> {
        let store = Store::open(file, wall_ms())?;
        let mut flags = self.guard.flags();
        for flag in store.flags()? {
            // One written by a server that knew other words is left where it is.
            let words = (category_named(&flag.category), State::named(&flag.state));
            let (Some(category), Some(state)) = words else {
                continue;
            };
            let restored = Flag {
                state,
                count: flag.count,
                first_at: flag.first_at,
                last_at: flag.last_at,
                fades_in: flag.fades_in.map(Duration::from_millis),
            };
            flags.restore(Who::Account(flag.account), category, restored);
        }
        drop(flags);
        if self.flag_store.set(store).is_err() {
            anyhow::bail!("the anti-cheat's records are already configured");
        }
        Ok(())
    }

    /// The owner's settings of the anti-cheat now.
    pub(crate) fn guard_rules(&self) -> Rules {
        let variables = self.convars.read().unwrap_or_else(|e| e.into_inner());
        Rules::read(&variables)
    }

    /// Whose flags the player of seat `seat` has; none when nobody holds it.
    pub(crate) fn flagged_as(&self, seat: u64) -> Option<Who> {
        self.world(|world| {
            let found = world.seats.get(&PlayerId::new(seat))?;
            let profile = crate::identity::temporary::lasting(found.profile);
            Some(profile.map_or(Who::Seat(seat), Who::Account))
        })
    }

    /// The anti-cheat's signal: only of the kinds it speaks for, and only about the player who
    /// is, or was, in the seat it names.
    pub(super) fn library_signal(&self, signal: Signal) {
        let its_own = matches!(
            signal.source,
            Source::ServerRule | Source::ServerDetector | Source::Client | Source::Launcher
        );
        let who = match self.flagged_as(signal.seat) {
            Some(Who::Account(account)) if account != signal.account => None,
            None if signal.account != 0 => Some(Who::Account(signal.account)),
            who => who,
        };
        match who.filter(|_| its_own) {
            Some(who) => {
                self.take_signal(who, &signal, None);
            }
            None => debug!("guard", "a signal about nobody here was dropped"),
        }
    }

    /// A resource's own signal about player `player` (`AntiCheat.Report`): `name` and `details`
    /// (JSON) are its words. Refused, with a word why, when the player is gone or it says too
    /// much.
    pub(crate) fn resource_signal(
        &self,
        resource: &str,
        player: u64,
        level: Level,
        (name, details): (&str, Option<&str>),
    ) -> Result<(), &'static str> {
        let who = self.flagged_as(player).ok_or("gone")?;
        let now = std::time::Instant::now();
        let lane = Lane::Reports(resource.to_owned());
        if !self
            .guard
            .rates()
            .take(player, lane, now, MAX_REPORTS_PER_MINUTE)
        {
            return Err("rate");
        }
        let mut signal = self
            .signal_about(who, player, Source::Resource)
            .ok_or("busy")?;
        // Its own code for each name: the low bits of the name's key.
        signal.code = RESOURCE_CODES | name_key(&format!("{resource}/{name}")) as u32;
        signal.level = level;
        let words = match details {
            Some(details) => format!("{resource}: {name} {details}"),
            None => format!("{resource}: {name}"),
        };
        info!("guard", "player {player}: {words}");
        self.take_signal(who, &signal, Some((resource, words)));
        Ok(())
    }

    /// A new signal of `source` about `who` in seat `player`, with nothing said in it yet. None
    /// when the system gives it no id.
    pub(super) fn signal_about(&self, who: Who, player: u64, source: Source) -> Option<Signal> {
        let mut id = [0; 16];
        getrandom::fill(&mut id).ok()?;
        let connection = self.world(|world| {
            let seat = world.seats.get(&PlayerId::new(player));
            seat.map_or(0, |seat| seat.connection)
        });
        Some(Signal {
            id,
            source,
            code: 0,
            category: Category::Resource,
            level: Level::Note,
            account: match who {
                Who::Account(account) => account,
                Who::Seat(_) => 0,
            },
            seat: player,
            connection: connection as u32,
            at: wall_ms(),
            server_at: self.clock(),
            count: 1,
            window_ms: 0,
            prevented: false,
            evidence: None,
            detector_version: 0,
            config_version: 0,
            context: Vec::new(),
        })
    }

    /// Records `signal` about `who`, and raises their flag when the owner lets its category:
    /// `resource` is the one that made it, with its words.
    pub(super) fn take_signal(&self, who: Who, signal: &Signal, resource: Option<(&str, String)>) {
        let (resource, words) = resource.unzip();
        if let (Who::Account(account), Some(record)) = (who, signal.encode()) {
            written(self.flag_store().record(&KeptSignal {
                id: signal.id,
                account,
                at: signal.at,
                record,
                words,
            }));
        }
        let rules = self.guard_rules();
        if !rules.raises(signal.category) {
            return;
        }
        let cap = rules.cap(signal, resource);
        let Some(taken) = self.guard.flags().take(who, signal, cap) else {
            return;
        };
        if let Who::Account(account) = who {
            written(
                self.flag_store()
                    .keep(&kept(account, signal.category, &taken.flag)),
            );
        }
        let flagged = Flagged {
            seat: signal.seat,
            who,
            category: signal.category,
            state: taken.flag.state,
            rose: taken.rose,
            action: rules.action(&taken),
        };
        if flagged.rose {
            info!("guard", "player {}: {}", flagged.seat, flagged.words());
        }
        if flagged.rose || flagged.action.is_some() {
            self.tell_flagged(flagged);
        }
    }

    /// Puts a flag to the resources, which deal with it after their hooks; without them, or with
    /// too much waiting for them, it is dealt with now.
    fn tell_flagged(&self, flagged: Flagged) {
        let told = self
            .resources
            .get()
            .is_some_and(|service| service.flagged(flagged));
        if !told {
            self.deal_with(&flagged);
        }
    }

    /// Does what the owner set at a flag.
    pub(crate) fn deal_with(&self, flagged: &Flagged) {
        let Some(action) = flagged.action else {
            return;
        };
        if let Err(error) = self.remove_flagged(flagged, action) {
            warn!(
                "guard",
                "player {} ({}) was not removed: {error:#}",
                flagged.seat,
                flagged.words()
            );
        }
    }

    /// `played` more time went by for everyone on the server: flags fade with it.
    pub(super) fn flags_played(&self, played: Duration) {
        let here: Vec<Who> = self.world(|world| {
            let seats = world.seats.iter().filter(|(_, seat)| seat.left.is_none());
            seats
                .map(|(id, seat)| {
                    let profile = crate::identity::temporary::lasting(seat.profile);
                    profile.map_or(Who::Seat(id.get()), Who::Account)
                })
                .collect()
        });
        for who in here {
            let (faded, left) = {
                let mut flags = self.guard.flags();
                (flags.played(who, played), flags.of(who))
            };
            let Who::Account(account) = who else {
                continue;
            };
            for category in faded {
                written(self.flag_store().forget(account, category_word(category)));
            }
            for (category, flag) in left.iter().filter(|(_, flag)| flag.fades_in.is_some()) {
                written(self.flag_store().keep(&kept(account, *category, flag)));
            }
        }
    }

    /// The flags of `who`: categories and states, no more.
    pub(crate) fn flags_of(&self, who: Who) -> Vec<(&'static str, &'static str)> {
        let flags = self.guard.flags().of(who);
        flags
            .into_iter()
            .map(|(category, flag)| (category_word(category), flag.state.word()))
            .collect()
    }

    /// Clears the flag of `who` in `category`, or all of theirs: how many there were.
    pub(crate) fn clear_flags(&self, who: Who, category: Option<Category>) -> usize {
        let cleared = self.guard.flags().clear(who, category);
        if let Who::Account(account) = who {
            for category in &cleared {
                written(self.flag_store().forget(account, category_word(*category)));
            }
        }
        cleared.len()
    }
}
