// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What is wrong with a file is said with its line and column, and what was probably meant.
use super::*;

/// The one problem of a server.toml with `text`.
fn problem(text: &str) -> String {
    let problems = problems_of(text);
    assert_eq!(problems.len(), 1, "{text}\n{problems:?}");
    problems[0].clone()
}

/// Each text of a server.toml with the one problem it has.
fn assert_problems(cases: &[(&str, &str)]) {
    for (text, wanted) in cases {
        assert_eq!(problem(text), format!("server.toml:{wanted}"));
    }
}

#[test]
fn a_name_the_server_does_not_know_says_what_was_meant() {
    assert_problems(&[
        (
            "\n[visiblity]\nrays = 600",
            "2:1: there is no table [visiblity]; did you mean [visibility]?",
        ),
        ("[garage]\nprice = 1", "1:1: there is no table [garage]"),
        (
            "[anticheat.categoris]\ncombat = \"live\"",
            "1:1: there is no table [anticheat.categoris]; did you mean [anticheat.categories]?",
        ),
        (
            "[visibility]\nrays = 600\n  lookahed_ms = 5",
            "3:3: [visibility] has no key lookahed_ms; did you mean lookahead_ms?",
        ),
        (
            "[server]\nrays = 600",
            "2:1: rays is a key of [visibility], not of [server]",
        ),
        (
            "[voice]\nenabled = true",
            "2:1: enabled is a key of [assets], [death], [money], [phone], [portal_control], [visibility] or [world_events], not of [voice]",
        ),
        (
            "[server]\nsv_maxclients = 8",
            "2:1: sv_maxclients is the console's name; in server.toml it is max_players under [server]",
        ),
        (
            "banks = true\n",
            "1:1: banks is a key of [places]: write it below that line",
        ),
        (
            "ensure = \"chat\"",
            "1:1: ensure is not a key above the first [table] line",
        ),
        (
            "[server]\nname = \"x\"\ninclude = [\"a.toml\"]",
            "3:1: include is written above the first [table] line",
        ),
        (
            "phone = false",
            "1:1: [phone] is a table, not true or false; its switch is enabled under [phone]",
        ),
        (
            "[[server]]\nname = \"x\"",
            "1:1: [server] is a table, not a list",
        ),
    ]);
}

#[test]
fn a_value_of_another_kind_says_what_the_key_takes() {
    assert_problems(&[
        (
            "[visibility]\nrays = \"600\"",
            "2:8: visibility.rays takes a whole number (rays = 600), not text",
        ),
        (
            "[visibility]\nrays = 1.5",
            "2:8: visibility.rays takes a whole number (rays = 600), not a number with decimals",
        ),
        (
            "[visibility]\nmargin = true",
            "2:10: visibility.margin takes a number (margin = 3), not true or false",
        ),
        (
            "[places]\nbanks = \"on\"",
            "2:9: places.banks takes true or false, not text",
        ),
        (
            "[combat]\nweapons_from_game = false",
            "2:21: combat.weapons_from_game takes \"on\", \"log\" or \"off\", in quotes, not true or false",
        ),
        (
            "[radio]\nstation_name = 5",
            "2:16: radio.station_name takes text in quotes, not a whole number",
        ),
        (
            "[network]\nstun = \"a:1\"",
            "2:8: network.stun takes a list of words without spaces, each in quotes ([\"one\", \"two\"]), not text",
        ),
        (
            "[death]\nrespawn_points = [[1, 2, \"3\"]]",
            "2:18: death.respawn_points takes a list of places, each [x, y, z] or [x, y, z, heading] in numbers",
        ),
    ]);
}

#[test]
fn a_value_out_of_range_says_the_range() {
    assert_problems(&[
        (
            "[visibility]\nrays = 49",
            "2:8: visibility_rays must be a whole number, 50 to 5000 rays",
        ),
        (
            "[visibility]\nrays = -1",
            "2:8: visibility_rays must be a whole number, 50 to 5000 rays",
        ),
        (
            "[voice]\nradius = nan",
            "2:10: voice_radius must be 1 to 100 metres",
        ),
        (
            "[visibility]\nhit_cover = \"Log\"",
            "2:13: visibility.hit_cover must be \"off\", \"log\" or \"refuse\"",
        ),
        (
            "[updates]\nchannel = \"beta\"",
            "2:11: updates.channel must be \"release\" or \"dev\"",
        ),
        (
            "[network]\nstun = [\"a:1\", \"b:1\", \"c:1\", \"d:1\", \"e:1\"]",
            "2:8: sv_stun takes up to 4 words",
        ),
        (
            "[radio]\nstation_name = \"a\\nb\"",
            "2:16: radio_station_name takes up to 1024 characters on one line",
        ),
        (
            "[server]\nmax_players = 2049",
            "2:15: server.max_players must be a whole number, 1 to 2048",
        ),
        (
            "[server]\nname = \"\"",
            "2:8: server.name takes 1 to 64 characters on one line, in quotes",
        ),
        (
            "[network]\nlisten = \"nowhere\"",
            "2:10: network.listen takes one address and port in quotes, such as \"0.0.0.0:46060\"",
        ),
        (
            "[players]\nblocked_names = [\"fine\", \"two words\"]",
            "2:26: a blocked name is one word of up to 20 characters",
        ),
        (
            "[resources]\nstart = \"chat\"",
            "2:9: resources.start takes a list ([\"one\", \"two\"]), not text",
        ),
    ]);
    let resource = problem("[resources]\nstart = [\"core\",\n  \"PolyZone\"]");
    assert!(
        resource.starts_with("server.toml:3:3: ") && resource.contains("has capital letters"),
        "{resource}"
    );
}

