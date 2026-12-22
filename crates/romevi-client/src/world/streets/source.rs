// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The population refused where the game makes it (`romevi_game::hooks::population`), an
//! experiment behind `ROMEVI_POPULATION_AT_SOURCE`: each streets tick builds the hooks' rule from
//! what the streets know, and hands it over only when it changed. Not in the world, or between
//! servers, the rule counts only, so nothing is refused while the game loads. Every minute one
//! log line compares the hooks' counts with the streets' own deletions.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::hooks::population::{self, Rule, TYPES, Tally};

use crate::platform::settings::PopulationMode;

use super::state::Streets;

/// How often the log says what the hooks and the streets did.
const LOG_EVERY: Duration = Duration::from_secs(60);

/// The rule last handed over, and when the log line was last written.
struct Handed {
    rule: Option<Rule>,
    logged: Option<Instant>,
}

static HANDED: Mutex<Handed> = Mutex::new(Handed {
    rule: None,
    logged: None,
});

/// The hooks' rule from what the streets know: `shown` (in the server's world), the bucket
/// empty, the densities the server set (`crowd`, `traffic`), and the cells when the streets are
/// shared.
pub(super) fn rule(
    mode: PopulationMode,
    shown: bool,
    streets: &Streets,
    (crowd, traffic): (f32, f32),
) -> Rule {
    if !shown || mode == PopulationMode::Observe {
        return Rule::default();
    }
    let cells = (mode == PopulationMode::Cells && streets.on && streets.size > 0.0)
        .then(|| (streets.size, streets.cells.clone()));
    Rule {
        refuse: true,
        peds_off: streets.empty || crowd <= 0.0,
        vehicles_off: streets.empty || traffic <= 0.0,
        cells,
    }
}

/// Once a streets tick, with the switch set: the rule handed over when it changed, and the log
/// line when one is due.
pub(super) fn hand_over(mode: PopulationMode, shown: bool, streets: &Streets, now: Instant) {
    // No server's world (the session ended, or none began): as out of the world.
    let world = crate::platform::shared_world::current();
    let densities = world
        .as_ref()
        .map_or((1.0, 1.0), |world| world.population());
    let rule = rule(mode, shown && world.is_some(), streets, densities);
    let Ok(mut handed) = HANDED.lock() else {
        return;
    };
    if handed.rule.as_ref() != Some(&rule) {
        population::set_rule(rule.clone());
        handed.rule = Some(rule);
    }
    let since = *handed.logged.get_or_insert(now);
    if now.saturating_duration_since(since) >= LOG_EVERY {
        handed.logged = Some(now);
        drop(handed);
        tracing::info!("{}", line(mode, &population::tally(), streets));
    }
}

/// The counts of one kind by population type, only the types seen: `{2: 10, 4: 3}`.
fn by_type(counts: &[u32; TYPES]) -> String {
    let seen: Vec<String> = counts
        .iter()
        .enumerate()
        .filter(|(_, count)| **count > 0)
        .map(|(population, count)| format!("{population}: {count}"))
        .collect();
    format!("{{{}}}", seen.join(", "))
}

/// The log line: what the hooks let through and refused, their checks, and the streets'
/// deletions and clearings since the session began.
pub(super) fn line(mode: PopulationMode, tally: &Tally, streets: &Streets) -> String {
    let deletions = streets.deletions;
    format!(
        "population at source ({}): peds made by type {} refused {}; vehicles made {} refused {}; ped type mismatches {}, place mismatches {} (of {} read back); streets deleted {} (again {}, stuck {}), cleared after a copy {}, after waiting {}",
        mode.name(),
        by_type(&tally.made[Tally::PEDS]),
        by_type(&tally.refused[Tally::PEDS]),
        by_type(&tally.made[Tally::VEHICLES]),
        by_type(&tally.refused[Tally::VEHICLES]),
        tally.ped_type_mismatch,
        tally.ped_place_mismatch,
        tally.peds_checked,
        deletions.first + deletions.again,
        deletions.again,
        deletions.stuck,
        streets.cleared.by_copy,
        streets.cleared.waited,
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn streets(on: bool, empty: bool) -> Streets {
        Streets {
            on,
            empty,
            size: 100.0,
            cells: BTreeSet::from([(0, 0), (1, 0)]),
            ..Streets::default()
        }
    }

    #[test]
    fn out_of_the_world_or_observing_counts_only() {
        let full = streets(true, true);
        for mode in [
            PopulationMode::Observe,
            PopulationMode::Empty,
            PopulationMode::Cells,
        ] {
            assert_eq!(rule(mode, false, &full, (0.0, 0.0)), Rule::default());
        }
        assert_eq!(
            rule(PopulationMode::Observe, true, &full, (0.0, 0.0)),
            Rule::default()
        );
    }

    #[test]
    fn empty_refuses_by_bucket_and_density_never_by_place() {
        let rule_of = |empty, densities| {
            rule(
                PopulationMode::Empty,
                true,
                &streets(true, empty),
                densities,
            )
        };
        let open = rule_of(false, (1.0, 1.0));
        assert!(open.refuse && !open.peds_off && !open.vehicles_off && open.cells.is_none());
        let bucket = rule_of(true, (1.0, 1.0));
        assert!(bucket.peds_off && bucket.vehicles_off);
        let no_crowd = rule_of(false, (0.0, 0.5));
        assert!(no_crowd.peds_off && !no_crowd.vehicles_off);
    }

    #[test]
    fn cells_hands_over_this_game_s_cells_only_while_the_streets_are_shared() {
        let shared = rule(
            PopulationMode::Cells,
            true,
            &streets(true, false),
            (1.0, 1.0),
        );
        assert_eq!(
            shared.cells,
            Some((100.0, BTreeSet::from([(0, 0), (1, 0)])))
        );
        let own = rule(
            PopulationMode::Cells,
            true,
            &streets(false, false),
            (1.0, 1.0),
        );
        assert_eq!(own.cells, None, "not shared: every cell is this game's");
    }

    #[test]
    fn the_line_lists_only_the_types_seen() {
        let mut tally = Tally::default();
        tally.made[Tally::PEDS][2] = 10;
        tally.refused[Tally::VEHICLES][3] = 4;
        let line = line(PopulationMode::Empty, &tally, &streets(true, false));
        assert!(
            line.starts_with("population at source (empty): peds made by type {2: 10} refused {};")
        );
        assert!(line.contains("vehicles made {} refused {3: 4}"));
    }
}
