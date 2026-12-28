// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The owner's mods from the first entry to a blocked one, against an internet made of a table.
//! Every package is made here: a game file's header and zeros, or the headers of a library.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::anyhow;
use romevi_mods::blocked::{Blocked, BlockedFile, BlockedPage};
use romevi_mods::listing::Deliver;
use romevi_mods::sha256;
use serde_json::{Value, json};

use super::board::{Board, NEEDS_LAUNCHER, NOT_READY};
use super::desk::{Desk, Prepared, blocks, higher};
use super::lock::Lock;
use super::settings::{self, removed, written};
use super::source::Source;
use super::tool::{Add, Tool};
use super::web::Web;

/// A folder of a server, gone after the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("romevi-mods-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        std::fs::write(self.0.join(name), bytes).unwrap();
    }

    fn mods(&self, text: &str) {
        self.write(settings::FILE, text.as_bytes());
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The internet of a test.
#[derive(Clone, Default)]
struct Table(Arc<Mutex<BTreeMap<String, Vec<u8>>>>);

impl Table {
    fn put(&self, address: &str, bytes: &[u8]) {
        let mut table = self.0.lock().unwrap();
        table.insert(address.to_owned(), bytes.to_vec());
    }

    fn json(&self, address: &str, value: &Value) {
        self.put(address, value.to_string().as_bytes());
    }

    /// `someone/benches` on GitHub has `file` as `version`, its newest.
    fn release(&self, version: &str, owner: &str, file: &[u8]) {
        let api = "https://api.github.com/repos/someone/benches";
        let address = format!("https://github.com/someone/benches/releases/{version}.ztd");
        let release = json!({
            "tag_name": format!("v{version}"),
            "assets": [{
                "name": "benches.ztd",
                "size": file.len(),
                "browser_download_url": address,
                "digest": format!("sha256:{}", sha256(file)),
            }],
        });
        self.put(&address, file);
        self.json(&format!("{api}/releases/latest"), &release);
        self.json(&format!("{api}/releases/tags/v{version}"), &release);
        self.json(
            api,
            &json!({"owner": {"login": owner}, "license": {"spdx_id": "MIT"}}),
        );
    }
}

impl Web for Table {
    fn read(&self, address: &str, most: u64) -> anyhow::Result<Vec<u8>> {
        let table = self.0.lock().unwrap();
        let bytes = table.get(address).cloned();
        let bytes = bytes.ok_or_else(|| anyhow!("{address} answered HTTP 404"))?;
        assert!(bytes.len() as u64 <= most);
        Ok(bytes)
    }
}

/// A texture dictionary's header around zeros, `mark` in it so that two differ.
fn texture(mark: u8) -> Vec<u8> {
    let mut bytes = b"RSC8\x03\x1f\0\0\x10\0\0\0\0\0\0\0".to_vec();
    bytes.resize(32, 0);
    bytes[31] = mark;
    bytes
}

/// The headers of a library for 64-bit Windows, and nothing that runs.
fn library() -> Vec<u8> {
    let mut bytes = vec![0u8; 0x80];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[0x3C] = 0x40;
    bytes[0x40..0x46].copy_from_slice(b"PE\0\0\x64\x86");
    bytes[0x40 + 23] = 0x20;
    bytes
}

fn desk<'a>(folder: &'a Folder, web: &'a Table, blocked: Option<&'a Blocked>) -> Desk<'a> {
    Desk {
        folder: &folder.0,
        web,
        blocked,
    }
}

const BENCHES: &str = "[mod.benches]\nsource = \"github:someone/benches\"\n";

fn version_of(folder: &Path) -> String {
    Lock::read(folder).unwrap().mods["benches"]
        .now
        .version
        .clone()
}

#[test]
fn a_new_mod_takes_the_newest_version_and_stays_there() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.mods(BENCHES);
    web.release("1.0.0", "someone", &texture(1));
    let first = desk(&folder, &web, None).prepare().unwrap().set;
    let row = &first.mods[0].row;
    assert_eq!((row.version.as_str(), row.program), ("1.0.0", false));
    assert_eq!(
        (row.deliver, row.source.as_str()),
        (Deliver::Server, "github")
    );
    assert_eq!(first.mods[0].files[0].leaf, "benches.ztd");

    web.release("1.1.0", "someone", &texture(2));
    let second = desk(&folder, &web, None).prepare().unwrap().set;
    assert_eq!(second, first, "a start changes no version");
    let newer = desk(&folder, &web, None).newer().unwrap();
    assert_eq!(newer, [("benches".to_owned(), "1.1.0".to_owned())]);
    assert_eq!(
        version_of(&folder.0),
        "1.0.0",
        "looking changes none either"
    );
    // Every place it came from may be gone: the server has the file.
    let offline = desk(&folder, &Table::default(), None)
        .prepare()
        .unwrap()
        .set;
    assert_eq!(offline, first);
}

