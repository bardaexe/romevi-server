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
use super::check::{check_folder, check_text, warnings};
use super::desk::{Desk, blocks, higher};
use super::lock::Lock;
use super::newer::{Looked, Newer, look};
use super::settings;
use super::source::Source;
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
    let first = desk(&folder, &web, None).prepare().unwrap();
    let row = &first.mods[0].row;
    assert_eq!((row.version.as_str(), row.program), ("1.0.0", false));
    assert_eq!(
        (row.deliver, row.source.as_str()),
        (Deliver::Server, "github")
    );
    assert_eq!(first.mods[0].files[0].leaf, "benches.ztd");

    web.release("1.1.0", "someone", &texture(2));
    let second = desk(&folder, &web, None).prepare().unwrap();
    assert_eq!(second, first, "a start changes no version");
    assert_eq!(
        look(&desk(&folder, &web, None)).unwrap(),
        newer("1.0.0", "1.1.0", false, None)
    );
    assert_eq!(
        version_of(&folder.0),
        "1.0.0",
        "looking changes none either"
    );
    // Every place it came from may be gone: the server has the file.
    let offline = desk(&folder, &Table::default(), None).prepare().unwrap();
    assert_eq!(offline, first);
}

/// What the look says when `benches` has a newer version.
fn newer(now: &str, newest: &str, written: bool, refused: Option<&str>) -> Looked {
    let one = Newer {
        id: "benches".into(),
        now: now.into(),
        newest: newest.into(),
        written,
        refused: refused.map(str::to_owned),
        gone: false,
    };
    Looked {
        newer: vec![one],
        ..Looked::default()
    }
}

fn with_version(version: &str) -> String {
    format!("{BENCHES}version = \"{version}\"\n")
}

#[test]
fn a_written_version_is_exactly_that_one_and_going_back_is_writing_the_older() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.mods(BENCHES);
    web.release("1.0.0", "someone", &texture(1));
    let first = desk(&folder, &web, None).prepare().unwrap();
    web.release("1.1.0", "someone", &texture(2));
    folder.mods(&with_version("v1.1.0"));
    let second = desk(&folder, &web, None).prepare().unwrap();
    assert_eq!(version_of(&folder.0), "1.1.0");
    assert_ne!(second.mark, first.mark);
    // The file of the version before is still here, whatever became of its page.
    let offline = Table::default();
    folder.mods(&with_version("1.0.0"));
    assert_eq!(desk(&folder, &offline, None).prepare().unwrap(), first);
    // Without the line it stays at the last one.
    folder.mods(BENCHES);
    assert_eq!(desk(&folder, &web, None).prepare().unwrap(), first);
    // A version that cannot be had is an error, never another version.
    folder.mods(&with_version("1.2.0"));
    let why = desk(&folder, &web, None).prepare().unwrap_err();
    let why = format!("{why:#}");
    assert!(why.starts_with("mods.toml:1: [mod.benches]"), "{why}");
    assert!(why.contains("does not have version 1.2.0"), "{why}");
    assert_eq!(version_of(&folder.0), "1.0.0");
    // An entry that is gone is forgotten.
    folder.mods("");
    assert!(desk(&folder, &web, None).prepare().unwrap().mods.is_empty());
    assert!(Lock::read(&folder.0).unwrap().mods.is_empty());
}

#[test]
fn a_file_that_changed_under_its_version_is_refused_and_a_new_name_takes_it() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.mods(BENCHES);
    web.release("1.0.0", "someone", &texture(1));
    desk(&folder, &web, None).prepare().unwrap();
    std::fs::remove_dir_all(folder.0.join("mods")).unwrap();
    web.release("1.0.0", "someone", &texture(3));
    let why = desk(&folder, &web, None).prepare().unwrap_err();
    let why = format!("{why:#}");
    assert!(
        why.contains("another file") && why.contains("[mod.benches-new]"),
        "{why}"
    );
    folder.mods(&BENCHES.replace("[mod.benches]", "[mod.benches-new]"));
    assert!(desk(&folder, &web, None).prepare().is_ok());
}

