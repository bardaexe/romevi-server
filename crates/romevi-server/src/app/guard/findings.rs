// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server's own rules find (`crate::world::checks`), handed to the anti-cheat and
//! recorded beside every other signal. A finding is a note: it raises no flag, however many
//! there are, since the rule has already dealt with what it found.
use romevi_guard_api::Fact;
use romevi_guard_api::facts::name_key;
use romevi_guard_api::signal::{Category, Level, RESOURCE_CODES, Source};

use crate::app::Hub;
use crate::world::blasts::causes;
use crate::world::checks::Finding;
use crate::world::entities::{bounds, known_models};
use crate::world::fights::bounds as fights;
use crate::world::motion;

/// What a rule, by its setting's name, is about.
fn category(rule: &str) -> Category {
    match rule {
        motion::SILENT_TRAVEL => Category::Movement,
        causes::CHECK | fights::SHOT_CHECK | fights::FROM_GAME | fights::HEALTH_CHECK => {
            Category::Combat
        }
        bounds::REPORT_CHECK | bounds::REPAIR | known_models::MODEL_CHECK => Category::Entity,
        crate::world::money::FROM_GAME => Category::Economy,
        _ => Category::Protocol,
    }
}

impl Hub {
    /// One of the server's rules found something, as often as `finding` counts.
    pub(crate) fn rule_found(&self, finding: &Finding) {
        let count = finding.unsaid.saturating_add(1);
        let player = finding.player.get();
        let rule = name_key(finding.rule);
        let fact = Fact::Found {
            rule,
            refused: finding.refused,
            count,
        };
        self.observe(player, &fact);
        let Some(who) = self.flagged_as(player) else {
            return;
        };
        let signal = self.signal_about(who, player, Source::ServerRule);
        let Some(mut signal) = signal else {
            return;
        };
        // Below the codes of resources: the low bits of the name's key.
        signal.code = rule as u32 & !RESOURCE_CODES;
        signal.category = category(finding.rule);
        signal.level = Level::Note;
        signal.count = count;
        signal.prevented = finding.refused;
        self.take_signal(who, &signal, None);
    }
}
