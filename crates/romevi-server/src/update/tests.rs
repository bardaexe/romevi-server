// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The updater without the network: a fake source of builds, packages made in memory, and
//! folders of their own under the system's temporary folder. Time is passed in.
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};

use serde_json::json;
use sha2::{Digest, Sha256};

use super::apply::hold_restart_lock;
use super::check::RETRY_EVERY;
use super::options::build_number;
use super::release::newest_in;
use super::*;

/// A folder of its own, removed at the end of the test.
pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn new() -> Self {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!(
            "romevi-update-test-{:016x}",
            u64::from_le_bytes(random)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A package as the packaging script makes it: `files`, and `manifest.json` listing them for
/// `platform`.
fn package(platform: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let listed: Vec<_> = files
        .iter()
        .map(|(path, bytes)| json!({"path": path, "size": bytes.len(), "sha256": hex(&Sha256::digest(bytes))}))
        .collect();
    let manifest = json!({"schema": 1, "protocol": 19, "platform": platform, "files": listed});
    let mut all: Vec<(&str, Vec<u8>)> = files.iter().map(|(p, b)| (*p, b.to_vec())).collect();
    all.push(("manifest.json", manifest.to_string().into_bytes()));
    zip_of(&all)
}

fn zip_of(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (path, bytes) in files {
        writer.start_file(*path, options).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// The files of a Linux package of build `build`.
fn linux_files(build: u64) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("romevi-server", format!("program {build}").into_bytes()),
        ("LICENSE", format!("license {build}").into_bytes()),
        ("LICENSES/MIT.txt", b"mit".to_vec()),
        ("server.example.toml", b"example".to_vec()),
        (
            "resources/[examples]/chat/manifest.toml",
            b"name 'chat'".to_vec(),
        ),
    ]
}

pub(super) fn linux_package(build: u64) -> Vec<u8> {
    let files = linux_files(build);
    let borrowed: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (*p, &b[..])).collect();
    package("linux", &borrowed)
}

pub(super) fn release_of(build: u64, zip: &[u8]) -> Release {
    Release {
        id: format!("00000000-0000-4000-8000-{build:012}"),
        build,
        channel: "release".into(),
        platform: "linux".into(),
        size: zip.len() as u64,
        sha256: hex(&Sha256::digest(zip)),
    }
}

#[test]
fn build_numbers_are_the_release_workflows_plain_numbers() {
    assert_eq!(build_number(Some("12")), Some(12));
    assert_eq!(build_number(Some(" 7 ")), Some(7));
    for none in [
        Some("0"),
        Some("012"),
        Some(""),
        Some("1.2.3"),
        Some("x"),
        None,
    ] {
        assert_eq!(build_number(none), None, "{none:?}");
    }
}

#[test]
fn a_server_follows_release_and_restarts_when_empty_unless_told_otherwise() {
    let options = Options::from_variables(&[]).unwrap();
    assert_eq!(options, Options::default());
    assert!(options.restart_when_empty);
    assert_eq!(options.channel, "release");
    let set = |pairs: &[(&str, &str)]| {
        let owned: Vec<_> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Options::from_variables(&owned)
    };
    let options = set(&[("sv_updatechannel", "Dev"), ("sv_autoupdate_restart", "0")]).unwrap();
    assert!(!options.restart_when_empty);
    assert_eq!(options.channel, "dev");
    let error = set(&[("sv_updatechannel", "nightly")])
        .unwrap_err()
        .to_string();
    assert!(error.contains("release or dev"), "{error}");
    let error = set(&[("sv_autoupdate_restart", "sometimes")])
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("sv_autoupdate_restart must be on or off"),
        "{error}"
    );
}

#[test]
fn the_settings_are_read_at_start() {
    for setting in SETTINGS {
        assert_eq!(setting.when, crate::config::When::Start, "{}", setting.name);
        assert!(!setting.variable, "{}: not a world setting", setting.name);
        assert!(setting.name.starts_with("sv_"), "{}", setting.name);
    }
}

