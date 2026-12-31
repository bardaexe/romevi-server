// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`sites.rs`,
// `place.rs`).

//! The guards put in by a near jump (`near_jumps`): places where the game reads through a part
//! that is not there or was freed, or stops where it could wait, each in its subject's file. Each counts
//! what it caught in the engine's counter memory (`engine`), one u64 per guard after the
//! engine's own, so the framework's log can say when a guard acted ([`caught`]).
//!
//! Each place but `prop_holder`'s was read in this build's own image: the bytes, that nothing
//! branches into the replaced ones, and that each way out leaves the stack and the registers right.
//! `prop_holder`'s file says what is still to read there. The bytes are checked again at
//! every site, after it and at every way out, and a mismatch leaves the guard out.

use super::near_jumps::{self, Around};
use super::patch::Read;
use super::place::Outcome;
use super::sites::Site;
use super::{
    engine, entity_parts, handles, job_waits, loading, part_layers, ped_parts, prop_holder,
    streams, timed_values,
};

pub(crate) const ENTITY_UPDATE: &str = "entity-update-no-object";
pub(crate) const WHEEL: &str = "wheel-car-instance-missing";
pub(crate) const SIREN: &str = "siren-control-part-missing";
pub(crate) const SIREN_TWIN: &str = "siren-control-part-missing-2";
pub(crate) const MARK: &str = "attach-mark-part-missing";
pub(crate) const BONE: &str = "new-entity-bone-missing";
pub(crate) const WRITHE: &str = "ped-writhe-part-missing";
pub(crate) const TREE: &str = "task-tree-missing";
pub(crate) const SCENARIO: &str = "scenario-task-tree-missing";
pub(crate) const SWEEP: &str = "handle-sweep-shrunk";
pub(crate) const VALUE: &str = "timed-value-no-variants";
pub(crate) const COLOUR: &str = "timed-colour-no-variants";
pub(crate) const STREAM_ADD: &str = "stream-reference-add-dead-head";
pub(crate) const JOB_WAIT: &str = "job-wait-slots-full";
pub(crate) const LOADING: &str = "loading-screen-before-buffers";
pub(crate) const LAYERS: &str = "freed-part-layers";
pub(crate) const BONES: &str = "car-bone-matrices-missing";
pub(crate) const HOLDER: &str = "prop-holder-gone";

/// Every guard of this list, in the order they are put in and their counters kept: its name and
/// the offset from the image base where the game faulted (or stopped) before it, for the crash
/// catalogue.
pub const CRASHES: [(&str, u64); 18] = [
    (ENTITY_UPDATE, entity_parts::UPDATE_FAULT as u64),
    (WHEEL, entity_parts::WHEEL_AT as u64),
    (SIREN, entity_parts::SIREN_FAULT as u64),
    (SIREN_TWIN, entity_parts::SIREN_TWIN_FAULT as u64),
    (MARK, entity_parts::MARK_AT as u64),
    (BONE, entity_parts::BONE_FAULT as u64),
    (WRITHE, ped_parts::WRITHE_AT as u64),
    (TREE, ped_parts::TREE_AT as u64),
    (SCENARIO, ped_parts::SCENARIO_FAULT as u64),
    (SWEEP, handles::SWEEP_FAULT as u64),
    (VALUE, timed_values::VALUE_FAULT as u64),
    (COLOUR, timed_values::COLOUR_FAULT as u64),
    (STREAM_ADD, streams::ADD_READ as u64),
    (JOB_WAIT, job_waits::FULL_AT as u64),
    (LOADING, loading::STOP as u64),
    (LAYERS, part_layers::LAYERS_FAULT as u64),
    (BONES, entity_parts::BONES_FAULT as u64),
    (HOLDER, prop_holder::HOLDER_FAULT as u64),
];

/// How many counters the list keeps: one per guard.
pub(crate) const COUNTED: usize = CRASHES.len();

/// Why the job wait's guard is not in without the system's `Sleep`.
const NO_SLEEP: &str = "no sleep to wait with";

/// Where guard `index` of [`CRASHES`] counts, in the counter memory at `counters` (0: nowhere).
fn counter(counters: usize, index: usize) -> usize {
    if counters == 0 {
        return 0;
    }
    counters + (engine::OWN_COUNTERS + index) * size_of::<u64>()
}

/// The counter of the guard named `name`.
fn counter_of(counters: usize, name: &str) -> usize {
    let index = CRASHES
        .iter()
        .position(|(listed, _)| *listed == name)
        .expect("every guard is listed");
    counter(counters, index)
}

