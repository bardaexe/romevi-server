// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The built-in character screen (`builtin/resources/character`) as the server runs it: in the
//! resource host, with a game mode that spawns players as they join, driven by its page's calls
//! as a player's game sends them. And its data, read by Lua as the resource reads it.
use super::host::Host;
use romevi_script::ScriptPlayer;
use romevi_session::Look;
use romevi_session::packet::{ToClient, ToServer};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);
/// The scripts' clock, in milliseconds: every host's ticks move it on.
static CLOCK: AtomicU64 = AtomicU64::new(0);
/// One server tick, in milliseconds.
const TICK_MS: u64 = 20;
/// Ticks enough for the screen's scripts to build both catalogues (a part, or 400 options, a
/// tick: about 120 ticks with every style).
const SETTLE_TICKS: u64 = 300;

/// The male body, and the first male face's head and the piece always worn under the clothes.
const MALE: u64 = 0xF696_E2E6_6386_F821;
const FIRST_HEAD: u32 = 0xE90B_86E6;
const UNDER: u32 = 0xC3DD_28E1;
/// A hairstyle of the female body's own list, and a tattoo and a piercing of the city's people.
const FEMALE_HAIR: u32 = 0x5334_2544;
const STREET_TATTOO: u32 = 0xB18C_FC9A;
const STREET_PIERCING: u32 = 0xC92F_F404;
/// The most a page message may be (`Nui.Send`).
const MOST_MESSAGE: usize = 256 * 1024;

fn source() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../builtin/resources/character")
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A resources folder with the character screen and a mode that spawns players as they join,
/// and the server they run on.
struct Fixture {
    root: PathBuf,
    server: crate::Server,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-character-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        copy(&source(), &root.join("character"));
        let mode = root.join("mode");
        std::fs::create_dir_all(&mode).unwrap();
        std::fs::write(mode.join("manifest.lua"), "scripts { 'server.lua' }").unwrap();
        std::fs::write(
            mode.join("server.lua"),
            "Player.OnJoining(function(player) player:Spawn(Vector3(1, 2, 10)) end)",
        )
        .unwrap();
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        Self { root, server }
    }

    fn host(&self) -> Host {
        let host = Host::with_world(
            self.root.clone(),
            self.root.join("framework.sqlite"),
            vec!["character".into(), "mode".into()],
            Some(std::sync::Arc::downgrade(&self.server.shared)),
        )
        .unwrap();
        assert!(host.failed.is_empty(), "{:?}", host.failed);
        assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
        host
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: Some(format!("romevi:{id}")),
        coords: Some([1.0, 2.0, 10.0]),
        admin: false,
        account: Some(format!("acc{id}")),
        dead: Some(false),
        health: Some(200.0),
    }
}

/// The scripts' threads run on for [`SETTLE_TICKS`] ticks.
fn settle(host: &mut Host) {
    for _ in 0..SETTLE_TICKS {
        let now = CLOCK.fetch_add(TICK_MS, Ordering::Relaxed) + TICK_MS;
        host.runtime.tick(
            std::time::Duration::from_millis(now),
            std::time::Duration::from_millis(TICK_MS),
        );
    }
}

/// A turn of the server (the scripts' threads run on), then the page's messages to player 1
/// since the last call.
fn heard(host: &mut Host) -> Vec<ToClient> {
    settle(host);
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
    let bytes = host.pull(1);
    romevi_session::packet::lines(&bytes)
        .map(|line| ToClient::decode(line).unwrap())
        .collect()
}

/// The orders named `name` waiting for player 1's game, taken out, as their fields.
fn orders(host: &mut Host, name: &str) -> Vec<Value> {
    let Some(queue) = host.queues.get_mut(&1) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    queue.retain(|order| {
        if order.name() == name {
            found.push(crate::heard::as_event(order).args[0].clone());
            false
        } else {
            true
        }
    });
    found
}

/// The page's messages among `packets`.
fn messages(packets: &[ToClient]) -> Vec<Value> {
    packets
        .iter()
        .filter_map(|packet| match packet {
            ToClient::NuiMessage { resource, data } if resource == "character" => {
                Some(data.clone())
            }
            _ => None,
        })
        .collect()
}

/// The page calls the server.
fn call(host: &mut Host, name: &str, id: u64, body: Value) {
    let packet = ToServer::NuiCallback {
        resource: "character".into(),
        name: name.into(),
        id,
        body,
    };
    host.push(1, &packet.encode().unwrap()).unwrap();
}