#[test]
fn the_newest_numbered_server_build_of_the_channel_and_system_is_taken() {
    let sha = "ab".repeat(32);
    let row = |product: &str, channel: &str, platform: &str, version: &str| {
        json!({"id": format!("id-{product}-{channel}-{platform}-{version}"), "product": product,
            "channel": channel, "platform": platform, "version": version, "size": 10,
            "sha256": sha, "file_name": "x.zip", "notes": ""})
    };
    let list = json!([
        row("launcher", "release", "linux", "40"),
        row("server", "dev", "linux", "30"),
        row("server", "release", "windows", "20"),
        row("server", "release", "linux", "3"),
        row("server", "release", "linux", "5"),
        row("server", "release", "linux", "9.1.0"),
    ]);
    let newest = newest_in(&list, "release", "linux").unwrap();
    assert_eq!(
        (newest.build, newest.id.as_str()),
        (5, "id-server-release-linux-5")
    );
    assert_eq!(newest_in(&list, "dev", "linux").unwrap().build, 30);
    assert_eq!(newest_in(&list, "dev", "windows"), None);
    let mut bad = row("server", "release", "linux", "8");
    bad["sha256"] = json!("not hex");
    assert_eq!(newest_in(&json!([bad]), "release", "linux"), None);
    assert_eq!(newest_in(&json!({"error": "x"}), "release", "linux"), None);
}