#[test]
fn only_the_owner_changes_a_version_and_can_go_back() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.mods(BENCHES);
    web.release("1.0.0", "someone", &texture(1));
    let first = desk(&folder, &web, None).prepare().unwrap().set;
    web.release("1.1.0", "someone", &texture(2));
    desk(&folder, &web, None)
        .update(Some("benches"), None)
        .unwrap();
    assert_eq!(version_of(&folder.0), "1.1.0");
    let second = desk(&folder, &web, None).prepare().unwrap().set;
    assert_ne!(second.mark, first.mark);

    desk(&folder, &web, None).back("benches").unwrap();
    assert_eq!(desk(&folder, &web, None).prepare().unwrap().set, first);
    desk(&folder, &web, None).back("benches").unwrap();
    assert_eq!(version_of(&folder.0), "1.1.0");
    desk(&folder, &web, None)
        .update(None, Some("1.0.0"))
        .unwrap();
    assert_eq!(
        version_of(&folder.0),
        "1.0.0",
        "a named version may be a lower one"
    );

    // A version in mods.toml wins, and the command says where it is.
    folder.mods(&format!("{BENCHES}version = \"v1.1.0\"\n"));
    desk(&folder, &web, None).prepare().unwrap();
    assert_eq!(version_of(&folder.0), "1.1.0");
    let said = desk(&folder, &web, None).update(None, None).unwrap();
    assert!(said[0].contains("names version 1.1.0"), "{said:?}");
}

#[test]
fn an_update_that_fails_a_check_leaves_the_old_version() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.mods(BENCHES);
    web.release("1.0.0", "someone", &texture(1));
    desk(&folder, &web, None).prepare().unwrap();
    let refused = |why: &str| {
        let said = desk(&folder, &web, None).update(None, None).unwrap();
        assert!(
            said[0].contains("stays as it is") && said[0].contains(why),
            "{said:?}"
        );
        assert_eq!(version_of(&folder.0), "1.0.0");
    };
    web.release("1.1.0", "other", &texture(2));
    refused("is by other now");
    web.release("0.9.0", "someone", &texture(2));
    refused("lower than 1.0.0");
    web.release("1.0.0", "someone", &texture(3));
    refused("another file than before");
    web.release("1.2.0", "someone", b"not a texture");
    refused("refused");
    web.release("1.2.0", "someone", &texture(4));
    web.put(
        "https://github.com/someone/benches/releases/1.2.0.ztd",
        &texture(5),
    );
    refused("not");
}

#[test]
fn a_mod_that_cannot_be_used_stops_the_start_whole() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.mods(&format!(
        "{BENCHES}\n[mod.gone]\nsource = \"github:no/where\"\n"
    ));
    web.release("1.0.0", "someone", &texture(1));
    let why = desk(&folder, &web, None).prepare().unwrap_err();
    assert!(format!("{why:#}").contains("mod gone"), "{why:#}");
    // Two mods with the same file of the game, and different contents.
    folder.write("a.ztd", &texture(1));
    std::fs::create_dir_all(folder.0.join("b")).unwrap();
    folder.write("b/a.ztd", &texture(2));
    let own = |id: &str, path: &str| {
        format!("[mod.{id}]\nsource = \"own\"\nrights = \"own\"\npath = \"{path}\"\n")
    };
    folder.mods(&(own("one", "a.ztd") + &own("two", "b/a.ztd")));
    let why = desk(&folder, &web, None).prepare().unwrap_err();
    assert!(format!("{why:#}").contains("both change a.ztd"), "{why:#}");
    // Handing on needs a right to it.
    folder.mods("[mod.one]\nsource = \"own\"\npath = \"a.ztd\"\n");
    let why = desk(&folder, &web, None).prepare().unwrap_err();
    assert!(format!("{why:#}").contains("rights"), "{why:#}");
}

#[test]
fn a_program_is_one_whatever_its_name_says() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.write("menu.asi", &library());
    folder.write("bench.ztd", &library());
    folder.mods("[mod.menu]\nsource = \"own\"\nrights = \"permission\"\npath = \"menu.asi\"\n");
    let set = desk(&folder, &web, None).prepare().unwrap().set;
    let one = &set.mods[0];
    assert!(one.row.program && one.files.is_empty() && one.package.is_some());
    assert_eq!(one.row.entry, ["menu.asi"]);
    assert_eq!((set.programs(), set.needs_launcher()), (1, true));
    // Called a texture, it is no texture; and as a program it has nothing that can be loaded.
    folder.mods("[mod.menu]\nsource = \"own\"\nrights = \"own\"\npath = \"bench.ztd\"\n");
    assert!(desk(&folder, &web, None).prepare().is_err());
}

