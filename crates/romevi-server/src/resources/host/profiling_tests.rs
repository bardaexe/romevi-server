// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::resources::figures::WINDOW;
use crate::resources::profiling::Wish;
use crate::resources::tests::Fixture;
use std::time::{Duration, Instant};

fn server() -> crate::Server {
    crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

fn start(resource: Option<&str>, seconds: u32) -> Wish {
    Wish::Start {
        resource: resource.map(str::to_owned),
        seconds,
    }
}

#[test]
fn the_figures_are_published_with_the_database_s_calls() {
    let fixture = Fixture::new();
    fixture.resource(
        "bank",
        "scripts = ['server.lua']",
        "Command.Register('save', function() Storage.Set('a', 1) Storage.Get('a') end)",
    );
    let mut host = fixture.host(&["bank"]);
    let server = server();
    let now = Instant::now();
    host.measure(&server.shared, now);
    assert!(server.shared.resource_figures().resources.is_empty());
    host.console("save").unwrap();
    host.measure(&server.shared, now + WINDOW);
    let figures = server.shared.resource_figures();
    let bank = figures.of("bank").unwrap();
    assert_eq!(bank.total.database_calls, 2, "{:?}", host.runtime.errors);
    assert_eq!(figures.turns, 1);
}

#[test]
fn a_recording_ends_by_itself_and_only_one_runs_at_a_time() {
    let fixture = Fixture::new();
    fixture.resource(
        "race",
        "scripts = ['server.lua']",
        "Command.Register('lap', function() print('lap') end)",
    );
    let mut host = fixture.host(&["race"]);
    let server = server();
    server
        .shared
        .config_directory
        .set(fixture.0.clone())
        .unwrap();
    let now = Instant::now();
    let shared = &server.shared;
    assert!(host.profile_wish(shared, Wish::Stop, now).is_err());
    let nobody = host.profile_wish(shared, start(Some("nobody"), 5), now);
    assert_eq!(nobody.unwrap_err(), "nobody is not running");
    let status = host.profile_wish(shared, start(None, 5), now).unwrap();
    assert!(status.running && status.seconds == 5);
    assert!(host.profile_wish(shared, start(None, 5), now).is_err());
    host.console("lap").unwrap();
    host.profile_maintain(shared, now + Duration::from_secs(4));
    assert!(shared.profile_status().running);
    host.profile_maintain(shared, now + Duration::from_secs(5));
    let status = shared.profile_status();
    assert!(!status.running);
    assert!(status.summary.iter().all(|cost| cost.resource == "race"));
    assert!(!status.summary.is_empty());
    assert!(host.profile_wish(shared, Wish::Stop, now).is_err());
}

#[test]
fn a_resource_that_asks_never_waits_for_its_own_thread() {
    use crate::resources::service::{ON_THE_RESOURCES_THREAD, Request, Service};
    let server = server();
    // The resources' queue, which nobody reads: whoever waited would get no answer.
    let (requests, waiting) = crate::resources::queue::queue();
    let service = Service {
        requests,
        heard: Default::default(),
    };
    assert!(server.shared.resources.set(service).is_ok());
    ON_THE_RESOURCES_THREAD.set(true);
    let status = server.shared.profile_start(Some("race".into()), Some(9));
    ON_THE_RESOURCES_THREAD.set(false);
    let status = status.unwrap();
    assert!(status.running && status.seconds == 9);
    assert!(matches!(
        waiting.next(Duration::ZERO),
        Ok(Request::Profile(wish, _)) if wish == start(Some("race"), 9)
    ));
}
