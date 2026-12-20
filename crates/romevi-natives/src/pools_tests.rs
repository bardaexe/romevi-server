// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pool handles: the table's column, the check, and what a call hands the check. Nothing here
//! needs the game.

use super::pools::{NotAHandle, Pool, PoolHandle, admit};
use super::table::Table;
use super::*;
use serde_json::json;

/// A table of one synthetic native: `parameters` and `layouts` and `pools` as the columns write
/// them.
fn parsed(parameters: &str, layouts: &str, pools: &str) -> Result<Table, String> {
    let line = format!(
        "5EED000000000001\t0\tMISC\tSYNTHETIC\ttraced\tvoid\t{parameters}\t\t\t{layouts}\t{pools}\n"
    );
    Table::parse(Box::leak(line.into_boxed_str()))
}

fn synthetic(parameters: &str, layouts: &str, pools: &str) -> &'static Native {
    let table = Box::leak(Box::new(parsed(parameters, layouts, pools).unwrap()));
    &table.all()[0]
}

#[test]
fn the_column_names_each_parameter_its_pool() {
    let native = synthetic(
        "f:float,volume:Volume,args:Any*,instance:int",
        "args=in40",
        "volume=handles;args+8=instances!;args+c=interiors;instance=instances!",
    );
    assert_eq!(
        native.pools,
        [
            PoolHandle {
                parameter: 1,
                offset: None,
                pool: Pool::Handles,
                live: false
            },
            PoolHandle {
                parameter: 2,
                offset: Some(8),
                pool: Pool::Instances,
                live: true
            },
            PoolHandle {
                parameter: 2,
                offset: Some(0xC),
                pool: Pool::Interiors,
                live: false
            },
            PoolHandle {
                parameter: 3,
                offset: None,
                pool: Pool::Instances,
                live: true
            },
        ]
    );
    assert!(native.takes_pool_handle(1) && native.takes_pool_handle(3));
    assert!(!native.takes_pool_handle(0) && !native.takes_pool_handle(2));
    // Ten columns: no pools.
    let line = "5EED000000000001\t0\tMISC\tSYNTHETIC\ttraced\tvoid\tvolume:Volume\t\t\t\n";
    assert!(Table::parse(line).unwrap().all()[0].pools.is_empty());
}

#[test]
fn every_bad_entry_is_refused_at_load() {
    let parameters = "f:float,b:BOOL,key:Hash64,ped:Ped,args:Any*,plain:Any*,volume:Volume";
    for bad in [
        "missing=handles",
        "volume=nowhere",
        "volume=handles!!",
        "volume",
        "=handles",
        // Not a one-cell whole number.
        "f=handles",
        "b=handles",
        "key=handles",
        "ped=handles",
        // A pointer is only a field of its buffer; a field only of a laid-out pointer.
        "args=handles",
        "plain+8=handles",
        "volume+8=handles",
        "args+zz=handles",
        // Past the buffer.
        "args+1fd=handles",
        // Twice.
        "volume=handles;volume=handles",
        "args+8=handles;args+8=texts",
    ] {
        assert!(parsed(parameters, "args=in40", bad).is_err(), "{bad}");
    }
    assert!(parsed(parameters, "args=in40", "args+1fc=handles;args+8=texts").is_ok());
}

#[test]
fn the_built_in_table_holds_the_pool_handles() {
    let table = table();
    let mut counts = std::collections::HashMap::new();
    for native in table.all() {
        for entry in &native.pools {
            *counts.entry(entry.pool).or_insert(0) += 1;
        }
    }
    assert!(counts[&Pool::Handles] >= 215, "{counts:?}");
    assert!(counts[&Pool::Instances] >= 20, "{counts:?}");
    assert!(counts[&Pool::Interiors] >= 13, "{counts:?}");
    assert!(counts[&Pool::Texts] >= 1, "{counts:?}");

    let parent = table.find("_SET_INSTANCE_PARENT").unwrap();
    assert_eq!(parent.pools.len(), 2);
    assert!(
        parent
            .pools
            .iter()
            .all(|entry| entry.live && entry.pool == Pool::Instances)
    );
    for (native, parameter, pool) in [
        ("SET_INTERIOR_ACTIVE", "interior", Pool::Interiors),
        ("_SET_INSTANCE_ENABLED", "instance", Pool::Instances),
        ("_IS_ENTITY_INSIDE_VOLUME", "volume", Pool::Handles),
        ("GET_MATCHING_ENTITIES", "itemSet", Pool::Handles),
        ("DESTROY_ITEMSET", "itemset", Pool::Handles),
    ] {
        let native = table.find(native).unwrap();
        let index = native
            .parameters
            .iter()
            .position(|p| p.name == parameter)
            .unwrap();
        assert!(
            native
                .pools
                .iter()
                .any(|entry| entry.parameter == index && entry.pool == pool && !entry.live),
            "{}.{parameter}",
            native.name
        );
        assert!(
            native
                .limit_note()
                .unwrap()
                .contains(&format!("`{parameter}` takes a handle the game gave")),
            "{}",
            native.name
        );
    }
}

fn entry(pool: Pool, live: bool) -> PoolHandle {
    PoolHandle {
        parameter: 0,
        offset: None,
        pool,
        live,
    }
}