#[test]
fn the_look_at_start_names_a_newer_version_and_changes_nothing() {
    let (folder, web) = (Folder::new(), Table::default());
    let looked = |folder: &Folder| look(&desk(folder, &web, None)).unwrap();
    folder.mods(BENCHES);
    web.release("1.0.0", "someone", &texture(1));
    let first = desk(&folder, &web, None).prepare().unwrap();
    assert_eq!(looked(&folder).newest, 1);
    web.release("0.9.0", "someone", &texture(2));
    assert_eq!(looked(&folder).newest, 1, "an older one is not newer");

    web.release("1.1.0", "someone", &texture(2));
    for _ in 0..2 {
        assert_eq!(looked(&folder), newer("1.0.0", "1.1.0", false, None));
        assert_eq!(desk(&folder, &web, None).prepare().unwrap(), first);
    }
    // Written or not: it is said all the same.
    folder.mods(&with_version("1.0.0"));
    desk(&folder, &web, None).prepare().unwrap();
    assert_eq!(looked(&folder), newer("1.0.0", "1.1.0", true, None));
    // It was looked into, so the start that takes it needs no internet.
    folder.mods(&with_version("1.1.0"));
    assert!(desk(&folder, &Table::default(), None).prepare().is_ok());
    // No answer is no error.
    let silent = look(&desk(&folder, &Table::default(), None)).unwrap();
    assert_eq!(
        (silent.silent, silent.newer),
        (vec!["benches".to_owned()], vec![])
    );
}

#[test]
fn a_newer_version_that_a_start_would_refuse_is_not_recommended() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.mods(BENCHES);
    web.release("1.0.0", "someone", &texture(1));
    desk(&folder, &web, None).prepare().unwrap();
    let refused = |blocked: Option<&Blocked>, says: &str| {
        let looked = look(&desk(&folder, &web, blocked)).unwrap();
        let why = looked.newer[0].refused.as_deref().unwrap_or_default();
        assert!(why.contains(says), "{looked:?}");
        assert_eq!(Lock::read(&folder.0).unwrap().mods["benches"].newest, None);
    };
    web.release("1.1.0", "other", &texture(2));
    refused(None, "is by other now");
    web.release("1.1.0", "someone", b"not a texture");
    refused(None, "refused");
    web.release("1.1.0", "someone", &texture(4));
    web.put(
        "https://github.com/someone/benches/releases/1.1.0.ztd",
        &texture(5),
    );
    refused(None, "is not the file of version 1.1.0");
    web.release("1.1.0", "someone", &texture(6));
    let blocked = json!({"format": 1, "serial": 1, "issued": 0,
        "mods": [{"sha256": sha256(&texture(6)), "why": "Harmful"}]});
    refused(Some(&list(blocked)), "Harmful");
    // A name without {version} finds no newer file, and the owner reads what to write.
    folder.mods(&format!("{BENCHES}file = \"benches.zip\"\n"));
    refused(None, "{version}");
}

#[test]
fn a_mod_that_cannot_be_used_stops_the_start_whole() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.mods(&format!(
        "{BENCHES}\n[mod.gone]\nsource = \"github:no/where\"\n"
    ));
    web.release("1.0.0", "someone", &texture(1));
    let why = desk(&folder, &web, None).prepare().unwrap_err();
    assert!(
        format!("{why:#}").contains("mods.toml:4: [mod.gone]"),
        "{why:#}"
    );
    // Two mods with the same file of the game, and different contents.
    folder.write("a.ztd", &texture(1));
    std::fs::create_dir_all(folder.0.join("b")).unwrap();
    folder.write("b/a.ztd", &texture(2));
    let own = |id: &str, path: &str| format!("[mod.{id}]\npermission = true\npath = \"{path}\"\n");
    folder.mods(&(own("one", "a.ztd") + &own("two", "b/a.ztd")));
    let why = desk(&folder, &web, None).prepare().unwrap_err();
    assert!(format!("{why:#}").contains("both change a.ztd"), "{why:#}");
    // Handing on needs a right to it.
    folder.mods("[mod.one]\npath = \"a.ztd\"\n");
    let why = desk(&folder, &web, None).prepare().unwrap_err();
    assert!(format!("{why:#}").contains("permission = true"), "{why:#}");
}

