// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! In-game functions: the server's `fn.*` packets, carried from the session thread to the
//! framework's tick, where the Lua runtime runs them once a frame (`crate::ingame::scripts::tick`),
//! and their answers back. Also the pages' calls that code in this game took (`Nui.OnCallback` in
//! an in-game function), and the keys (with the models' screens) in-game functions read.
//!
//! The runtime (`romevi-lua.dll`) is loaded with the first packet, for any resource.

use romevi_script_loader::Callback;
use romevi_session::packet::{Keys, Page, ToClient, ToServer};
use std::collections::{BTreeSet, VecDeque};
use std::sync::Mutex;

/// Packets waiting for the game's frame; past this the oldest go (a run among them fails).
const INBOX: usize = 4096;
/// Answers waiting for the session thread.
const OUTBOX: usize = 4096;
/// Page calls waiting for the game's frame.
const CALLBACKS: usize = 256;
/// HTTP's "too many requests", for a callback past [`CALLBACKS`].
const TOO_MANY_REQUESTS: u16 = 429;

#[derive(Default)]
struct Mailbox {
    packets: VecDeque<ToClient>,
    callbacks: VecDeque<Callback>,
    answers: VecDeque<ToServer>,
    /// The page calls this game's code takes, by resource and name.
    local: BTreeSet<(String, String)>,
    /// The session was taken back: the runtime starts over.
    reset: bool,
    /// What the server was told the resources' code does to this player.
    effects: super::effects::Said,
}

impl Mailbox {
    /// Whose the page's calls are after `page`: this game's code's, or the server's.
    fn heed(&mut self, page: &Page) {
        match page {
            Page::Callback { resource, name } => {
                self.local.insert((resource.clone(), name.clone()));
            }
            Page::CallbackEnd { resource, name } => {
                self.local.remove(&(resource.clone(), name.clone()));
            }
            Page::Release { resource } => self.local.retain(|(owner, _)| owner != resource),
            _ => {}
        }
    }
}

static MAILBOX: Mutex<Option<Mailbox>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Mailbox) -> T) -> Option<T> {
    MAILBOX
        .lock()
        .ok()
        .map(|mut mailbox| f(mailbox.get_or_insert_with(Mailbox::default)))
}

/// The keys since the last frame, from the runtime's input poll.
#[derive(Default)]
struct Input {
    held: BTreeSet<u32>,
    pressed: BTreeSet<u32>,
    released: BTreeSet<u32>,
}

static INPUT: Mutex<Option<Input>> = Mutex::new(None);

/// The runtime's input poll (`romevi_input_v1`): `keys` held, as it gives them. `blocked`: the
/// game is not in front, its menu is open, or a page has the keyboard; then nothing is held.
pub fn input(keys: &[u32], blocked: bool) {
    let Ok(mut input) = INPUT.lock() else {
        return;
    };
    let input = input.get_or_insert_with(Input::default);
    crate::platform::model_screen::set_input_blocked(blocked);
    let held: BTreeSet<u32> = if blocked {
        BTreeSet::new()
    } else {
        keys.iter()
            .map(|key| key & crate::pages::host::KEY_CODE)
            .filter(|code| *code != 0)
            .collect()
    };
    let log = crate::platform::settings::keys_log();
    for code in held.difference(&input.held) {
        if log {
            tracing::info!("keys: 0x{code:02X} down");
        }
        input.pressed.insert(*code);
    }
    for code in input.held.difference(&held) {
        if log {
            let why = if blocked {
                " (blocked: a page has the keyboard, the game's menu is open or the game is not in front)"
            } else {
                ""
            };
            tracing::info!("keys: 0x{code:02X} up{why}");
        }
        input.released.insert(*code);
    }
    input.held = held;
}

