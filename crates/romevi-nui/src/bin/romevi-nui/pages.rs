// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The servers' pages' host: set up, and its main loop.

use romevi_nui::{
    console, guard, keys,
    shm::{self, Shared},
    web::{self, Pages},
};
use servo::{Preferences, RenderingContext, ServoBuilder, WebViewBuilder};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, VecDeque},
    rc::Rc,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use super::*;

pub(super) fn clamp(width: u32, height: u32) -> (u32, u32) {
    (
        width.clamp(320, shm::MAX_WIDTH),
        height.clamp(200, shm::MAX_HEIGHT),
    )
}

/// The engine's preferences for servers' pages: no proxy, not even one of the player's environment
/// (the engine reads no other). It would look the sites' names up and connect to them itself, out of
/// the connection guard's sight.
fn without_proxy() -> Preferences {
    Preferences {
        network_http_proxy_uri: String::new(),
        network_https_proxy_uri: String::new(),
        network_http_no_proxy: String::new(),
        ..preferences()
    }
}

impl Host {
    /// Where the program may connect: the internet while a page of a running resource (over the
    /// screen or in a view) lists a site the player allowed, nowhere otherwise. Before each of the
    /// engine's turns, so no page's first request comes too early.
    fn reach(&self) {
        let web = self.pages.borrow().reach_the_web() || self.views.reach_the_web();
        let policy = if web {
            guard::Policy::Public
        } else {
            guard::Policy::Nothing
        };
        if policy != guard::policy() {
            // Libraries loaded since the last look are covered before anything connects.
            guard::refresh();
            guard::set_policy(policy);
        }
    }

    /// Once a second: libraries that came late (GStreamer's plugins) are covered too, and the log
    /// hears of refused connections.
    pub(super) fn watch_connections(&self) {
        guard::refresh();
        for note in guard::notes(Instant::now()) {
            self.delegate.note(note);
        }
    }
}

/// The host with its engine, showing the frame holder and no page yet.
fn pages_host(
    picture: Shared,
    context: Rc<dyn RenderingContext>,
    frames: Rc<Frames>,
    waker: Waker,
) -> Host {
    let servo = ServoBuilder::default()
        .preferences(without_proxy())
        .event_loop_waker(Box::new(waker.clone()))
        .build();
    let pages = Rc::new(RefCell::new(Pages::default()));
    let delegate = Rc::new(Delegate {
        pages: Rc::clone(&pages),
        everything: console::everything(),
        ..Delegate::default()
    });
    let webview = WebViewBuilder::new(&servo, context.clone())
        .delegate(delegate.clone())
        .clipboard_delegate(Rc::new(Clipboard::default()))
        .url(
            web::ROOT_URL
                .parse()
                .unwrap_or_else(|e| fail("the frame holder's address", &e)),
        )
        .build();
    webview.show();
    webview.set_focused(true);
    let stats = stats_wanted();
    Host {
        servo,
        canvas: Canvas::new(webview, context, picture),
        frames,
        focused: BTreeSet::new(),
        waker,
        delegate,
        pages,
        views: Views::new(stats),
        versions: BTreeMap::new(),
        outbox: Vec::new(),
        files: BTreeMap::new(),
        calls: BTreeMap::new(),
        next: 0,
        refused: BTreeSet::new(),
        scripts: VecDeque::new(),
        hands: Hands::new(),
        presses: keys::Presses::default(),
        sound: sound(),
        stats: stats.then(Stats::default),
    }
}

/// The servers' pages, until the game goes.
pub(super) fn run_pages(arguments: &Arguments) -> ! {
    let picture =
        Shared::from_handle(arguments.frame).unwrap_or_else(|e| fail("the picture's memory", &e));
    let (messages, waker) = listen(connect(arguments));
    let frames = Rc::new(Frames::new(LOOKED_AT));
    let (width, height) = clamp(arguments.width, arguments.height);
    let context = drawing(width, height, &frames)
        .unwrap_or_else(|e| fail("making a picture to draw into", &e));
    let mut host = pages_host(picture, context, frames, waker);
    let mut ticked = Instant::now();
    'run: loop {
        let turn_began = Instant::now();
        phase(Phase::Spin);
        host.reach();
        host.servo.spin_event_loop();
        phase(Phase::Serve);
        host.serve();
        host.flush();
        phase(Phase::Messages);
        if !take(&mut host, &messages) {
            break 'run;
        }
        phase(Phase::Write);
        if ticked.elapsed() >= Duration::from_secs(1) {
            ticked = Instant::now();
            host.tick();
        }
        if !tell(&mut host) {
            break 'run;
        }
        // The screen's pages first, then the pages drawn into the world, in turn.
        host.publish();
        host.views.publish(PAINT_BUDGET);
        // A click or key that came while the picture was made reaches the page in this turn,
        // not after the pause and another picture.
        phase(Phase::Messages);
        if !take(&mut host, &messages) {
            break 'run;
        }
        phase(Phase::Spin);
        host.reach();
        host.servo.spin_event_loop();
        host.keep_pace();
        TURNED.store(since_born().max(1), Ordering::Release);
        if let Some(stats) = host.stats.as_mut() {
            stats.turned(turn_began.elapsed());
        }
        phase(Phase::Rest);
        if !host.rest(&messages) {
            break 'run;
        }
    }
    // The engine's threads do not all end by themselves; the game is gone, so is this.
    std::process::exit(0);
}