#[test]
fn a_program_is_one_whatever_its_name_says() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.write("menu.asi", &library());
    folder.write("bench.ztd", &library());
    folder.mods("[mod.menu]\npermission = true\npath = \"menu.asi\"\n");
    let set = desk(&folder, &web, None).prepare().unwrap();
    let one = &set.mods[0];
    assert!(one.row.program && one.files.is_empty() && one.package.is_some());
    assert_eq!(one.row.entry, ["menu.asi"]);
    assert_eq!((set.programs(), set.needs_launcher()), (1, true));
    // Called a texture, it is no texture; and as a program it has nothing that can be loaded.
    folder.mods("[mod.menu]\npermission = true\npath = \"bench.ztd\"\n");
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
    let set = desk(&folder, &web, Some(&blocked)).prepare().unwrap();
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
    let entry = "[mod.menu]\nsource = \"vicemods:other/menu\"\n";
    let with = |keys: &str| {
        folder.mods(&format!("{entry}{keys}"));
        desk(&folder, &web, None).prepare()
    };
    let why = with("").unwrap_err();
    let why = format!("{why:#}");
    assert!(
        why.contains("players cannot fetch it") && why.contains("second"),
        "{why}"
    );
    let second = "https://github.com/other/menu/releases/menu.asi";
    let line = format!("second = \"{second}\"\n");
    web.put(second, b"MZ something else");
    let why = with(&line).unwrap_err();
    assert!(format!("{why:#}").contains("SHA-256"), "{why:#}");
    web.put(second, &package);
    let set = with(&line).unwrap();
    let row = &set.mods[0].row;
    assert_eq!(
        (row.second.as_deref(), row.url.as_str(), row.program),
        (Some(second), "", true)
    );
    assert_eq!(row.vicemods.as_ref().unwrap().file, "f1");
    // The owner's copy, handed out by the server.
    folder.write("menu.asi", &package);
    let set = with("path = \"menu.asi\"\npermission = true\n").unwrap();
    assert_eq!(set.mods[0].row.deliver, Deliver::Server);
    // The portal's list turns the source on: no second place is needed then.
    let on = list(json!({"format": 1, "serial": 1, "issued": 0, "sources_on": ["vicemods"]}));
    let _ = std::fs::remove_file(folder.0.join("mods.lock.json"));
    assert!(with("").is_err());
    let set = desk(&folder, &web, Some(&on)).prepare().unwrap();
    assert_eq!(set.mods[0].row.deliver, Deliver::Source);
}

/// PortWatch's list leads to a repository, which is what players and the block list are told.
#[test]
fn a_mod_of_portwatch_comes_from_the_repository_its_list_names() {
    let (folder, web) = (Folder::new(), Table::default());
    web.release("1.0.0", "someone", &texture(1));
    web.json(
        "https://portwatch-vi.xyz/data/mods.json",
        &json!({"mods": [{"id": "benches", "repo": "https://github.com/someone/benches"},
            {"id": "odd", "repo": "https://vicemods6.com/mods/a/b"}]}),
    );
    folder.mods("[mod.benches]\nsource = \"https://portwatch-vi.xyz/mods/benches\"\n");
    let set = desk(&folder, &web, None).prepare().unwrap();
    assert_eq!(set.mods[0].row.source, "github");
    let off = json!({"format": 1, "serial": 1, "issued": 0,
        "pages": [{"page": "https://github.com/someone/benches", "why": "Harmful"}]});
    assert!(desk(&folder, &web, Some(&list(off))).prepare().is_err());
    folder.mods("[mod.odd]\nsource = \"portwatch:odd\"\n");
    assert!(desk(&folder, &web, None).prepare().is_err());
}