/// The keys of this frame; the edges start over.
fn keys() -> Keys {
    let Ok(mut input) = INPUT.lock() else {
        return Keys::default();
    };
    let input = input.get_or_insert_with(Input::default);
    let keys = Keys {
        held: input.held.iter().copied().collect(),
        pressed: std::mem::take(&mut input.pressed).into_iter().collect(),
        released: std::mem::take(&mut input.released).into_iter().collect(),
        screens: crate::platform::model_screen::screens(),
        focus: crate::pages::host::focused_view(),
    };
    if crate::platform::settings::keys_log()
        && !(keys.pressed.is_empty() && keys.released.is_empty())
    {
        let codes = |codes: &[u32]| {
            codes
                .iter()
                .map(|code| format!("0x{code:02X}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        tracing::info!(
            "keys: the game's frame takes pressed [{}] released [{}]",
            codes(&keys.pressed),
            codes(&keys.released)
        );
    }
    keys
}

/// The keys of this frame, for tests of who hears of a key; they take [`SERIAL`] first.
#[cfg(test)]
pub(crate) fn keys_for_tests() -> Keys {
    keys()
}

/// The mailbox and the keys are the process's own: tests that read a frame take turns, or one
/// test's frame takes the other's key edges.
#[cfg(test)]
pub(crate) static SERIAL: Mutex<()> = Mutex::new(());

/// From the session thread: a `fn.*` packet the server pushed.
pub fn deliver(packet: ToClient) {
    with(|mailbox| {
        if mailbox.packets.len() >= INBOX
            && let Some(ToClient::Run { task, .. }) = mailbox.packets.pop_front()
        {
            push_answer(
                mailbox,
                ToServer::Failed {
                    task,
                    error: "the game fell behind and dropped the run".into(),
                },
            );
        }
        mailbox.packets.push_back(packet);
    });
}

/// From the game's frame: an in-game function of `resource` runs `native` now. The server is told
/// what that does to this player, when it is news.
pub(super) fn ran(resource: &str, native: &romevi_natives::Native) {
    let effects = native.effects();
    // Most calls only read something: nothing to say, and nothing to wait for.
    if effects.is_none() {
        return;
    }
    let now = std::time::Instant::now();
    with(|mailbox| {
        if let Some(news) = mailbox.effects.note(resource, effects, now) {
            push_answer(mailbox, news);
        }
    });
}

fn push_answer(mailbox: &mut Mailbox, answer: ToServer) {
    if mailbox.answers.len() >= OUTBOX {
        mailbox.answers.pop_front();
    }
    mailbox.answers.push_back(answer);
}

/// From the session thread: whether code in this game takes the page's call. If so it is kept
/// for the game's frame (and its answer goes to the page from there).
pub fn take_callback(callback: &ToServer) -> bool {
    let ToServer::NuiCallback {
        resource,
        name,
        id,
        body,
    } = callback
    else {
        return false;
    };
    with(|mailbox| {
        if !mailbox.local.contains(&(resource.clone(), name.clone())) {
            return false;
        }
        if mailbox.callbacks.len() >= CALLBACKS {
            crate::pages::host::fail(*id, TOO_MANY_REQUESTS, "too many callbacks at once");
            return true;
        }
        mailbox.callbacks.push_back(Callback {
            resource: resource.clone(),
            name: name.clone(),
            id: *id,
            body: body.clone(),
        });
        true
    })
    .unwrap_or(false)
}

/// From the session thread: what the runs gave back, for the server.
pub fn answers() -> Vec<ToServer> {
    with(|mailbox| mailbox.answers.drain(..).collect()).unwrap_or_default()
}

/// From the session thread: answers that could not be sent go back to the front.
pub fn unsent(answers: Vec<ToServer>) {
    with(|mailbox| {
        for answer in answers.into_iter().rev() {
            mailbox.answers.push_front(answer);
        }
        mailbox.answers.truncate(OUTBOX);
    });
}

/// The session was taken back: the server starts over with this game, and so does the runtime.
pub fn reconnected() {
    with(|mailbox| {
        *mailbox = Mailbox {
            reset: true,
            ..Mailbox::default()
        };
    });
}

/// What the game's frame takes: the server's packets, and the page calls in-game functions took.
pub(crate) struct Frame {
    pub reset: bool,
    pub packets: Vec<ToClient>,
    pub functions: Vec<Callback>,
    pub keys: Keys,
}

pub(crate) fn frame() -> Frame {
    let (reset, packets, functions) = with(|mailbox| {
        (
            std::mem::take(&mut mailbox.reset),
            mailbox.packets.drain(..).collect::<Vec<_>>(),
            mailbox.callbacks.drain(..).collect::<Vec<_>>(),
        )
    })
    .unwrap_or_default();
    Frame {
        reset,
        packets,
        functions,
        keys: keys(),
    }
}

/// What the runtime said, from the game's frame: answers for the server, and what goes to the
/// pages.
pub(crate) fn said(packets: Vec<ToServer>, pages: Vec<Page>) {
    with(|mailbox| {
        for packet in packets {
            push_answer(mailbox, packet);
        }
        for page in &pages {
            mailbox.heed(page);
        }
    });
    for page in pages {
        let packet = match page {
            Page::Message { resource, data } => ToClient::NuiMessage { resource, data },
            Page::Focus {
                resource,
                focus,
                cursor,
            } => ToClient::NuiFocus {
                resource,
                focus,
                cursor,
            },
            Page::Reply { id, status, body } => ToClient::NuiReply { id, status, body },
            Page::Callback { .. } | Page::CallbackEnd { .. } => continue,
            // The resource's DUIs go with its code.
            Page::Release { resource } => {
                crate::pages::dui::release(&resource);
                continue;
            }
            Page::DuiCreate {
                id,
                resource,
                page,
                picture,
            } => {
                crate::pages::dui::create(id, resource, page, picture);
                continue;
            }
            Page::DuiSurface { id, name, quad } => {
                crate::pages::dui::surface(id, name, quad);
                continue;
            }
            Page::DuiMessage { id, data } => {
                crate::pages::dui::message(id, data);
                continue;
            }
            Page::DuiDelete { id } => {
                crate::pages::dui::delete(id);
                continue;
            }
            page @ (Page::DuiPhone { .. }
            | Page::DuiPhoneApp { .. }
            | Page::DuiPhoneOpen { .. }
            | Page::DuiModelScreen { .. }
            | Page::DuiFocus { .. }) => {
                crate::pages::dui::model_screen::screen_page(page);
                continue;
            }
        };
        let _ = crate::pages::host::deliver(packet);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_edges_once_and_nothing_is_held_while_blocked() {
        let _turn = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        input(&[0x45 | (u32::from('e') << 8)], false);
        input(&[0x45, 0x10], false);
        let first = keys();
        assert_eq!(
            (first.held, first.pressed),
            (vec![0x10, 0x45], vec![0x10, 0x45])
        );
        assert!(keys().pressed.is_empty());
        input(&[0x45], true);
        let blocked = keys();
        assert!(blocked.held.is_empty());
        assert_eq!(blocked.released, [0x10, 0x45]);
    }

    #[test]
    fn a_page_call_goes_to_the_code_that_took_it_until_it_lets_go() {
        let _turn = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        reconnected();
        let call = |name: &str| ToServer::NuiCallback {
            resource: "hud".into(),
            name: name.into(),
            id: 1,
            body: serde_json::json!({}),
        };
        assert!(!take_callback(&call("close")));
        said(
            vec![],
            vec![Page::Callback {
                resource: "hud".into(),
                name: "close".into(),
            }],
        );
        assert!(take_callback(&call("close")));
        assert!(!take_callback(&call("other")));
        // The run that took `other` ends: only that name goes back to the server.
        let named = |name: &str| (String::from("hud"), String::from(name));
        let (resource, name) = named("other");
        said(vec![], vec![Page::Callback { resource, name }]);
        assert!(with(|mailbox| mailbox.local.contains(&named("other"))).unwrap());
        let (resource, name) = named("other");
        said(vec![], vec![Page::CallbackEnd { resource, name }]);
        assert!(!take_callback(&call("other")));
        let frame = frame();
        assert_eq!(frame.functions.len(), 1);
        assert!(frame.reset);
        said(
            vec![ToServer::Done {
                task: 3,
                results: vec![],
            }],
            vec![Page::Release {
                resource: "hud".into(),
            }],
        );
        assert!(!take_callback(&call("close")));
        assert_eq!(answers().len(), 1);
    }
}
