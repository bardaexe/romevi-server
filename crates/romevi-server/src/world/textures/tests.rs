// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

/// The map every game was ordered, if one was.
fn sent(decisions: &Decisions) -> Option<Vec<(u64, String)>> {
    decisions.everyone.iter().find_map(|order| match order {
        Order::TextureReplacements(map) => Some(
            map.entries
                .iter()
                .map(|entry| (entry.original, entry.texture.clone()))
                .collect(),
        ),
        _ => None,
    })
}

fn streaming(names: &[&str]) -> Textures {
    let mut textures = Textures::default();
    let names = names.iter().map(|name| (*name).to_owned()).collect();
    textures.streamed(names, &[]);
    textures
}

#[test]
fn a_replacement_belongs_to_its_resource_and_the_one_before_comes_back() {
    let mut textures = streaming(&["ad_summer", "ad_winter"]);
    let decided = textures.replace("ads", 7, "Ad_Summer", true).unwrap();
    assert_eq!(sent(&decided), Some(vec![(7, "ad_summer".into())]));
    assert_eq!(textures.replacement(7), Some("ad_summer"));
    // A second resource wins while it runs.
    let decided = textures.replace("winter", 7, "ad_winter", true).unwrap();
    assert_eq!(sent(&decided), Some(vec![(7, "ad_winter".into())]));
    assert_eq!(textures.replacements()[0].resource, "winter");
    // Setting the same again sends nothing.
    let again = textures.replace("winter", 7, "ad_winter", true).unwrap();
    assert_eq!(sent(&again), None);
    // It stops: the first one's shows again.
    let decided = textures.resource_stopped("winter");
    assert_eq!(sent(&decided), Some(vec![(7, "ad_summer".into())]));
    // A restore takes only the caller's own.
    assert!(textures.restore("winter", 7).is_none());
    let decided = textures.restore("ads", 7).unwrap();
    assert_eq!(sent(&decided), Some(vec![]));
    assert_eq!(textures.replacement(7), None);
    assert!(textures.for_join().is_none());
}

#[test]
fn only_a_streamed_texture_replaces_and_only_where_the_owner_allows() {
    let mut textures = streaming(&["ad_summer"]);
    assert_eq!(
        textures.replace("ads", 7, "ad_summer", false).err(),
        Some(Refusal::Forbidden)
    );
    assert_eq!(
        textures.replace("ads", 7, "nowhere", true).err(),
        Some(Refusal::NotStreamed)
    );
    assert!(textures.replacements().is_empty());
}

#[test]
fn a_manifest_s_replace_is_an_entry_of_its_resource_below_a_script_s() {
    let mut textures = Textures::default();
    let names = ["road_sign_a", "ad_summer"].map(str::to_owned).into();
    let listed = [("signs".to_owned(), "Road_Sign_A".to_owned())];
    let decided = textures.streamed(names, &listed);
    let key = romevi_natives::texture_key("road_sign_a");
    assert_eq!(sent(&decided), Some(vec![(key, "road_sign_a".into())]));
    // A script's replacement of the same original wins over the manifest's.
    textures.replace("ads", key, "ad_summer", true).unwrap();
    assert_eq!(textures.replacement(key), Some("ad_summer"));
    // The streamed set is told again (another resource started): the order holds.
    let names = ["road_sign_a", "ad_summer"].map(str::to_owned).into();
    let again = textures.streamed(names, &listed);
    assert_eq!(sent(&again), None);
    assert_eq!(textures.replacement(key), Some("ad_summer"));
    textures.resource_stopped("ads");
    assert_eq!(textures.replacement(key), Some("road_sign_a"));
    textures.resource_stopped("signs");
    assert!(textures.replacements().is_empty());
}

#[test]
fn a_joining_game_is_sent_the_whole_map() {
    let mut textures = streaming(&["ad_summer"]);
    textures.replace("ads", 1, "ad_summer", true).unwrap();
    textures.replace("ads", 2, "ad_summer", true).unwrap();
    let Some(Order::TextureReplacements(map)) = textures.for_join() else {
        panic!("no map");
    };
    assert_eq!(map.entries.len(), 2);
    assert!(map.checked());
}

#[test]
fn the_server_keeps_at_most_4096_replacements() {
    let mut textures = streaming(&["a"]);
    for original in 0..MAX_TEXTURE_REPLACEMENTS as u64 {
        textures.replace("many", original, "a", true).unwrap();
    }
    assert_eq!(
        textures.replace("many", u64::MAX, "a", true).err(),
        Some(Refusal::Full)
    );
    // One it keeps already can still change hands.
    assert!(textures.replace("other", 0, "a", true).is_ok());
    let Some(Order::TextureReplacements(map)) = textures.for_join() else {
        panic!("no map");
    };
    assert!(map.checked());
    assert!(
        ToClient::Order(Order::TextureReplacements(map))
            .encode()
            .is_ok()
    );
}

#[test]
fn a_map_that_would_not_fit_one_packet_is_refused() {
    let long = "a".repeat(MAX_TEXTURE_NAME);
    let mut textures = streaming(&[&long]);
    let mut refused = None;
    for original in 0..MAX_TEXTURE_REPLACEMENTS as u64 {
        if let Err(why) = textures.replace("many", u64::MAX - original, &long, true) {
            refused = Some((original, why));
            break;
        }
    }
    let (at, why) = refused.expect("a full packet refuses");
    assert_eq!(why, Refusal::Full);
    assert_eq!(textures.replacements().len() as u64, at);
    let Some(order) = textures.for_join() else {
        panic!("no map");
    };
    assert!(ToClient::Order(order).encode().is_ok());
}