/// ViperMods' list with `benches` in `version`, whose file is `package`, and other entries.
fn at_viper_mods(web: &Table, version: &str, license: &str, package: &[u8]) {
    let url = format!("https://viper-mods.com/mods/benches.asi?v={version}");
    web.put(&url, package);
    let kept = library();
    let lasting = "https://viper-mods.com/mods/v/benches/0.9.0/benches.asi";
    web.put(lasting, &kept);
    web.json(
        "https://viper-mods.com/mods.json",
        &json!({"version": 1, "mods": [
            {"id": "benches", "name": "Benches", "version": version, "author": {"name": "someone"},
                "file": "benches.asi", "url": url, "sha256": sha256(package), "size": package.len(),
                "abi": 0, "framework": "vise", "license": license,
                "history": [{"version": "0.9.0", "url": lasting, "sha256": sha256(&kept), "size": kept.len()}]},
            {"id": "own-kind", "version": "1.0.0", "file": "a.dll", "abi": 2, "sha256": sha256(package),
                "url": "https://viper-mods.com/mods/a.dll?v=1.0.0"},
            {"id": "linked", "version": "1.0.0", "url": "", "sha256": "", "framework": "external",
                "externalUrl": "https://github.com/someone/benches"},
            {"id": "elsewhere", "url": "", "externalUrl": "https://example.com/a/b"}],
            "replaced": [{"id": "old", "replacedBy": "benches"}],
            "reservedSlugs": {"older": {"modId": "benches"}}}),
    );
}

#[test]
fn a_mod_of_viper_mods_is_its_file_there_or_the_project_it_links() {
    let (folder, web) = (Folder::new(), Table::default());
    let mut package = library();
    package.push(1);
    at_viper_mods(&web, "1.0.0", "No licence", &package);
    let with = |id: &str, keys: &str| {
        folder.mods(&format!("[mod.benches]\nsource = \"{id}\"\n{keys}"));
        let _ = std::fs::remove_file(folder.0.join("mods.lock.json"));
        desk(&folder, &web, None).prepare()
    };
    let row = |set: super::Set| set.mods[0].row.clone();
    let one = row(with("https://viper-mods.com/mods/benches?ref=1", "").unwrap());
    assert_eq!((one.source.as_str(), one.program), ("vipermods", true));
    assert_eq!(one.page, "https://viper-mods.com/mods/benches");
    assert_eq!(one.deliver, Deliver::Source, "no licence to hand it on");
    assert!(one.url.ends_with("benches.asi?v=1.0.0"), "{}", one.url);
    let older = row(with("vipermods:benches", "version = \"0.9.0\"\n").unwrap());
    assert!(
        older.url.contains("/mods/v/benches/0.9.0/"),
        "{}",
        older.url
    );
    web.release("1.0.0", "someone", &texture(1));
    assert_eq!(row(with("vipermods:linked", "").unwrap()).source, "github");
    for (id, keys, says) in [
        (
            "benches",
            "version = \"0.8.0\"\n",
            "no longer has version 0.8.0",
        ),
        ("own-kind", "", "VIper's own loader"),
        ("elsewhere", "", "no project on GitHub"),
        ("old", "", "source = \"vipermods:benches\""),
        ("older", "", "source = \"vipermods:benches\""),
        ("none", "", "lists no none"),
    ] {
        let why = with(&format!("vipermods:{id}"), keys).unwrap_err();
        assert!(format!("{why:#}").contains(says), "{id}: {why:#}");
    }
    // Another file than its list says is not used.
    web.put("https://viper-mods.com/mods/benches.asi?v=1.0.0", b"MZ");
    std::fs::remove_dir_all(folder.0.join("mods")).unwrap();
    let why = with("vipermods:benches", "").unwrap_err();
    assert!(format!("{why:#}").contains("SHA-256"), "{why:#}");
}