#[test]
fn the_owner_s_own_tables_say_what_they_take() {
    assert_problems(&[
        (
            "[visibility.occluders.wall]\ncenter = [1, 2]\nsize = [1, 1, 1]",
            "2:10: a box's center takes three numbers, [x, y, z], in metres",
        ),
        (
            "[visibility.occluders.wall]\nsize = [1, 1, 1]",
            "1:1: the box wall needs center too",
        ),
        (
            "[visibility.occluders]\nwall = 5",
            "2:1: a box is a table of its own: [visibility.occluders.wall], with center and size",
        ),
        (
            "[world_events.free_zones]\nspawn = 5",
            "2:1: a zone is a table of its own: [world_events.free_zones.spawn], with center and radius",
        ),
        (
            "[world_events.free_zones.spawn]\ncenter = [1, 2, 3]",
            "1:1: the zone spawn needs radius too",
        ),
        (
            "[world_events.free_zones.spawn]\ncenter = [1, 2, 3]\nradius = \"far\"",
            "3:10: a zone's radius takes a number of metres",
        ),
        (
            "[world_events.free_zones.spawn]\ncenter = [1, 2, 3]\nradius = 0.5",
            "1:1: the radius must be 1 to 10000 metres",
        ),
        (
            "[variables]\npopulation_crowd = 2",
            "2:1: population_crowd is the server's own setting, not a variable; write population_crowd under [world]",
        ),
        (
            "[variables]\nsv_hostname = \"x\"",
            "2:1: sv_hostname is the server's own setting, not a variable; write name under [server]",
        ),
        (
            "[variables.garage.prices]\ncar = 1",
            "1:1: [variables.garage.prices] is one table too deep: write [variables.garage]",
        ),
        (
            "[variables]\n\"two words\" = 1",
            "2:1: a variable's name, with its table's, is up to 64 letters, digits, _ - . or :",
        ),
        (
            "[variables]\nlist = [1]",
            "2:8: the variable list takes text in quotes, a number, true or false",
        ),
    ]);
}

#[test]
fn a_secret_is_in_its_own_file_only() {
    assert_problems(&[(
        "[server]\nlicense_key = \"romevi_sk_hidden\"",
        "2:1: license_key belongs in secrets.toml, under [server], so that this file can be shared; move the line there",
    )]);
    let other = problems_in(
        SECRETS_FILE,
        "[server]\nname = \"x\"\n[places]\nbanks = true",
    );
    assert_eq!(
        other[0],
        "secrets.toml:2:1: secrets.toml holds only license_key under [server], password under [database], password under [rcon], relay_secret under [network] and [variables]; server.name belongs in server.toml"
    );
    assert_eq!(other.len(), 2);
}

#[test]
fn everything_wrong_in_every_file_is_said_at_once() {
    let folder = Scratch::with(&[
        (
            CONFIG_FILE,
            "include = [\"one.toml\", \"broken.toml\"]\n[server]\nmax_players = 0\nnme = \"x\"\n",
        ),
        ("one.toml", "[voice]\nradius = 500\n"),
        ("broken.toml", "[voice]\nradius =\n[voice]\n"),
        (SECRETS_FILE, "[server]\nlicense_key = \"hunter2\"\n"),
    ]);
    let problems = folder.problems();
    let places: Vec<&str> = problems
        .iter()
        .map(|line| line.split(": ").next().unwrap())
        .collect();
    assert_eq!(
        places,
        [
            "one.toml:2:10",
            "broken.toml:2:9",
            "broken.toml:3:2",
            "server.toml:3:15",
            "server.toml:4:1",
            "secrets.toml:2:15",
        ],
        "{problems:?}"
    );
    assert!(problems[5].contains("license_key must be the key from the portal"));
    assert!(!problems.concat().contains("hunter2"));
}