#[test]
fn a_package_is_staged_only_when_it_matches_the_portal_and_its_manifest() {
    let scratch = Scratch::new();
    let zip = linux_package(5);
    let release = release_of(5, &zip);
    stage(&scratch.0, &release, &zip).unwrap();
    let staged = scratch.0.join("staged");
    assert_eq!(
        fs::read(staged.join("romevi-server")).unwrap(),
        b"program 5"
    );
    assert!(staged.join("update.json").is_file());
    assert!(!scratch.0.join("download").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(staged.join("romevi-server"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
    }

    let mut wrong = release.clone();
    wrong.sha256 = "00".repeat(32);
    assert_refused(&scratch.0, &wrong, &zip, "SHA-256");
    let windows = Release {
        platform: "windows".into(),
        ..release.clone()
    };
    assert_refused(&scratch.0, &windows, &zip, "not for windows");
}

fn assert_refused(folder: &Path, release: &Release, zip: &[u8], why: &str) {
    let error = format!("{:#}", stage(folder, release, zip).unwrap_err());
    assert!(error.contains(why), "{error}");
}

#[test]
fn a_package_whose_files_differ_from_its_manifest_is_refused() {
    let scratch = Scratch::new();
    let manifest = json!({"platform": "linux", "files": [
        {"path": "romevi-server", "size": 3, "sha256": hex(&Sha256::digest(b"new"))},
    ]})
    .to_string()
    .into_bytes();
    let cases = [
        (
            vec![("romevi-server", b"old".to_vec())],
            "does not match manifest.json",
        ),
        (
            vec![("romevi-server", b"new".to_vec()), ("extra", b"x".to_vec())],
            "not in manifest.json",
        ),
        (vec![("other", b"new".to_vec())], "not in the package"),
        (vec![("../escape", b"new".to_vec())], "leaves its folder"),
    ];
    for (mut files, why) in cases {
        files.push(("manifest.json", manifest.clone()));
        let zip = zip_of(&files);
        assert_refused(&scratch.0, &release_of(6, &zip), &zip, why);
        assert!(!scratch.0.join("staged").exists(), "{why}");
    }
}

/// A server's folder: the program and its files of build 4, and the owner's own.
pub(super) fn server_folder(scratch: &Scratch) -> PathBuf {
    let root = &scratch.0;
    for (path, text) in [
        ("romevi-server", "program 4"),
        ("LICENSE", "license 4"),
        ("secrets.toml", "license_key = \"mine\""),
        ("resources/mine/manifest.toml", "mine"),
        ("db/profiles.redb", "data"),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    root.join("romevi-server")
}

#[test]
fn a_staged_build_replaces_the_program_and_its_files_and_nothing_of_the_owners() {
    let scratch = Scratch::new();
    let program = server_folder(&scratch);
    let updates = folder(&program);
    assert_eq!(apply_staged(&updates, &program, Some(4)).unwrap(), None);
    let zip = linux_package(5);
    stage(&updates, &release_of(5, &zip), &zip).unwrap();

    assert_eq!(apply_staged(&updates, &program, Some(4)).unwrap(), Some(5));
    let read = |path: &str| fs::read_to_string(scratch.0.join(path)).unwrap();
    assert_eq!(read("romevi-server"), "program 5");
    assert_eq!(read("LICENSE"), "license 5");
    assert_eq!(read("LICENSES/MIT.txt"), "mit");
    assert_eq!(read("server.example.toml"), "example");
    assert_eq!(read("updates/previous/romevi-server"), "program 4");
    assert_eq!(read("updates/previous/LICENSE"), "license 4");
    // The owner's files stay as they were; the package's resources wait in updates/package.
    assert_eq!(read("secrets.toml"), "license_key = \"mine\"");
    assert_eq!(read("resources/mine/manifest.toml"), "mine");
    assert_eq!(read("db/profiles.redb"), "data");
    assert!(!scratch.0.join("resources/[examples]").exists());
    assert!(
        updates
            .join("package/resources/[examples]/chat/manifest.toml")
            .is_file()
    );
    assert!(!updates.join("staged").exists());
}

#[test]
fn a_staged_build_that_is_not_newer_or_incomplete_is_removed() {
    let scratch = Scratch::new();
    let program = server_folder(&scratch);
    let updates = folder(&program);
    let zip = linux_package(4);
    stage(&updates, &release_of(4, &zip), &zip).unwrap();
    assert_eq!(apply_staged(&updates, &program, Some(4)).unwrap(), None);
    assert!(!updates.join("staged").exists());

    let zip = linux_package(6);
    stage(&updates, &release_of(6, &zip), &zip).unwrap();
    fs::remove_file(updates.join("staged/update.json")).unwrap();
    assert!(apply_staged(&updates, &program, Some(4)).is_err());
    assert!(!updates.join("staged").exists());
    assert_eq!(fs::read_to_string(&program).unwrap(), "program 4");
}

#[test]
fn a_run_with_no_restart_lock_does_not_wait() {
    let scratch = Scratch::new();
    wait_for_earlier_run(&scratch.0);
    fs::write(scratch.0.join("restart.lock"), "").unwrap();
    // Nobody holds it: it is taken at once and removed.
    wait_for_earlier_run(&scratch.0);
    assert!(!scratch.0.join("restart.lock").exists());
}

#[test]
fn the_restart_lock_is_made_with_its_folder() {
    let scratch = Scratch::new();
    let updates = scratch.0.join(FOLDER);
    let lock = hold_restart_lock(&updates).unwrap();
    assert!(updates.join("restart.lock").exists());
    drop(lock);
    // The run that held it is gone: the next one goes on at once and removes it.
    wait_for_earlier_run(&updates);
    assert!(!updates.join("restart.lock").exists());
}

/// The build a test offers, with its package.
type Offered = Option<(Release, Vec<u8>)>;

/// Builds offered by a test, and what the updater asked of it.
#[derive(Clone, Default)]
pub(super) struct Fake {
    newest: Arc<Mutex<Offered>>,
    fail: Arc<Mutex<bool>>,
    /// The portal refuses Dev: the license key's owner is not a developer.
    refuse_dev: Arc<Mutex<bool>>,
    asked: Arc<AtomicUsize>,
    /// The channels asked for, in order.
    channels: Arc<Mutex<Vec<String>>>,
    pub(super) downloads: Arc<AtomicUsize>,
}

impl Fake {
    pub(super) fn offer(&self, build: u64) {
        self.offer_on("release", build);
    }

    fn offer_on(&self, channel: &str, build: u64) {
        let zip = linux_package(build);
        let release = Release {
            channel: channel.into(),
            ..release_of(build, &zip)
        };
        *self.newest.lock().unwrap() = Some((release, zip));
    }
}

impl ReleaseSource for Fake {
    fn newest(&self, channel: &str, platform: &str) -> anyhow::Result<Newest> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.channels.lock().unwrap().push(channel.to_owned());
        if *self.fail.lock().unwrap() {
            anyhow::bail!("the portal is unreachable");
        }
        assert_eq!(platform, "linux");
        if channel == "dev" && *self.refuse_dev.lock().unwrap() {
            return Ok(Newest::DeveloperOnly);
        }
        let offered = self.newest.lock().unwrap();
        let release = offered.as_ref().map(|(release, _)| release.clone());
        Ok(Newest::from(
            release.filter(|release| release.channel == channel),
        ))
    }

    fn download(&self, _release: &Release) -> anyhow::Result<Vec<u8>> {
        self.downloads.fetch_add(1, Ordering::SeqCst);
        Ok(self.newest.lock().unwrap().as_ref().unwrap().1.clone())
    }
}

/// Whether a new build can read the server's files, as a test says, and how often it was asked.
#[derive(Clone, Default)]
pub(super) struct Reads {
    pub(super) wrong: Arc<Mutex<Option<String>>>,
    pub(super) asked: Arc<AtomicUsize>,
}

impl Fits for Reads {
    fn fits(&self, program: &Path) -> anyhow::Result<()> {
        assert!(program.is_file(), "{}", program.display());
        self.asked.fetch_add(1, Ordering::SeqCst);
        match &*self.wrong.lock().unwrap() {
            Some(wrong) => anyhow::bail!("{wrong}"),
            None => Ok(()),
        }
    }
}

pub(super) fn updater(fake: &Fake, options: Options, this: ThisBuild, folder: &Path) -> Updater {
    updater_asking(fake, options, this, folder, Reads::default())
}

pub(super) fn updater_asking(
    fake: &Fake,
    options: Options,
    this: ThisBuild,
    folder: &Path,
    reads: Reads,
) -> Updater {
    let server = Installed {
        this,
        folder: folder.to_path_buf(),
        fits: Box::new(reads),
    };
    Updater::new(Box::new(fake.clone()), options, server)
}

pub(super) const BUILD_4: ThisBuild = ThisBuild {
    build: Some(4),
    platform: Some("linux"),
    image: false,
};

fn installing(restart_when_empty: bool) -> Options {
    Options {
        restart_when_empty,
        ..Options::default()
    }
}

#[test]
fn the_image_a_build_made_by_hand_and_a_folder_that_takes_no_file_only_name_a_newer_build() {
    let (scratch, fake) = (Scratch::new(), Fake::default());
    fake.offer(5);
    let now = Instant::now();
    let image = ThisBuild {
        image: true,
        ..BUILD_4
    };
    let by_hand = ThisBuild {
        build: None,
        ..BUILD_4
    };
    for this in [image, by_hand] {
        let mut told = updater(&fake, installing(true), this, &scratch.0);
        assert_eq!(told.tick(now, Some(0)), Step::Wait);
        assert_eq!(told.staged(), None);
    }
    // A file where the folder should be: nothing can be written into it.
    let closed = scratch.0.join("a-file");
    fs::write(&closed, "").unwrap();
    let mut told = updater(&fake, installing(true), BUILD_4, &closed);
    assert_eq!(told.tick(now, Some(0)), Step::Wait);
    assert_eq!(fake.downloads.load(Ordering::SeqCst), 0);
    assert!(!scratch.0.join("staged").exists());
}

#[test]
fn a_newer_build_is_staged_and_restarted_into_once_no_player_is_on() {
    let (scratch, fake) = (Scratch::new(), Fake::default());
    fake.offer(5);
    let now = Instant::now();
    let mut later = updater(&fake, installing(false), BUILD_4, &scratch.0);
    assert_eq!(later.tick(now, Some(0)), Step::Wait);
    assert_eq!(later.staged(), Some(5));
    assert!(scratch.0.join("staged/romevi-server").is_file());

    let mut soon = updater(&fake, installing(true), BUILD_4, &scratch.0);
    assert_eq!(soon.tick(now, Some(3)), Step::Wait);
    assert_eq!(soon.tick(now, None), Step::Wait);
    assert_eq!(soon.tick(now, Some(0)), Step::Restart(5));
}

/// Longer than any server waits between two looks.
const DAYS: std::time::Duration = std::time::Duration::from_secs(10 * 24 * 60 * 60);

#[test]
fn a_running_server_looks_no_more_once_the_look_of_its_start_succeeded() {
    let (scratch, fake) = (Scratch::new(), Fake::default());
    let start = Instant::now();
    let mut running = updater(&fake, installing(true), BUILD_4, &scratch.0);
    running.tick(start, Some(0));
    // Build 5 comes out while the server runs: only its next start finds it.
    fake.offer(5);
    for later in [RETRY_EVERY, DAYS] {
        assert_eq!(running.tick(start + later, Some(0)), Step::Wait);
    }
    assert_eq!(fake.asked.load(Ordering::SeqCst), 1);
    assert_eq!(running.staged(), None);
    let mut next = updater(&fake, installing(false), BUILD_4, &scratch.0);
    next.tick(start, Some(0));
    assert_eq!(next.staged(), Some(5));
    next.tick(start + DAYS, Some(0));
    assert_eq!(fake.asked.load(Ordering::SeqCst), 2);
    assert_eq!(fake.downloads.load(Ordering::SeqCst), 1);
    assert!(!next.downloading().load(Ordering::SeqCst));
}

#[test]
fn an_unreachable_portal_or_a_bad_download_stages_nothing() {
    let (scratch, fake) = (Scratch::new(), Fake::default());
    *fake.fail.lock().unwrap() = true;
    let mut updates = updater(&fake, installing(true), BUILD_4, &scratch.0);
    let start = Instant::now();
    assert_eq!(updates.tick(start, Some(0)), Step::Wait);

    *fake.fail.lock().unwrap() = false;
    fake.offer(5);
    if let Some((release, _)) = fake.newest.lock().unwrap().as_mut() {
        release.sha256 = "00".repeat(32);
    }
    assert_eq!(updates.tick(start + RETRY_EVERY / 2, Some(0)), Step::Wait);
    assert_eq!(fake.downloads.load(Ordering::SeqCst), 0, "not yet");
    assert_eq!(updates.tick(start + RETRY_EVERY, Some(0)), Step::Wait);
    assert_eq!(fake.downloads.load(Ordering::SeqCst), 1);
    assert_eq!(updates.staged(), None);
    assert!(!scratch.0.join("staged").exists());
    // Again until it is here.
    fake.offer(5);
    let third = start + RETRY_EVERY * 2;
    assert_eq!(updates.tick(third, Some(0)), Step::Restart(5));
}

/// Options that follow Dev.
fn on_dev() -> Options {
    Options {
        channel: "dev",
        ..Options::default()
    }
}

#[test]
fn dev_without_a_developers_key_follows_release_until_the_owner_is_a_developer() {
    let (scratch, fake) = (Scratch::new(), Fake::default());
    *fake.refuse_dev.lock().unwrap() = true;
    fake.offer(5);
    let mut updates = updater(&fake, on_dev(), BUILD_4, &scratch.0);
    let start = Instant::now();
    updates.tick(start, Some(3));
    assert_eq!(updates.following(), "release");
    assert_eq!(*fake.channels.lock().unwrap(), ["dev", "release"]);
    // The running server stays with that; its next start asks for Dev first again.
    *fake.refuse_dev.lock().unwrap() = false;
    fake.offer_on("dev", 6);
    updates.tick(start + DAYS, Some(3));
    assert_eq!(updates.following(), "release");
    let mut next = updater(&fake, on_dev(), BUILD_4, &scratch.0);
    next.tick(start, Some(3));
    assert_eq!((next.following(), next.staged()), ("dev", Some(6)));
    assert_eq!(*fake.channels.lock().unwrap(), ["dev", "release", "dev"]);
}

#[test]
fn a_release_fix_is_staged_for_a_dev_server_whose_key_is_refused() {
    let (scratch, fake) = (Scratch::new(), Fake::default());
    *fake.refuse_dev.lock().unwrap() = true;
    fake.offer(5);
    let mut updates = updater(&fake, on_dev(), BUILD_4, &scratch.0);
    updates.tick(Instant::now(), Some(3));
    assert_eq!(updates.staged(), Some(5));
}

#[test]
fn a_developers_key_follows_dev() {
    let (scratch, fake) = (Scratch::new(), Fake::default());
    fake.offer_on("dev", 6);
    let mut updates = updater(&fake, on_dev(), BUILD_4, &scratch.0);
    updates.tick(Instant::now(), Some(3));
    assert_eq!(updates.following(), "dev");
    assert_eq!(updates.staged(), Some(6));
    assert_eq!(*fake.channels.lock().unwrap(), ["dev"]);
}

/// A made-up license key: never a real one.
const TEST_KEY: &str = "romevi_sk_madeupkeyforthetests";

/// A portal on this machine giving `answers` (status line, body), one per connection; the thread
/// gives back the questions it got.
fn portal_answering(
    answers: Vec<(&'static str, Vec<u8>)>,
) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let mut questions = Vec::new();
        for (status, body) in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let mut question = Vec::new();
            let mut buffer = [0; 1024];
            while !question.windows(4).any(|end| end == b"\r\n\r\n") {
                let read = stream.read(&mut buffer).unwrap();
                if read == 0 {
                    break;
                }
                question.extend_from_slice(&buffer[..read]);
            }
            let head = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
            questions.push(String::from_utf8(question).unwrap().to_ascii_lowercase());
        }
        questions
    });
    (origin, thread)
}