#[test]
fn the_block_list_stops_viper_mods_and_its_mods() {
    let (folder, web) = (Folder::new(), Table::default());
    at_viper_mods(&web, "1.0.0", "MIT", &library());
    folder.mods("[mod.benches]\nsource = \"vipermods:benches\"\n");
    for (key, entry) in [
        (
            "sources_off",
            json!({"source": "vipermods", "why": "Stopped"}),
        ),
        (
            "creators",
            json!({"source": "vipermods", "creator": "Someone", "why": "Stopped"}),
        ),
        (
            "pages",
            json!({"page": "https://viper-mods.com/mods/benches", "why": "Stopped"}),
        ),
    ] {
        let mut blocked = json!({"format": 1, "serial": 1, "issued": 0});
        blocked[key] = json!([entry]);
        let why = desk(&folder, &web, Some(&list(blocked))).prepare();
        assert!(
            format!("{:#}", why.unwrap_err()).contains("Stopped"),
            "{key}"
        );
    }
}

/// ViperMods replaces a file by the next version's: the owner of a server whose players fetch it
/// there is told so.
#[test]
fn a_newer_version_at_viper_mods_takes_the_old_file_from_players() {
    for (license, gone) in [("No licence", true), ("MIT", false)] {
        let (folder, web) = (Folder::new(), Table::default());
        folder.mods("[mod.benches]\nsource = \"vipermods:benches\"\n");
        at_viper_mods(&web, "1.0.0", license, &library());
        desk(&folder, &web, None).prepare().unwrap();
        let mut next = library();
        next.push(1);
        at_viper_mods(&web, "1.1.0", license, &next);
        let looked = look(&desk(&folder, &web, None)).unwrap();
        assert_eq!(
            (looked.newer[0].gone, &looked.newer[0].refused),
            (gone, &None)
        );
    }
}

/// Servers of 1.0.1 may name Keystone, which was a GitHub project and stays one.
#[test]
fn a_source_of_keystone_goes_on_as_its_github_project_and_says_so() {
    let (folder, web) = (Folder::new(), Table::default());
    folder.mods(BENCHES);
    web.release("1.0.0", "someone", &texture(1));
    let first = desk(&folder, &web, None).prepare().unwrap();
    assert!(warnings(&folder.0).is_empty());
    let lock = folder.0.join("mods.lock.json");
    let old = std::fs::read_to_string(&lock).unwrap();
    let old = old.replace("github:someone/benches", "keystone:someone/benches");
    std::fs::write(&lock, old).unwrap();
    folder.mods("[mod.benches]\nsource = \"keystone:someone/benches\"\n");
    // The version it had stays, without the internet.
    let offline = desk(&folder, &Table::default(), None).prepare().unwrap();
    assert_eq!(offline, first);
    let said = warnings(&folder.0);
    assert!(
        said[0].starts_with("mods.toml:1: [mod.benches]"),
        "{said:?}"
    );
    assert!(
        said[0].contains("source = \"github:someone/benches\""),
        "{said:?}"
    );
}

