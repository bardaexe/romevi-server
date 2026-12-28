// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What this game knows of a server's apps, and which of them is open.

use std::collections::BTreeMap;
use std::time::Instant;

use romevi_nui::ipc::PHONE_VIEW;
use romevi_session::packet::{ToClient, ToServer};
use romevi_session::phone::apps::{ANNOUNCED, Content, Tell};
use romevi_session::phone::{Event, Kind, Target};
use serde_json::Value;

use super::back::Back;
use super::list::{self, List};
use super::open::Open;
use crate::game::Game;
use crate::pages::{dui, host};
use crate::platform::phone_apps as shared;

#[derive(Default)]
pub(super) struct State {
    pub(super) inbox: Vec<ToClient>,
    /// What the open page called: the call's name after [`super::CALLS`], and what it said.
    pub(super) calls: Vec<(String, Value)>,
    /// The server was told that this game shows such apps, or that it does not.
    told: bool,
    pub(super) apps: BTreeMap<u32, Content>,
    /// The app the server wants open, until the phone is in the hand.
    pub(super) wanted: Option<u32>,
    pub(super) open: Option<Open>,
}

/// What the player did with an app, as the phone itself would have said it.
pub(super) fn say_event(kind: Kind, app: u32) {
    shared::say(ToServer::PhoneEvent(Event {
        kind,
        app: Target::App(app),
        row: 0,
        list: false,
        album: None,
    }));
}

impl State {
    /// Tell a server that has such apps, once a session, whether this game shows them.
    pub(super) fn tell_support(&mut self) {
        let announced = || {
            crate::platform::features::current().is_some_and(|features| features.system(ANNOUNCED))
        };
        if !self.told && announced() {
            self.told = true;
            let shows = host::possible() && romevi_game::phone::support().apps;
            shared::say(ToServer::PhoneAppsSupport { shows });
        }
    }

    pub(super) fn receive(&mut self, packet: ToClient) {
        match packet {
            ToClient::PhoneApps { apps } => {
                self.apps = apps
                    .into_iter()
                    .map(|shown| (shown.app, shown.content))
                    .collect();
                shared::set_apps(self.apps.keys().copied().collect());
                tracing::info!(
                    "phone: apps with a page of the server's: {:?}",
                    self.apps.keys().collect::<Vec<_>>()
                );
                let stays = |open: &Open| self.apps.get(&open.app) == Some(&open.content);
                if self.open.as_ref().is_some_and(|open| !stays(open)) {
                    self.close();
                }
                // Its page is loaded by the time the player opens one.
                if self.apps.values().any(|content| *content == Content::List) {
                    host::reshow_builtin(&list::PAGE);
                }
            }
            ToClient::PhoneView(view) => {
                if let Some(open) = self.open.as_mut().filter(|open| open.app == view.app) {
                    open.list.show(view);
                }
            }
            ToClient::PhoneApp { tell } => self.told_to(tell),
            _ => {}
        }
    }

    fn told_to(&mut self, tell: Tell) {
        match tell {
            Tell::Open(app) => {
                let open = self.open.as_ref().is_some_and(|open| open.app == app);
                self.wanted = (!open).then_some(app);
            }
            Tell::Close(app) => {
                self.wanted.take_if(|wanted| *wanted == app);
                if self.open.as_ref().is_some_and(|open| open.app == app) {
                    self.close();
                }
            }
            Tell::Focus { app, focus, cursor } => {
                if let Some(open) = self.open.as_mut().filter(|open| open.app == app) {
                    open.hands = (focus, focus && cursor);
                    open.give_hands();
                }
            }
            Tell::Message { app, data } => {
                let page = |open: &Open| open.app == app && open.content != Content::List;
                if self.open.as_ref().is_some_and(page) {
                    dui::message(PHONE_VIEW, data);
                }
            }
        }
    }

    /// App `app` opens: its page is made, and shown once it has drawn itself.
    pub(super) fn open(&mut self, app: u32, now: Instant) {
        self.close();
        let Some(content) = self.apps.get(&app).cloned() else {
            tracing::warn!("phone: app {app} was opened and the server has none of that number");
            return;
        };
        tracing::info!("phone: app {app} opens");
        let hands = match &content {
            Content::List => {
                host::reshow_builtin(&list::PAGE);
                dui::open_app(list::RESOURCE.to_owned(), list::FILE.to_owned(), false);
                (false, false)
            }
            Content::Page {
                resource,
                page,
                sideways,
                keyboard,
                cursor,
            } => {
                dui::open_app(resource.clone(), page.clone(), *sideways);
                (*keyboard || *cursor, *cursor)
            }
        };
        shared::set_open(Some(app));
        let open = Open {
            app,
            content,
            since: now,
            unseen: None,
            drawn: false,
            hands,
            typing: false,
            back: Back::default(),
            list: List::default(),
        };
        open.give_hands();
        self.calls.clear();
        self.open = Some(open);
    }

    /// The open app closes, if one is: the phone shows its home screen again.
    pub(super) fn close(&mut self) {
        if let Some(open) = self.open.take() {
            tracing::info!(
                "phone: app {} closes after {} ms ({})",
                open.app,
                open.since.elapsed().as_millis(),
                if open.drawn { "seen" } else { "not seen" }
            );
            dui::close_app();
            shared::set_open(None);
            say_event(Kind::Closed, open.app);
        }
    }

    /// One frame of the open app.
    pub(super) fn step(&mut self, game: &Game, now: Instant) {
        let calls = std::mem::take(&mut self.calls);
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let mut home = calls
            .into_iter()
            .fold(false, |home, (name, body)| open.called(&name, body) || home);
        open.list.step();
        home |= open.buttons(game, now);
        if let Some(why) = open.lost(now) {
            tracing::warn!("phone: app {} closes: {why}", open.app);
            home = true;
        }
        if home {
            self.close();
        }
    }
}