fn refusal(code: &str) -> Vec<u8> {
    json!({"error": {"code": code, "message": "refused"}})
        .to_string()
        .into_bytes()
}

#[test]
fn dev_is_asked_with_the_license_key_in_a_header_and_release_without_it() {
    let key_header = format!("authorization: license {TEST_KEY}");
    let (origin, questions) = portal_answering(vec![
        ("403 Forbidden", refusal("developer_only")),
        ("200 OK", b"[]".to_vec()),
    ]);
    let portal = PortalDownloads::new(&origin, Some(TEST_KEY));
    assert_eq!(
        portal.newest("dev", "linux").unwrap(),
        Newest::DeveloperOnly
    );
    assert_eq!(portal.newest("release", "linux").unwrap(), Newest::Nothing);
    let questions = questions.join().unwrap();
    assert!(questions[0].starts_with("get /api/v1/downloads?channel=dev http/1.1\r\n"));
    assert!(questions[0].contains(&key_header), "{}", questions[0]);
    assert_eq!(
        questions[0].matches(TEST_KEY).count(),
        1,
        "the key is in the header only"
    );
    assert!(!questions[1].contains(TEST_KEY), "{}", questions[1]);
}

#[test]
fn a_dev_build_is_fetched_from_the_portal_with_the_key() {
    let zip = linux_package(6);
    let release = Release {
        channel: "dev".into(),
        ..release_of(6, &zip)
    };
    let file = format!("/api/v1/downloads/{}/file", release.id);
    let (key, manifest) = signed(&release);
    let (origin, questions) = portal_answering(vec![
        ("200 OK", manifest),
        ("200 OK", json!({ "url": file }).to_string().into_bytes()),
        ("200 OK", zip.clone()),
    ]);
    let fetched = PortalDownloads::new(&origin, Some(TEST_KEY))
        .signed_with(key)
        .download(&release)
        .unwrap();
    assert_eq!(fetched, zip);
    for question in questions.join().unwrap() {
        assert!(question.contains(&format!("authorization: license {TEST_KEY}")));
    }
}