#[test]
fn a_new_player_is_held_and_shown_the_screen_once_their_page_loaded() {
    let fixture = Fixture::new();
    let mut host = fixture.host();
    host.players(vec![player(1)]);
    host.in_world(1, true);
    let packets = heard(&mut host);
    assert!(orders(&mut host, "spawn").is_empty(), "the spawn waits");
    assert!(messages(&packets).is_empty(), "not before the page loaded");
    call(&mut host, "ready", 1, json!({}));
    let packets = heard(&mut host);
    let open = messages(&packets)
        .into_iter()
        .find(|message| message["action"] == "open")
        .expect("the screen opens");
    assert_eq!(open["body"], "m");
    assert_eq!(open["look"]["face"], format!("{FIRST_HEAD:08x}"));
    let tabs: Vec<&str> = open["catalogue"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tab| tab["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        tabs,
        [
            "face", "skin", "hair", "beard", "makeup", "body", "tattoos", "details", "outfit"
        ],
        "every style on the male body too: make-up and the details"
    );
    let size = serde_json::to_string(&open).unwrap().len();
    assert!(
        size < MOST_MESSAGE,
        "the open message fits a page message: {size} bytes"
    );
    let hair = &open["catalogue"][2]["parts"][0];
    assert_eq!(hair["id"], "hair");
    let short = hair["ids"].as_str().expect("the rest of the styles, short");
    assert_eq!(short.len() % 8, 0);
    assert_eq!(hair["made"].as_str().unwrap().len(), short.len() / 8);
    assert!(
        short.contains(&format!("{FEMALE_HAIR:08x}")),
        "the other body's hair"
    );
    assert!(packets.iter().any(|packet| matches!(
        packet,
        ToClient::NuiFocus {
            focus: true,
            cursor: true,
            ..
        }
    )));
    assert!(orders(&mut host, "spawn").is_empty(), "still held");
}

#[test]
fn done_with_rubbish_makes_a_whole_dressed_person_and_lets_the_spawn_go() {
    let fixture = Fixture::new();
    let mut host = fixture.host();
    host.players(vec![player(1)]);
    host.in_world(1, true);
    call(&mut host, "ready", 1, json!({}));
    heard(&mut host);
    // Unknown hashes, a female body's top, no shoes: what comes out is the catalogue's.
    call(
        &mut host,
        "done",
        2,
        json!({ "look": { "face": "zzzz", "top": "265441e1", "hair": "12345678", "shoes": null } }),
    );
    heard(&mut host);
    let look = orders(&mut host, "look").pop().expect("the player is made");
    assert_eq!(look["model"], json!(MALE));
    let pieces: Vec<u32> = serde_json::from_value(look["pieces"].clone()).unwrap();
    let made = Look::new(MALE, pieces.clone());
    assert_eq!(made.check(), Ok(()));
    assert_eq!(pieces[0], FIRST_HEAD, "the first face, the rubbish dropped");
    assert!(pieces.contains(&UNDER), "nobody is made bare");
    assert!(!pieces.contains(&0x2654_41E1), "not the other body's top");
    assert!(!pieces.contains(&0x1234_5678));
    assert!(
        orders(&mut host, "spawn").is_empty(),
        "held until it is made"
    );
    let token = look["token"].as_u64().unwrap() as u32;
    let answer = ToServer::LookMade {
        token,
        made: true,
        missing: vec![],
    };
    host.push(1, &answer.encode().unwrap()).unwrap();
    let packets = heard(&mut host);
    assert!(
        messages(&packets)
            .iter()
            .any(|message| message["action"] == "close")
    );
    assert_eq!(orders(&mut host, "spawn").len(), 1, "the spawn goes out");
    let kept = fixture.server.shared.looks().load("acc1").unwrap();
    assert_eq!(kept, Some(made), "kept for the account");
}

#[test]
fn done_with_the_other_body_s_and_the_city_s_styles_keeps_them() {
    let fixture = Fixture::new();
    let mut host = fixture.host();
    host.players(vec![player(1)]);
    host.in_world(1, true);
    call(&mut host, "ready", 1, json!({}));
    heard(&mut host);
    call(
        &mut host,
        "done",
        2,
        json!({ "look": {
            "hair": format!("{FEMALE_HAIR:08x}"),
            "tattoomore": format!("{STREET_TATTOO:08x}"),
            "piercings": format!("{STREET_PIERCING:08x}"),
            "tattooneck": format!("{STREET_PIERCING:08x}"),
        } }),
    );
    heard(&mut host);
    let look = orders(&mut host, "look").pop().expect("the player is made");
    assert_eq!(look["model"], json!(MALE));
    let pieces: Vec<u32> = serde_json::from_value(look["pieces"].clone()).unwrap();
    assert_eq!(Look::new(MALE, pieces.clone()).check(), Ok(()));
    for kept in [FEMALE_HAIR, STREET_TATTOO, STREET_PIERCING] {
        assert!(pieces.contains(&kept), "{kept:08x} kept");
    }
    assert_eq!(
        pieces
            .iter()
            .filter(|&&piece| piece == STREET_PIERCING)
            .count(),
        1,
        "a piercing is no neck tattoo"
    );
}

#[test]
fn a_player_with_a_look_is_not_held() {
    let fixture = Fixture::new();
    fixture
        .server
        .shared
        .looks()
        .save("acc1", &Look::new(MALE, vec![FIRST_HEAD, UNDER]))
        .unwrap();
    let mut host = fixture.host();
    host.players(vec![player(1)]);
    host.in_world(1, true);
    heard(&mut host);
    let look = orders(&mut host, "look")
        .pop()
        .expect("their look is made first");
    let answer = ToServer::LookMade {
        token: look["token"].as_u64().unwrap() as u32,
        made: true,
        missing: vec![],
    };
    host.push(1, &answer.encode().unwrap()).unwrap();
    call(&mut host, "ready", 1, json!({}));
    let packets = heard(&mut host);
    assert_eq!(orders(&mut host, "spawn").len(), 1);
    assert!(
        !messages(&packets)
            .iter()
            .any(|message| message["action"] == "open"),
        "no screen"
    );
}

/// The data, read by Lua as the resource reads it, checked by Lua.
#[test]
fn the_looks_and_the_sheets_hold_together() {
    let lua = romevi_script::mlua::Lua::new();
    let folder = source();
    for file in [
        "looks.lua",
        "every_style/styles.lua",
        "sheets.lua",
        "pieces.lua",
    ] {
        let text = std::fs::read_to_string(folder.join(file)).unwrap();
        lua.load(&text).set_name(file).exec().unwrap();
    }
    lua.load(
        r#"
        local AGES = { young = true, adult = true, old = true }
        local FACE = { 'head', 'eyes', 'teeth', 'caps', 'upper', 'lower', 'skin' }
        local function hash(value, where)
            assert(math.type(value) == 'integer' and value > 0 and value <= 0xFFFFFFFF, where)
        end
        for sex, one in pairs(Looks) do
            assert(math.type(one.model) == 'integer', sex)
            local heads = {}
            for i, face in ipairs(one.faces) do
                for _, name in ipairs(FACE) do hash(face[name], sex .. ' face ' .. i .. ' ' .. name) end
                assert(AGES[face.age], sex .. ' face ' .. i .. ' age')
                assert(not heads[face.head], sex .. ' face ' .. i .. ' twice')
                heads[face.head] = true
            end
            for part, list in pairs(one.parts) do
                local seen = {}
                for i, option in ipairs(list) do
                    local h = Pieces.hash(option)
                    hash(h, sex .. ' ' .. part .. ' ' .. i)
                    assert(not seen[h], sex .. ' ' .. part .. ' ' .. i .. ' twice')
                    seen[h] = true
                    if type(option) == 'table' then
                        assert(option.colour:match('^#%x%x%x%x%x%x$'), sex .. ' ' .. part .. ' colour')
                    end
                end
            end
            for part, sheet in pairs(Sheets[sex]) do
                local count = part == 'face' and #one.faces or #one.parts[part]
                assert(sheet.cols * sheet.rows >= count, sex .. ' sheet ' .. part .. ' too small')
            end
            -- The first look is whole, and every list it makes is a look the engine takes.
            local first = Pieces.list(sex, Pieces.first(sex))
            assert(#first > 10 and #first <= 64, sex .. ' first look')
            -- A look with something in every part is still one.
            local full = Pieces.first(sex)
            for _, part in ipairs(Pieces.order) do
                local options = Pieces.options(sex, part, true)
                if #options > 0 then full[part] = options[#options].hash end
            end
            local all = Pieces.list(sex, Pieces.checked(sex, full))
            assert(#all <= 64, sex .. ' a full look has ' .. #all .. ' pieces')
        end
        -- Every style: hashes, none twice in a part, none of the screen's own, a family for
        -- each hair colour.
        local own = {}
        for _, one in pairs(Looks) do
            for _, list in pairs(one.parts) do
                for _, option in ipairs(list) do own[Pieces.hash(option)] = true end
            end
        end
        for part, list in pairs(EveryStyle.parts) do
            assert(Pieces.styled(part), part .. ' is a part that takes every style')
            local seen = {}
            for i, h in ipairs(list) do
                hash(h, 'every ' .. part .. ' ' .. i)
                assert(not seen[h], 'every ' .. part .. ' ' .. i .. ' twice')
                assert(not own[h], 'every ' .. part .. ' ' .. i .. ' is the screen\'s own')
                seen[h] = true
            end
        end
        assert(#EveryStyle.haircolorFamilies == #EveryStyle.parts.haircolor, 'a family each')
        assert(EveryStyle.haircolorFamilies:match('^[1-7 ]*$'), 'families')
        "#,
    )
    .set_name("checks")
    .exec()
    .unwrap();
    // Every sheet a list names is there.
    let sheets: Vec<String> = lua
        .load(
            "local out = {} for _, one in pairs(Sheets) do for _, s in pairs(one) do \
             table.insert(out, s.src) end end return out",
        )
        .eval()
        .unwrap();
    assert!(!sheets.is_empty());
    for sheet in sheets {
        assert!(folder.join("ui").join(&sheet).is_file(), "{sheet}");
    }
}