#[test]
fn players_join_only_with_this_very_set() {
    let (folder, web) = (Folder::new(), Table::default());
    let board = Board::default();
    assert_eq!(board.refuses(None), None, "no mods, nothing to have");
    folder.mods(BENCHES);
    web.release("1.0.0", "someone", &texture(1));
    let first = desk(&folder, &web, None).prepare().unwrap();
    board.put(Arc::new(first.clone()));
    // Files the server hands out reach an older launcher as streamed files.
    assert_eq!(board.refuses(None), None);
    assert_eq!(board.refuses(Some(&first.mark)), None);

    folder.mods(&format!("{BENCHES}deliver = \"source\"\n"));
    let second = desk(&folder, &web, None).prepare().unwrap();
    board.put(Arc::new(second.clone()));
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
    board.put(Arc::new(desk(&folder, &web, None).prepare().unwrap()));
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
fn the_file_takes_what_it_knows_and_says_what_to_write_for_the_rest() {
    let mods = settings::parse(&format!(
        "{BENCHES}\n[mod.a]\npath = \"a.zip\"\npermission = true\nentry = \"x.asi\"\n"
    ));
    let mods = mods.unwrap();
    assert_eq!((mods[0].id.as_str(), mods[1].id.as_str()), ("benches", "a"));
    assert_eq!(mods[0].source, Source::GitHub("someone/benches".into()));
    assert_eq!((mods[1].line, &mods[1].source), (4, &Source::Own));
    let source = |keys: &str| format!("[mod.x]\nsource = \"github:a/b\"\n{keys}\n");
    for (text, says) in [
        (
            "[mod.x]\n".to_owned(),
            "mods.toml:1:6: [mod.x]: it says nowhere where the mod is",
        ),
        (
            "\n[mod.X]\n".into(),
            "mods.toml:2:6: [mod.X]: a mod's name has small letters",
        ),
        (
            "[mod.x]\nsource = \"ftp:a/b\"\n".into(),
            "mods.toml:2:1: [mod.x]: a source is",
        ),
        (
            "[mod.x]\nsource = \"github:a/../b\"\n".into(),
            "not owner/name",
        ),
        (
            "[mod.x]\npath = \"../a.zip\"\n".into(),
            "a file in the server's folder",
        ),
        (
            "[mod.x]\npath = \"C:/a.zip\"\n".into(),
            "a file in the server's folder",
        ),
        ("[mod.x]\npath = \"a.zip\"\n".into(), "permission = true"),
        (
            "[mod.x]\npath = \"a.zip\"\npermission = true\nsecond = \"server\"\n".into(),
            "mods.toml:4:1: [mod.x]: second is for a mod with source",
        ),
        (
            source("vershion = \"1\""),
            "mods.toml:3:1: [mod.x]: there is no key vershion; did you mean version?",
        ),
        (
            source("autoupdate = true"),
            "there is no key autoupdate; a mod takes source, version",
        ),
        (
            source("version = 1.5"),
            "version takes text in quotes, such as version = \"1.4.0\"",
        ),
        (
            source("permission = \"yes\""),
            "permission takes true or false",
        ),
        (
            source("deliver = \"me\""),
            "deliver takes \"server\" or \"source\"",
        ),
        (
            source("second = \"http://a.b/c\""),
            "second takes an https address",
        ),
        (
            "[server]\nname = \"x\"\n".into(),
            "mods.toml:1:2: there is no table [server]",
        ),
        (
            "source = \"github:a/b\"\n".into(),
            "write it below its [mod.benches] line",
        ),
        (source("version = 1.5.0"), "mods.toml:3:"),
    ] {
        let why = check_text(&text).unwrap_err().to_string();
        assert!(why.contains(says), "{text:?}: {why}");
    }
}

#[test]
fn every_mistake_is_said_in_the_order_of_the_file() {
    let text = "[mod.b]\nversion = 1\nentry = 2\n[mod.a]\n";
    let why = check_text(text).unwrap_err().to_string();
    let at = |place: &str| why.find(place).unwrap_or_else(|| panic!("{place}: {why}"));
    assert!(at("mods.toml:2:1") < at("mods.toml:3:1"), "{why}");
    assert!(at("mods.toml:3:1") < at("mods.toml:4:6"), "{why}");
}

#[test]
fn the_check_looks_at_the_files_of_the_folder_and_asks_nobody() {
    let folder = Folder::new();
    assert_eq!(check_folder(&folder.0).unwrap(), 0, "no file, no mods");
    let own = "[mod.a]\npath = \"a.ztd\"\npermission = true\n";
    folder.mods(&format!("{BENCHES}{own}"));
    let why = format!("{:#}", check_folder(&folder.0).unwrap_err());
    assert!(why.starts_with("mods.toml:3: [mod.a]"), "{why}");
    folder.write("a.ztd", &texture(1));
    assert_eq!(check_folder(&folder.0).unwrap(), 2);
    folder.write("a.ztd", b"no texture");
    assert!(check_folder(&folder.0).is_err());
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