#[test]
fn a_key_the_portal_does_not_know_is_named_without_showing_it() {
    let (origin, questions) =
        portal_answering(vec![("401 Unauthorized", refusal("license_invalid"))]);
    let error = PortalDownloads::new(&origin, Some(TEST_KEY))
        .newest("dev", "linux")
        .unwrap_err();
    questions.join().unwrap();
    let error = format!("{error:#}");
    assert!(error.contains("unknown or rotated"), "{error}");
    assert!(!error.contains(TEST_KEY), "{error}");
}

#[test]
fn without_a_key_or_https_dev_is_not_asked_for() {
    // Nothing answers at these addresses: Dev is refused without a question.
    for (origin, key) in [
        ("https://portal.invalid", None),
        ("http://portal.invalid", Some(TEST_KEY)),
    ] {
        let portal = PortalDownloads::new(origin, key);
        assert_eq!(
            portal.newest("dev", "linux").unwrap(),
            Newest::DeveloperOnly,
            "{origin}"
        );
    }
}

/// The portal's answer with the signed manifest of `release`, and the key it is signed with.
fn signed(release: &Release) -> (String, Vec<u8>) {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use ed25519_dalek::{Signer, SigningKey};
    let mut secret = [0; 32];
    getrandom::fill(&mut secret).unwrap();
    let key = SigningKey::from_bytes(&secret);
    let public = key.verifying_key().to_bytes();
    let part = |value: serde_json::Value| URL_SAFE_NO_PAD.encode(value.to_string());
    let header = json!({"alg": "EdDSA", "kid": super::signature::key_id(&public),
        "typ": "romevi-release-manifest+jws"});
    let payload = json!({"format": 1, "product": "server", "channel": release.channel,
        "platform": release.platform, "version": release.build.to_string(),
        "package": {"name": "x.zip", "size": release.size, "sha256": release.sha256}});
    let input = format!("{}.{}", part(header), part(payload));
    let signature = URL_SAFE_NO_PAD.encode(key.sign(input.as_bytes()).to_bytes());
    let answer = json!({ "manifest": format!("{input}.{signature}") });
    (
        URL_SAFE_NO_PAD.encode(public),
        answer.to_string().into_bytes(),
    )
}

#[test]
fn a_build_without_our_signature_or_with_anothers_is_not_fetched() {
    let zip = linux_package(6);
    let release = release_of(6, &zip);
    let (key, ours) = signed(&release);
    let (_, strangers) = signed(&release);
    let older = Release {
        build: 5,
        ..release.clone()
    };
    let refused = |release: &Release, answer: Vec<u8>, why: &str| {
        // Only the signature is asked for: nothing would answer a question for the package.
        let (origin, questions) = portal_answering(vec![("200 OK", answer)]);
        let error = PortalDownloads::new(&origin, None)
            .signed_with(key.clone())
            .download(release)
            .unwrap_err();
        assert_eq!(questions.join().unwrap().len(), 1);
        let error = format!("{error:#}");
        assert!(error.contains(why), "{error}");
    };
    refused(&release, br#"{"manifest": null}"#.to_vec(), "no signature");
    refused(&release, strangers, "a key this server does not know");
    refused(&older, ours.clone(), "not the one its signature is for");
    let broken = String::from_utf8(ours).unwrap().replace("\"}", "AA\"}");
    refused(&release, broken.into_bytes(), "signature");
}