/// Every guard of the list for the title at `base` (`size` bytes, where every vtable is),
/// counting in `counters`; the job wait's only with `sleep` (the system's `Sleep`, 0: left out).
pub(crate) fn sites(base: usize, size: usize, counters: usize, sleep: usize) -> Vec<Site> {
    let count = |name: &str| counter_of(counters, name);
    let mut sites = entity_sites(base, &count);
    sites.extend(ped_sites(base, &count));
    sites.extend(engine_sites(base, &count));
    if sleep != 0 {
        sites.push(wait_site(base, sleep, count(JOB_WAIT)));
    }
    sites.push(loading_site(base, count(LOADING)));
    sites.push(layers_site(base, size, count(LAYERS)));
    sites.push(bones_site(base, count(BONES)));
    sites.push(prop_holder::site(HOLDER, base, count(HOLDER)));
    sites
}

/// Puts every guard of the list in; what came of each, by name.
pub(crate) fn install(
    base: usize,
    size: usize,
    read: Read<'_>,
    counters: usize,
    sleep: usize,
) -> Vec<(&'static str, Outcome)> {
    let mut done: Vec<_> = sites(base, size, counters, sleep)
        .iter()
        .map(|site| (site.name, near_jumps::install(read, base, site)))
        .collect();
    if sleep == 0 {
        done.push((JOB_WAIT, Outcome::Skipped(NO_SLEEP)));
    }
    done
}

/// What each guard of the list caught since the game started, by name, in [`CRASHES`]'s order:
/// all 0 when they are not in.
pub fn caught() -> Vec<(&'static str, u64)> {
    let counts = engine::counts();
    CRASHES
        .iter()
        .enumerate()
        .map(|(index, (name, _))| {
            let count = counts.get(engine::OWN_COUNTERS + index).copied();
            (*name, count.unwrap_or(0))
        })
        .collect()
}

/// The entities' and cars' six.
fn entity_sites(base: usize, count: &dyn Fn(&str) -> usize) -> Vec<Site> {
    use entity_parts::*;
    let back = |at: usize, bytes: &[u8]| base + at + bytes.len();
    vec![
        near_jumps::site(
            ENTITY_UPDATE,
            base + UPDATE_AT,
            &UPDATE_BYTES,
            update(
                back(UPDATE_AT, &UPDATE_BYTES),
                base + UPDATE_PAST,
                count(ENTITY_UPDATE),
            ),
        )
        .around(base, UPDATE_AT + UPDATE_BYTES.len(), &UPDATE_NEXT)
        .around(base, UPDATE_PAST, &UPDATE_PAST_BYTES),
        near_jumps::site(
            WHEEL,
            base + WHEEL_AT,
            &WHEEL_BYTES,
            wheel(
                back(WHEEL_AT, &WHEEL_BYTES),
                base + WHEEL_NOTHING,
                count(WHEEL),
            ),
        )
        .around(base, WHEEL_AT + WHEEL_BYTES.len(), &WHEEL_NEXT)
        .around(base, WHEEL_NOTHING, &WHEEL_NOTHING_BYTES),
        siren_site(base, SIREN, SIREN_AT, SIREN_RETURN, count(SIREN)),
        siren_site(
            base,
            SIREN_TWIN,
            SIREN_TWIN_AT,
            SIREN_TWIN_RETURN,
            count(SIREN_TWIN),
        ),
        near_jumps::site(
            MARK,
            base + MARK_AT,
            &MARK_BYTES,
            mark(back(MARK_AT, &MARK_BYTES), base + MARK_RETURN, count(MARK)),
        )
        .around(base, MARK_AT + MARK_BYTES.len(), &MARK_NEXT)
        .around(base, MARK_RETURN, &RETURN_BYTES),
        near_jumps::site(
            BONE,
            base + BONE_AT,
            &BONE_BYTES,
            bone(back(BONE_AT, &BONE_BYTES), base + BONE_NONE, count(BONE)),
        )
        .around(base, BONE_AT + BONE_BYTES.len(), &BONE_NEXT)
        .around(base, BONE_NONE, &BONE_NONE_BYTES),
    ]
}

/// One of the two siren setters, at `at` with its `ret` at `ret`.
fn siren_site(base: usize, name: &'static str, at: usize, ret: usize, counter: usize) -> Site {
    use entity_parts::*;
    let back = base + at + SIREN_BYTES.len();
    near_jumps::site(
        name,
        base + at,
        &SIREN_BYTES,
        siren(back, base + ret, counter),
    )
    .around(base, at + SIREN_BYTES.len(), &SIREN_NEXT)
    .around(base, ret, &RETURN_BYTES)
}