fn list(value: Value) -> Blocked {
    serde_json::from_value(value).unwrap()
}

#[test]
fn a_blocked_mod_is_found_by_its_file_or_page_and_never_taken_again() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.mods(BENCHES);
    web.release("1.0.0", "someone", &texture(1));
    let mut blocked = list(json!({"format": 1, "serial": 1, "issued": 0}));
    let Prepared { set, .. } = desk(&folder, &web, Some(&blocked)).prepare().unwrap();
    assert_eq!(blocks(&blocked, &set.mods[0]), None);
    blocked.mods.push(BlockedFile {
        sha256: sha256(&texture(1)),
        name: String::new(),
        why: "Copied".into(),
    });
    assert_eq!(blocks(&blocked, &set.mods[0]).as_deref(), Some("Copied"));
    let why = desk(&folder, &web, Some(&blocked)).prepare().unwrap_err();
    assert!(format!("{why:#}").contains("Copied"), "{why:#}");
    blocked.mods.clear();
    blocked.pages.push(BlockedPage {
        page: "https://github.com/Someone/Benches".into(),
        why: "Harmful".into(),
    });
    assert_eq!(blocks(&blocked, &set.mods[0]).as_deref(), Some("Harmful"));
}

/// Vice Mods tells name, version and hash; no player can fetch from there yet.
#[test]
fn a_mod_of_vice_mods_needs_another_way_to_the_players() {
    let (folder, web) = (Folder::new(), Table::default());
    let package = library();
    let api = "https://api.vicemods6.com/v1";
    web.json(
        &format!("{api}/mods/other/menu"),
        &json!({"name": "Menu", "author": {"handle": "other"},
            "latestVersion": {"id": "v7", "version": "2.0.0"}}),
    );
    web.json(
        &format!("{api}/versions/v7"),
        &json!({"version": "2.0.0", "files": [{"id": "f1", "role": "primary",
            "filename": "menu.asi", "sizeBytes": package.len(), "sha256": sha256(&package)}]}),
    );
    let tool = Tool::with_web(&folder.0, "https://portal.example", Box::new(web.clone()));
    let add = |second: Option<&str>| {
        tool.add(Add {
            address: "vicemods:other/menu".into(),
            second: second.map(str::to_owned),
            ..Add::default()
        })
    };
    let why = add(None).unwrap_err();
    assert!(
        format!("{why:#}").contains("players cannot fetch it"),
        "{why:#}"
    );
    assert!(
        !folder.0.join(settings::FILE).exists(),
        "nothing was entered"
    );
    let second = "https://github.com/other/menu/releases/menu.asi";
    web.put(second, b"MZ something else");
    let why = add(Some(second)).unwrap_err();
    assert!(format!("{why:#}").contains("SHA-256"), "{why:#}");
    web.put(second, &package);
    let said = add(Some(second)).unwrap();
    assert!(said.contains("cannot fetch from Vice Mods yet"), "{said}");
    assert!(said.contains("PROGRAM"), "{said}");
    let set = desk(&folder, &web, None).prepare().unwrap().set;
    let row = &set.mods[0].row;
    assert_eq!(
        (row.second.as_deref(), row.url.as_str()),
        (Some(second), "")
    );
    assert_eq!(row.vicemods.as_ref().unwrap().file, "f1");
    // The portal's list turns the source on: no second place is needed then.
    folder.mods("[mod.menu]\nsource = \"vicemods:other/menu\"\n");
    let on = list(json!({"format": 1, "serial": 1, "issued": 0, "sources_on": ["vicemods"]}));
    assert!(desk(&folder, &web, Some(&on)).prepare().is_ok());
    assert!(desk(&folder, &web, None).prepare().is_err());
    // Nor to enter it, and nothing warns of a source that is on.
    std::fs::remove_file(folder.0.join(settings::FILE)).unwrap();
    let mut tool = Tool::with_web(&folder.0, "https://portal.example", Box::new(web.clone()));
    tool.hears(on);
    let said = tool
        .add(Add {
            address: "vicemods:other/menu".into(),
            ..Add::default()
        })
        .unwrap();
    assert!(!said.contains("cannot fetch"), "{said}");
    let set = tool.check().unwrap();
    assert!(set.contains("where it is published"), "{set}");
}