const CAPACITY: u32 = 256;
const LIVE: u32 = 0xFF_FFFF;

/// A handle of `slot` with generation `generation`.
fn handle(slot: u32, generation: u32) -> u32 {
    slot << pools::SLOT_SHIFT | generation
}

fn unasked(_: u32) -> Option<u32> {
    panic!("the word was asked for")
}

#[test]
fn a_slot_inside_the_pool_passes_and_one_past_it_is_refused() {
    for pool in Pool::ALL {
        let entry = entry(pool, false);
        assert_eq!(
            admit(handle(CAPACITY - 1, 3), &entry, CAPACITY, LIVE, unasked),
            Ok(())
        );
        assert_eq!(
            admit(handle(CAPACITY, 3), &entry, CAPACITY, LIVE, unasked),
            Err(NotAHandle::PastTheEnd {
                slot: CAPACITY,
                capacity: CAPACITY
            })
        );
        // 0 is slot 0: inside every pool.
        assert_eq!(admit(0, &entry, CAPACITY, LIVE, unasked), Ok(()));
    }
}

#[test]
fn only_the_shared_pool_takes_minus_one_as_none() {
    assert_eq!(
        admit(
            u32::MAX,
            &entry(Pool::Handles, false),
            CAPACITY,
            LIVE,
            unasked
        ),
        Ok(())
    );
    for pool in [Pool::Instances, Pool::Interiors, Pool::Texts] {
        assert!(matches!(
            admit(u32::MAX, &entry(pool, false), CAPACITY, LIVE, unasked),
            Err(NotAHandle::PastTheEnd {
                slot: 0xFF_FFFF,
                ..
            })
        ));
    }
}

#[test]
fn a_strict_entry_takes_only_a_live_handle() {
    let strict = entry(Pool::Instances, true);
    let generation = 5;
    let word = |slot: u32| -> Option<u32> {
        assert!(slot < CAPACITY, "slot {slot} was read");
        match slot {
            // Live, generation 5.
            7 => Some(LIVE | generation << pools::WORD_GENERATION_SHIFT),
            // Free.
            8 => Some(generation << pools::WORD_GENERATION_SHIFT),
            _ => None,
        }
    };
    assert_eq!(
        admit(handle(7, generation), &strict, CAPACITY, LIVE, word),
        Ok(())
    );
    assert_eq!(
        admit(handle(7, generation + 1), &strict, CAPACITY, LIVE, word),
        Err(NotAHandle::NotLive { slot: 7 })
    );
    assert_eq!(
        admit(handle(8, generation), &strict, CAPACITY, LIVE, word),
        Err(NotAHandle::NotLive { slot: 8 })
    );
    assert_eq!(
        admit(handle(9, generation), &strict, CAPACITY, LIVE, word),
        Err(NotAHandle::NotLive { slot: 9 })
    );
    // Past the end: the word is never read.
    assert!(matches!(
        admit(
            handle(CAPACITY + 1, generation),
            &strict,
            CAPACITY,
            LIVE,
            word
        ),
        Err(NotAHandle::PastTheEnd { .. })
    ));
}

#[test]
fn a_call_hands_the_check_the_cell_or_its_buffer_s_dword() {
    let native = synthetic(
        "f:float,ped:Ped,volume:Volume,args:Any*",
        "args=in40",
        "volume=handles;args+8=instances",
    );
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let filled = json!({"struct": {"size": 0x40, "set": [[8, "int", 0x1234]]}});
    let call = marshal(
        native,
        &[json!(1.5), json!(null), json!(-1), filled],
        &mut scratch,
    )
    .unwrap();
    let handles: Vec<(usize, u32)> = call
        .pool_handles()
        .map(|(index, _, value)| (index, value))
        .collect();
    assert_eq!(handles, [(2, u32::MAX), (3, 0x1234)]);
    drop(call);
    // A buffer the resource did not fill: zero.
    let call = marshal(
        native,
        &[json!(0.0), json!(null), json!(0x300), json!(null)],
        &mut scratch,
    )
    .unwrap();
    let handles: Vec<(usize, u32)> = call
        .pool_handles()
        .map(|(index, _, value)| (index, value))
        .collect();
    assert_eq!(handles, [(2, 0x300), (3, 0)]);
}

#[test]
fn a_pool_handle_typed_any_takes_a_whole_number_only() {
    let native = synthetic("handle:Any,other:Any", "", "handle=handles");
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    for given in [json!("text"), json!(1.5)] {
        let error = prepare(native, &[given.clone(), json!(0)]).unwrap_err();
        assert!(error.contains("argument 1"), "{error}");
        assert!(
            matches!(
                marshal(native, &[given.clone(), json!(0)], &mut scratch),
                Err(Failure::Refused(error)) if error.contains("argument 1")
            ),
            "{given}"
        );
        // The other `Any` still takes it.
        assert!(prepare(native, &[json!(7), given.clone()]).is_ok());
        assert!(marshal(native, &[json!(7), given], &mut scratch).is_ok());
    }
    assert_eq!(
        prepare(native, &[json!(0x100), json!(0)]).unwrap()[0],
        json!(0x100)
    );
}