/// The people's three.
fn ped_sites(base: usize, count: &dyn Fn(&str) -> usize) -> Vec<Site> {
    use ped_parts::*;
    let back = |at: usize, bytes: &[u8]| base + at + bytes.len();
    vec![
        near_jumps::site(
            WRITHE,
            base + WRITHE_AT,
            &WRITHE_BYTES,
            writhe(
                back(WRITHE_AT, &WRITHE_BYTES),
                base + WRITHE_NO,
                count(WRITHE),
            ),
        )
        .around(base, WRITHE_AT + WRITHE_BYTES.len(), &WRITHE_NEXT)
        .around(base, WRITHE_NO, &WRITHE_NO_BYTES),
        near_jumps::site(
            TREE,
            base + TREE_AT,
            &TREE_BYTES,
            tree(back(TREE_AT, &TREE_BYTES), base + TREE_NOTHING, count(TREE)),
        )
        .around(base, TREE_AT + TREE_BYTES.len(), &TREE_NEXT)
        .around(base, TREE_NOTHING, &TREE_NOTHING_BYTES),
        near_jumps::site(
            SCENARIO,
            base + SCENARIO_AT,
            &SCENARIO_BYTES,
            scenario(
                back(SCENARIO_AT, &SCENARIO_BYTES),
                base + SCENARIO_NONE,
                count(SCENARIO),
            ),
        )
        .around(base, SCENARIO_AT + SCENARIO_BYTES.len(), &SCENARIO_NEXT)
        .around(base, SCENARIO_NONE, &SCENARIO_NONE_BYTES),
    ]
}

/// The engine's four: the handle sweep, the timed value and colour, the stream reference's add.
fn engine_sites(base: usize, count: &dyn Fn(&str) -> usize) -> Vec<Site> {
    use handles::*;
    use timed_values::*;
    let sweep_back = base + SWEEP_AT + SWEEP_BYTES.len();
    vec![
        near_jumps::site(
            SWEEP,
            base + SWEEP_AT,
            &SWEEP_BYTES,
            sweep(sweep_back, base + SWEEP_END, count(SWEEP)),
        )
        .around(base, SWEEP_AT + SWEEP_BYTES.len(), &SWEEP_NEXT)
        .around(base, SWEEP_END, &SWEEP_END_BYTES),
        near_jumps::site(
            VALUE,
            base + VALUE_AT,
            &VALUE_BYTES,
            value(base, count(VALUE)),
        )
        .around(base, VALUE_FIXED, &VALUE_FIXED_BYTES)
        .around(base, VALUE_ONE, &VALUE_ONE_BYTES),
        near_jumps::site(
            COLOUR,
            base + COLOUR_AT,
            &COLOUR_BYTES,
            colour(base, count(COLOUR)),
        )
        .around(base, COLOUR_FIXED, &COLOUR_FIXED_BYTES)
        .around(base, COLOUR_DEFAULT, &COLOUR_DEFAULT_BYTES)
        .around(base, COLOUR_STORE, &COLOUR_STORE_BYTES),
        stream_site(base, count(STREAM_ADD)),
    ]
}

/// The stream reference's add side: the dead head's `jmp`.
fn stream_site(base: usize, counter: usize) -> Site {
    use streams::*;
    let stub = dead_head(base + ADD_EMPTY_WAY, counter);
    near_jumps::site(STREAM_ADD, base + ADD_JUMP_AT, &ADD_JUMP_BYTES, stub)
        .around(base, ADD_LIVENESS, &ADD_LIVENESS_BYTES)
        .around(base, ADD_DEAD, &ADD_DEAD_BYTES)
        .around(base, ADD_EMPTY_TEST, &ADD_EMPTY_TEST_BYTES)
}

/// The job wait's full pool.
fn wait_site(base: usize, sleep: usize, counter: usize) -> Site {
    use job_waits::*;
    near_jumps::site(
        JOB_WAIT,
        base + FULL_AT,
        &FULL_BYTES,
        wait(base + SEARCH, sleep, counter),
    )
    .around(base, SEARCH, &SEARCH_BYTES)
    .around(base, FULL_AT + FULL_BYTES.len(), &FULL_NEXT)
}