#[test]
fn players_join_only_with_this_very_set() {
    let (folder, web) = (Folder::new(), Table::default());
    let board = Board::default();
    assert_eq!(board.refuses(None), None, "no mods, nothing to have");
    folder.mods(BENCHES);
    web.release("1.0.0", "someone", &texture(1));
    let first = desk(&folder, &web, None).prepare().unwrap().set;
    board.put(Arc::new(first.clone()));
    // Files the server hands out reach an older launcher as streamed files.
    assert_eq!(board.refuses(None), None);
    assert_eq!(board.refuses(Some(&first.mark)), None);
    assert!(!board.wait(first.clone()), "the same set is no change");

    folder.mods(&format!("{BENCHES}deliver = \"source\"\n"));
    let second = desk(&folder, &web, None).prepare().unwrap().set;
    assert!(board.wait(second.clone()));
    assert_eq!(
        board.refuses(Some(&first.mark)),
        None,
        "waiting changes nothing yet"
    );
    board.put(board.waiting().unwrap());
    assert!(board.waiting().is_none());
    assert_eq!(board.refuses(Some(&first.mark)).as_deref(), Some(NOT_READY));
    assert_eq!(board.refuses(None).as_deref(), Some(NEEDS_LAUNCHER));
    assert_eq!(board.refuses(Some(&second.mark)), None);
    assert!(board.close(Some("blocked".into())) && !board.close(Some("blocked".into())));
    assert_eq!(
        board.refuses(Some(&second.mark)).as_deref(),
        Some("blocked")
    );
}

#[test]
fn only_several_players_together_say_that_a_mod_crashes() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.mods(BENCHES);
    web.release("1.0.0", "someone", &texture(1));
    let board = Board::default();
    board.put(Arc::new(desk(&folder, &web, None).prepare().unwrap().set));
    let hash = sha256(&texture(1));
    for _ in 0..5 {
        assert_eq!(board.crashed(&hash, Some(1)), None);
        assert_eq!(board.crashed(&hash, None), None);
    }
    assert_eq!(board.crashed(&hash, Some(2)), None);
    assert_eq!(board.crashed("other", Some(3)), None);
    assert_eq!(board.crashed(&hash, Some(3)).as_deref(), Some("benches"));
    assert_eq!(board.crashed(&hash, Some(4)), None, "said once");
}

#[test]
fn the_file_takes_what_it_knows_and_names_the_line_of_the_rest() {
    let mods = settings::parse(&format!(
        "{BENCHES}order = 2\n[mod.a]\nsource = \"own\"\npath = \"a.zip\"\n"
    ));
    let mods = mods.unwrap();
    assert_eq!(mods[0].id, "a");
    assert_eq!(mods[1].source, Source::GitHub("someone/benches".into()));
    for (text, says) in [
        ("[mod.x]\n", "mods.toml:1: x: it has no source"),
        ("\n[mod.X]\nsource = \"own\"\n", "mods.toml:2"),
        ("[mod.x]\nsource = \"ftp:a/b\"\n", "a source is"),
        ("[mod.x]\nsource = \"github:a/../b\"\n", "not owner/name"),
        (
            "[mod.x]\nsource = \"own\"\npath = \"../a.zip\"\n",
            "below the server's folder",
        ),
        (
            "[mod.x]\nsource = \"own\"\npath = \"C:/a.zip\"\n",
            "below the server's folder",
        ),
        ("[mod.x]\nsource = \"own\"\n", "needs path"),
        (
            "[mod.x]\nsource = \"github:a/b\"\nautoupdate = true\n",
            "no key of a mod",
        ),
        (
            "[mod.x]\nsource = \"github:a/b\"\nsecond = \"http://a.b/c\"\n",
            "second",
        ),
        (
            "[mod.x]\nsource = \"github:a/b\"\nsha256 = \"12\"\n",
            "64 hex digits",
        ),
        ("[server]\nname = \"x\"\n", "only [mod.<id>]"),
    ] {
        let why = settings::parse(text).unwrap_err().to_string();
        assert!(why.contains(says), "{text:?}: {why}");
    }
}

#[test]
fn what_the_tool_writes_reads_back_and_comes_out_again() {
    let mut wanted = settings::Wanted::new("benches", Source::GitHub("someone/benches".into()));
    wanted.file = Some("benches-{version}.zip".into());
    wanted.license = Some("a \"quoted\" licence \\ here".into());
    wanted.deliver = Some(Deliver::Source);
    let own = "# mine\n[mod.a]\nsource = \"own\"\npath = \"a.zip\"\n";
    let text = own.to_owned() + &written(&wanted);
    assert_eq!(settings::parse(&text).unwrap()[1], wanted);
    let without = removed(&text, "benches").unwrap();
    assert_eq!(without.trim(), own.trim());
    assert_eq!(removed(&text, "other"), None);
}

#[test]
fn versions_compare_by_their_numbers() {
    for (one, other) in [
        ("1.10.0", "1.9.9"),
        ("2", "1.9"),
        ("1.0.0", "1.0.0-beta"),
        ("1.0.1-a", "1.0.0"),
    ] {
        assert!(higher(one, other) && !higher(other, one), "{one} {other}");
    }
    assert!(!higher("1.2", "1.2") && !higher("1.0+a", "1.0+b"));
}
