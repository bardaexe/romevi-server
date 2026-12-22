// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeSet;
use std::sync::Mutex;

use super::*;
use crate::hooks::decode::tests::Blocks;

const CELL: f32 = 100.0;
/// In this game's cell (0, 0), and in another game's (3, 0).
const MINE: [f32; 3] = [50.0, 50.0, 10.0];
const THEIRS: [f32; 3] = [350.0, 50.0, 10.0];

fn rule(refuse: bool, peds_off: bool, vehicles_off: bool, cells: bool) -> Rule {
    Rule {
        refuse,
        peds_off,
        vehicles_off,
        cells: cells.then(|| (CELL, BTreeSet::from([(0, 0)]))),
    }
}

#[test]
fn the_default_rule_refuses_nothing() {
    let rule = Rule::default();
    for population in 0..TYPES as u8 {
        for vehicle in [false, true] {
            assert!(!refuses(&rule, vehicle, population, THEIRS));
        }
    }
}

#[test]
fn counting_only_refuses_nothing_even_where_it_would() {
    let rule = rule(false, true, true, true);
    assert!(!refuses(&rule, false, 4, THEIRS));
    assert!(!refuses(&rule, true, 2, THEIRS));
}

#[test]
fn an_empty_bucket_or_a_density_of_zero_refuses_its_kind_everywhere() {
    let peds_off = rule(true, true, false, false);
    for population in REFUSED_PED_TYPES {
        assert!(refuses(&peds_off, false, population, MINE));
    }
    assert!(!refuses(&peds_off, true, 2, MINE), "vehicles are on");
    let vehicles_off = rule(true, false, true, false);
    assert!(refuses(&vehicles_off, true, 2, MINE));
    assert!(refuses(&vehicles_off, true, 3, MINE));
    assert!(!refuses(&vehicles_off, false, 2, MINE), "peds are on");
}

#[test]
fn the_parked_car_generators_and_scripts_are_never_refused() {
    let all_off = rule(true, true, true, true);
    for population in [4, 5] {
        assert!(!refuses(&all_off, true, population, THEIRS));
    }
    for population in [0, 1, 6, 7, 8, 15] {
        assert!(!refuses(&all_off, true, population, THEIRS));
        assert!(!refuses(&all_off, false, population, THEIRS));
    }
}

#[test]
fn cells_refuse_only_outside_this_game_s_cells() {
    let cells = rule(true, false, false, true);
    assert!(!refuses(&cells, false, 3, MINE));
    assert!(refuses(&cells, false, 3, THEIRS));
    assert!(!refuses(&cells, true, 2, MINE));
    assert!(refuses(&cells, true, 2, THEIRS));
    // A negative coordinate is in the cell below zero, as the streets count them.
    assert!(refuses(&cells, false, 3, [-1.0, 50.0, 0.0]));
    // Without cells, nothing is refused by place.
    assert!(!refuses(&rule(true, false, false, false), false, 3, THEIRS));
}

#[test]
fn peds_are_refused_only_once_their_field_proved_itself() {
    assert!(!peds_proven(PEDS_TO_PROVE - 1, 0));
    assert!(peds_proven(PEDS_TO_PROVE, 0));
    assert!(!peds_proven(PEDS_TO_PROVE, 1));
    assert!(!peds_proven(PEDS_TO_PROVE * 10, 1));
}

const PARAMS: u64 = 0x9000;

fn params(population: u32, offset_population: u64, offset_position: u64, at: [f32; 3]) -> Blocks {
    let mut memory = Blocks::default();
    memory.block(PARAMS, 0x700);
    memory.put(PARAMS + offset_population, &population.to_le_bytes());
    let bytes: Vec<u8> = at.iter().flat_map(|v| v.to_le_bytes()).collect();
    memory.put(PARAMS + offset_position, &bytes);
    memory
}

#[test]
fn the_params_are_read_where_the_creators_read_them() {
    let rule = Mutex::new(rule(true, false, false, true));
    // A vehicle's field keeps only its low four bits, as the game does.
    let vehicle = params(
        0x12,
        field::VEHICLE_POPULATION,
        field::VEHICLE_POSITION,
        THEIRS,
    );
    assert_eq!(
        decide(&vehicle, &rule, PARAMS, true),
        Some(2 | REFUSED_FLAG)
    );
    let vehicle = params(2, field::VEHICLE_POPULATION, field::VEHICLE_POSITION, MINE);
    assert_eq!(decide(&vehicle, &rule, PARAMS, true), Some(2));
    let ped = params(5, field::PED_POPULATION, field::PED_POSITION, THEIRS);
    assert_eq!(decide(&ped, &rule, PARAMS, false), Some(5 | REFUSED_FLAG));
    // Params that cannot be read are passed on.
    assert_eq!(decide(&Blocks::default(), &rule, PARAMS, false), None);
}

#[test]
fn the_sites_call_their_targets_and_lie_in_the_image() {
    let calls = PED_CREATOR_CALLS
        .into_iter()
        .zip(PED_CREATOR_CALL_BYTES)
        .map(|(site, bytes)| (site, bytes, PED_CREATOR))
        .chain([(
            VEHICLE_MAY_BE_MADE_CALL,
            VEHICLE_MAY_BE_MADE_BYTES,
            VEHICLE_MAY_BE_MADE,
        )]);
    for (site, call, target) in calls {
        for offset in [site, target] {
            assert!(offset > 0x1000 && offset + 8 <= crate::image::MIN_IMAGE_SIZE);
        }
        assert_eq!(call[0], 0xE8);
        let rel = i32::from_le_bytes(call[1..].try_into().unwrap());
        assert_eq!(
            site.wrapping_add(5).wrapping_add_signed(i64::from(rel)),
            target
        );
    }
}

#[test]
fn the_replacements_have_the_targets_signatures() {
    let _: extern "C" fn(u64, u64) -> u64 = ped;
    let _: extern "C" fn(u64) -> u8 = vehicle_may_be_made;
}