/// The loading screen's first drawing step.
fn loading_site(base: usize, counter: usize) -> Site {
    use loading::*;
    near_jumps::site(LOADING, base + STEP_AT, &STEP_BYTES, step(base, counter))
        .around(base, STEP_AT + STEP_BYTES.len(), &STEP_NEXT)
        .around(base, DRAW_END, &DRAW_END_BYTES)
}

/// A drawn part's list of layers.
fn layers_site(base: usize, size: usize, counter: usize) -> Site {
    use part_layers::*;
    let back = base + LAYERS_AT + LAYERS_BYTES.len();
    let stub = layers(back, base + LAYERS_NOTHING, base..base + size, counter);
    near_jumps::site(LAYERS, base + LAYERS_AT, &LAYERS_BYTES, stub)
        .around(base, LAYERS_AT + LAYERS_BYTES.len(), &LAYERS_NEXT)
        .around(base, LAYERS_NOTHING, &LAYERS_NOTHING_BYTES)
}

/// A car's bones placed without their matrices.
fn bones_site(base: usize, counter: usize) -> Site {
    use entity_parts::*;
    let back = base + BONES_AT + BONES_BYTES.len();
    let stub = bones(back, base + BONES_OUT, counter);
    near_jumps::site(BONES, base + BONES_AT, &BONES_BYTES, stub)
        .around(base, BONES_AT + BONES_BYTES.len(), &BONES_NEXT)
        .around(base, BONES_OUT, &BONES_OUT_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up image base, and the address given for the counters and `Sleep`.
    const BASE: usize = 0x1_4000_0000;
    const MEMORY: usize = 0x7FF0_0000_0000;
    /// A made-up image size.
    const SIZE: usize = 0xB06_D000;

    #[test]
    fn every_guard_is_listed_once_and_built() {
        let built: Vec<_> = sites(BASE, SIZE, MEMORY, MEMORY)
            .iter()
            .map(|site| site.name)
            .collect();
        let listed: Vec<_> = CRASHES.iter().map(|(name, _)| *name).collect();
        assert_eq!(built, listed);
        let without_sleep: Vec<_> = install(BASE, SIZE, &|_, _| false, MEMORY, 0)
            .into_iter()
            .filter(|(name, _)| *name == JOB_WAIT)
            .collect();
        assert_eq!(without_sleep, [(JOB_WAIT, Outcome::Skipped(NO_SLEEP))]);
    }

    #[test]
    fn each_guard_counts_in_its_own_u64_after_the_engines() {
        let first = counter(MEMORY, 0);
        assert_eq!(first, MEMORY + engine::OWN_COUNTERS * size_of::<u64>());
        assert_eq!(
            counter_of(MEMORY, CRASHES[COUNTED - 1].0),
            MEMORY + (engine::COUNTERS - 1) * size_of::<u64>()
        );
        assert_eq!(counter(0, 3), 0);
    }

    /// The function's bytes from the part layers' site to the end of its way out, with the byte
    /// at `changed` (an offset from the site) one higher.
    fn layers_code(changed: Option<usize>) -> Vec<u8> {
        use part_layers::*;
        let mut code = vec![0xCC; LAYERS_NOTHING + LAYERS_NOTHING_BYTES.len() - LAYERS_AT];
        code[..LAYERS_BYTES.len()].copy_from_slice(&LAYERS_BYTES);
        let next = LAYERS_BYTES.len();
        code[next..next + LAYERS_NEXT.len()].copy_from_slice(&LAYERS_NEXT);
        code[LAYERS_NOTHING - LAYERS_AT..].copy_from_slice(&LAYERS_NOTHING_BYTES);
        if let Some(at) = changed {
            code[at] = code[at].wrapping_add(1);
        }
        code
    }

    #[test]
    fn the_part_layers_guard_goes_in_only_over_this_builds_bytes() {
        use near_jumps::{Found, found};
        use part_layers::*;
        let site = layers_site(BASE, SIZE, MEMORY);
        // The reads of the title's code, over `code` at the site; never one that matches in
        // full is installed, which would write to the made-up address.
        let reader = |code: Vec<u8>| {
            let start = BASE + LAYERS_AT;
            move |at: usize, out: &mut [u8]| {
                let from = at.checked_sub(start);
                let Some(there) = from.and_then(|from| code.get(from..from + out.len())) else {
                    return false;
                };
                out.copy_from_slice(there);
                true
            }
        };
        assert_eq!(found(&reader(layers_code(None)), &site), Found::Original);
        let after = LAYERS_BYTES.len() + LAYERS_NEXT.len() - 1;
        let way_out = LAYERS_NOTHING - LAYERS_AT;
        for at in (0..LAYERS_BYTES.len()).chain([after, way_out]) {
            let read = reader(layers_code(Some(at)));
            let outcome = near_jumps::install(&read, BASE, &site);
            assert!(
                matches!(outcome, Outcome::Skipped(_)),
                "byte {at}: {outcome}"
            );
        }
    }

    /// The function's bytes from the bones' site to the end of its way out, with the byte at
    /// `changed` (an offset from the site) one higher.
    fn bones_code(changed: Option<usize>) -> Vec<u8> {
        use entity_parts::*;
        let mut code = vec![0xCC; BONES_OUT + BONES_OUT_BYTES.len() - BONES_AT];
        code[..BONES_BYTES.len()].copy_from_slice(&BONES_BYTES);
        let next = BONES_BYTES.len();
        code[next..next + BONES_NEXT.len()].copy_from_slice(&BONES_NEXT);
        code[BONES_OUT - BONES_AT..].copy_from_slice(&BONES_OUT_BYTES);
        if let Some(at) = changed {
            code[at] = code[at].wrapping_add(1);
        }
        code
    }

    #[test]
    fn the_car_bones_guard_goes_in_only_over_this_builds_bytes() {
        use entity_parts::*;
        use near_jumps::{Found, found};
        let site = bones_site(BASE, MEMORY);
        // The reads of the title's code, over `code` at the site; never one that matches in
        // full is installed, which would write to the made-up address.
        let reader = |code: Vec<u8>| {
            let start = BASE + BONES_AT;
            move |at: usize, out: &mut [u8]| {
                let from = at.checked_sub(start);
                let Some(there) = from.and_then(|from| code.get(from..from + out.len())) else {
                    return false;
                };
                out.copy_from_slice(there);
                true
            }
        };
        assert_eq!(found(&reader(bones_code(None)), &site), Found::Original);
        let after = BONES_BYTES.len()..BONES_BYTES.len() + BONES_NEXT.len();
        let way_out = BONES_OUT - BONES_AT..BONES_OUT + BONES_OUT_BYTES.len() - BONES_AT;
        for at in (0..BONES_BYTES.len()).chain(after).chain(way_out) {
            let read = reader(bones_code(Some(at)));
            let outcome = near_jumps::install(&read, BASE, &site);
            assert!(
                matches!(outcome, Outcome::Skipped(_)),
                "byte {at}: {outcome}"
            );
        }
    }

    #[test]
    fn an_unreadable_title_gets_none_of_them() {
        for (name, outcome) in install(BASE, SIZE, &|_, _| false, MEMORY, MEMORY) {
            assert!(matches!(outcome, Outcome::Skipped(_)), "{name}: {outcome}");
        }
    }

    #[test]
    fn no_guard_replaces_bytes_another_guard_replaces_or_relies_on() {
        let helpers = super::super::sites::Helpers {
            sleep: MEMORY,
            locks: MEMORY,
        };
        let ours = sites(0, SIZE, MEMORY, MEMORY);
        let others: Vec<Site> = super::super::sites::first(0)
            .into_iter()
            .chain(super::super::sites::later(0, &helpers))
            .chain(engine::engine(0, 0xB06_D000, MEMORY))
            .chain(super::super::gearbox::gearbox(0))
            .chain(super::super::ped_health::ped_health(0))
            .collect();
        let replaced = |site: &Site| site.at..site.at + site.len;
        let overlaps = |a: &std::ops::Range<usize>, b: &std::ops::Range<usize>| {
            a.start < b.end && b.start < a.end
        };
        for site in &ours {
            for other in ours.iter().chain(&others) {
                if std::ptr::eq(site, other) {
                    continue;
                }
                assert!(
                    !overlaps(&replaced(site), &replaced(other)),
                    "{} and {} replace the same bytes",
                    site.name,
                    other.name
                );
                for (at, bytes) in &other.context {
                    let relied = *at..*at + bytes.len();
                    assert!(
                        !overlaps(&replaced(site), &relied),
                        "{} replaces bytes {} relies on",
                        site.name,
                        other.name
                    );
                }
                for (at, bytes) in &site.context {
                    let relied = *at..*at + bytes.len();
                    assert!(
                        !overlaps(&replaced(other), &relied),
                        "{} replaces bytes {} relies on",
                        other.name,
                        site.name
                    );
                }
            }
        }
    }
}
