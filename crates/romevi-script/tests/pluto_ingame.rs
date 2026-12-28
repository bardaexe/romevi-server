// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! In-game functions written in Pluto: their text is found in the script, a game compiles it in
//! the resource's language mode, and it runs there as it was written.
use romevi_script::{Outbound, Runtime, ingame::game::Runner};
use romevi_session::{
    packet::{Function, Keys, ToServer},
    resource::{ResourceInfo, cache::CachedResource},
};
use serde_json::json;
use std::time::Duration;

const PLAYER: u64 = 1;
const FRAME: Duration = Duration::from_millis(16);
const SHARE: Duration = Duration::from_millis(50);

/// What a resource defined, each function with its language mode, and what it logged.
type Started = (Vec<(Function, bool)>, Vec<String>);

/// A resource whose manifest starts with `mode`, started for one player: what it defined, each
/// with its mode, and what it logged; or why it did not start.
fn defined(mode: &str, script: &str) -> Result<Started, String> {
    let mut runtime = Runtime::new();
    runtime.player_joined(PLAYER);
    let file = |path: &str, text: String| (path.to_owned(), text.into_bytes());
    let bundle = CachedResource {
        info: ResourceInfo {
            name: "hud".into(),
            version_hash: String::new(),
        },
        files: [
            file("manifest.toml", format!("{mode}\nscripts = ['server.lua']")),
            file("server.lua", script.to_owned()),
        ]
        .into(),
    };
    runtime.start(&bundle).map_err(|error| error.to_string())?;
    let (mut functions, mut logs) = (Vec::new(), Vec::new());
    for outbound in runtime.drain() {
        match outbound {
            Outbound::Define {
                function,
                compatible,
                ..
            } => functions.push((function, compatible)),
            Outbound::Log { message, .. } => logs.push(message),
            _ => {}
        }
    }
    Ok((functions, logs))
}

/// What the function `name` gives a server that runs it with `args` in a game that has all of
/// `functions`.
fn run(functions: &[(Function, bool)], name: &str, args: serde_json::Value) -> serde_json::Value {
    let mut game = Runner::new(None);
    for (function, compatible) in functions {
        game.define("hud", function, *compatible);
    }
    // The last of that name: a resource that came back defined it again.
    let (function, _) = functions
        .iter()
        .rev()
        .find(|(function, _)| function.names.iter().any(|known| known == name))
        .unwrap_or_else(|| panic!("no in-game function {name}"));
    let args = args.as_array().unwrap().clone();
    game.run("hud", PLAYER, &function.hash, args);
    let mut now = Duration::ZERO;
    let mut turn = game.take();
    for _ in 0..3 {
        now += FRAME;
        game.frame(now, Keys::default(), SHARE);
        let next = game.take();
        turn.errors.extend(next.errors);
        turn.packets.extend(next.packets);
    }
    assert!(turn.errors.is_empty(), "{name}: {:?}", turn.errors);
    let done = turn.packets.into_iter().find_map(|packet| match packet {
        ToServer::Done { results, .. } => Some(serde_json::to_value(results).unwrap()),
        ToServer::Failed { error, .. } => panic!("{name}: {error}"),
        _ => None,
    });
    done.unwrap_or_else(|| panic!("{name} did not end"))
}

const PLUTO: &str = r#"
Short = InGameFunction(|a, b| -> a + b)
Block = InGameFunction(|list| -> do
    local total = 0
    for _, n in ipairs(list) do
        if n < 0 do continue end
        total += n
    end
    return total
end)
Kind = InGameFunction(function(kind)
    kind //= 2 -- a line with // and != in it
    switch kind do
        case 1: return "one"
        default: return [[other end]]
    end
end)
Car = InGameFunction(function(name)
    local class Vehicle
        name = "?"
        function Named(value) self.name = value return self end
    end
    return (new Vehicle()):Named(name).name
end)
Text = InGameFunction(function(name, box)
    return $"{name} has {box?.count ?? "no"} {"}"}"
end)
Nested = InGameFunction(function(n) local twice = |x| -> x * 2 return twice(n) != n end)
"#;

#[test]
fn pluto_s_syntax_runs_in_a_game_as_written() {
    let (functions, logs) = defined("", PLUTO).unwrap();
    assert_eq!(logs, [""; 0]);
    assert_eq!(functions.len(), 6);
    for (name, args, expected) in [
        ("Short", json!([2, 3]), json!([5])),
        ("Block", json!([[1, -5, 3]]), json!([4])),
        ("Kind", json!([2]), json!(["one"])),
        ("Kind", json!([8]), json!(["other end"])),
        ("Car", json!(["bus"]), json!(["bus"])),
        (
            "Text",
            json!(["Ana", { "count": 2 }]),
            json!(["Ana has 2 }"]),
        ),
        ("Text", json!(["Ana"]), json!(["Ana has no }"])),
        ("Nested", json!([4]), json!([true])),
    ] {
        assert_eq!(run(&functions, name, args), expected, "{name}");
    }
}

#[test]
fn the_resource_s_language_mode_goes_with_its_functions() {
    let script = "Names = InGameFunction(function(new)
        local class, parent = new, 1
        return class + parent
    end)";
    let (functions, _) = defined("compatible_mode = true", script).unwrap();
    assert!(functions.iter().all(|(_, compatible)| *compatible));
    assert_eq!(run(&functions, "Names", json!([2])), json!([3]));
    let (functions, _) = defined("", "Plain = InGameFunction(function() return 1 end)").unwrap();
    assert!(functions.iter().all(|(_, compatible)| !*compatible));
}

#[test]
fn a_resource_that_comes_back_in_the_other_mode_gets_a_new_state() {
    let (before, _) = defined("", "One = InGameFunction(function() return _VERSION end)").unwrap();
    let script = "One = InGameFunction(function() local a = new return a == nil end)";
    let (after, _) = defined("compatible_mode = true", script).unwrap();
    // The same game, whose resource restarted with a changed manifest: the old functions are gone
    // with the old state, and the new text compiles.
    let both: Vec<_> = before.into_iter().chain(after).collect();
    assert_eq!(run(&both, "One", json!([])), json!([true]));
}

#[test]
fn a_function_the_game_would_read_otherwise_is_refused_with_the_reason() {
    let script = "local new = |x| -> x\nUses = InGameFunction(function(x) return new(x) end)";
    let error = defined("", script).expect_err("a captured local is refused");
    assert!(error.contains("`new`"), "{error}");
    let script = "pluto_use new = false\nfunction new(x) return x end\n\
                  Uses = InGameFunction(function(x) return new(x) end)";
    let error = defined("", script).expect_err("the text alone is no Pluto");
    assert!(error.contains("compiled on its own"), "{error}");
    assert!(error.contains("compatible_mode"), "{error}");
}
