// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages drawn into the world (DUIs): a web view each, with a rendering context of the
//! page's own size and memory of its own that the game handed over ([`ToHost::View`]).
//!
//! Each view loads the frame holder with one frame, the page, so a view's page is a resource's
//! page like any other: the same bridge (with `Nui.dui` its number), its resource's address and
//! storage, its files read through the game, its callbacks, the sites it lists, the ping for a
//! page that hangs. A view waits for its resource's page (`ToHost::Page`, which says the page's
//! server, sites and `dui_pages`) when it comes first. Views are painted after the screen's
//! pages, in turn, each at most `fps` times a second, within a budget a turn, so a busy one
//! cannot hold up the screen.

use romevi_nui::{
    console,
    ipc::{FromHost, Press, ToHost},
    shm::Shared,
    web::{self, Pages},
};
use romevi_session::nui::UiIndex;
use servo::{JSValue, WebResourceLoad};
use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    rc::Rc,
    time::{Duration, Instant},
};

use super::*;

/// The most views the host keeps open at once, whatever the game asks (the game's own limit
/// is lower).
const MAX_VIEWS: usize = 16;
/// The most messages a view waiting for its resource's page keeps; the oldest go first.
const MAX_WAITING_MESSAGES: usize = 64;
/// The fewest and most pictures a second a view is painted.
const FPS: (u32, u32) = (1, 60);
/// The most pictures a second of a view that nobody can see ([`Shared::unseen`]): enough for the
/// one it shows first when it is seen again, until the next comes.
const FPS_UNSEEN: u32 = 2;
/// How long a closed view lives on after its page was told to stop its sound (the holder
/// takes a page away in 600 ms).
const CLOSE_GRACE: Duration = Duration::from_millis(700);
/// How long one turn of the main loop spends painting views, at most (the screen's pages are
/// painted first, apart from it). One view at least is painted in a turn when it is due.
pub(super) const PAINT_BUDGET: Duration = Duration::from_millis(12);

/// What a resource's page told the host: where its views' pages come from.
pub(super) struct Origin {
    /// Its server's name in the pages' addresses.
    pub(super) server: String,
    /// The sites its pages may reach.
    pub(super) sites: Vec<String>,
    /// The pages it may show in a view.
    pub(super) dui_pages: Vec<String>,
}

/// A view the game asked for: [`ToHost::View`], its memory mapped.
pub(super) struct Order {
    pub(super) view: u32,
    pub(super) resource: String,
    pub(super) page: String,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) transparent: bool,
    pub(super) fps: u32,
    pub(super) picture: Shared,
    /// Its page lies on its side in the picture.
    pub(super) turned: bool,
    /// Messages for its page that came while it waited for its resource's page.
    messages: Vec<String>,
}

impl Order {
    /// The order a [`ToHost::View`] word gives: its memory mapped by its handle's number.
    pub(super) fn of(message: ToHost) -> Result<Self, String> {
        let ToHost::View {
            view,
            resource,
            page,
            width,
            height,
            transparent,
            fps,
            frame,
            turned,
        } = message
        else {
            return Err("not a view".into());
        };
        let handle = usize::try_from(frame).map_err(|_| "not a handle".to_owned())?;
        let picture = Shared::from_handle(handle)
            .map_err(|error| format!("view {view}: its picture's memory: {error}"))?;
        let (limit_width, limit_height) = picture.limit();
        if width == 0 || height == 0 || width > limit_width || height > limit_height {
            return Err(format!(
                "view {view}: {width} x {height} pixels do not fit its memory ({limit_width} x \
                 {limit_height})"
            ));
        }
        Ok(Self {
            view,
            resource,
            page,
            width,
            height,
            transparent,
            fps: fps.clamp(FPS.0, FPS.1),
            picture,
            turned,
            messages: Vec::new(),
        })
    }
}

/// One page drawn into the world.
pub(super) struct View {
    pub(super) resource: String,
    pub(super) canvas: Canvas,
    pub(super) delegate: Rc<Delegate>,
    pub(super) pages: Rc<RefCell<Pages>>,
    /// What to tell its holder once it has loaded.
    scripts: VecDeque<String>,
    /// When its frames start: at most `fps` a second.
    frames: Rc<Frames>,
    fps: u32,
    stats: Option<Stats>,
    /// The player's hands on it, while it has them ([`Views::focus`]).
    hands: Hands,
}

impl View {
    /// Make view `order` of a page of `origin`'s resource; `stats`: say where its pictures' time
    /// goes.
    fn open(
        servo: &Servo,
        order: Order,
        origin: &Origin,
        stats: bool,
    ) -> Result<(u32, Self), String> {
        let number = order.view;
        if !origin.dui_pages.contains(&order.page) {
            return Err(format!(
                "view {number}: {} is not one of the `dui_pages` of {}",
                order.page, order.resource
            ));
        }
        let frames = Rc::new(Frames::new(order.fps));
        let context = drawing(order.width, order.height, &frames)
            .map_err(|error| format!("view {number}: no picture to draw into: {error}"))?;
        let pages = Rc::new(RefCell::new(Pages::for_view(number)));
        let (base, _) = pages
            .borrow_mut()
            .add(&order.resource, &origin.server, &origin.sites)
            .ok_or_else(|| format!("view {number}: {} cannot be shown", order.resource))?;
        let delegate = Rc::new(Delegate {
            pages: Rc::clone(&pages),
            everything: console::everything(),
            ..Delegate::default()
        });
        let root = web::ROOT_URL
            .parse()
            .map_err(|error| format!("the frame holder's address: {error}"))?;
        let webview = WebViewBuilder::new(servo, Rc::clone(&context))
            .delegate(delegate.clone())
            .clipboard_delegate(Rc::new(Clipboard::default()))
            .url(root)
            .build();
        webview.show();
        let quote = |value: &str| serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into());
        let url = format!("{base}{}", web::encode_path(&order.page));
        let mut scripts = VecDeque::from([format!(
            "__nui.add({}, {})",
            quote(&order.resource),
            quote(&url)
        )]);
        if !order.transparent {
            scripts.push_back("__nui.opaque()".to_owned());
        }
        if order.turned {
            scripts.push_back("__nui.turned()".to_owned());
        }
        scripts.extend(order.messages);
        let stats = stats.then(|| Stats {
            label: format!("view {number} ({} x {}): ", order.width, order.height),
            ..Stats::default()
        });
        let view = Self {
            resource: order.resource,
            canvas: Canvas::new(webview, context, order.picture),
            delegate,
            pages,
            scripts,
            frames,
            fps: order.fps,
            stats,
            hands: Hands::new(),
        };
        Ok((number, view))
    }

    /// Its page is given the keyboard (and with `cursor` the mouse), or gives them back.
    fn focus(&mut self, focus: bool, cursor: bool) {
        let name = serde_json::to_string(&self.resource).unwrap_or_else(|_| "\"\"".into());
        self.run(format!("__nui.focus({name}, {focus}, {cursor})"));
    }

    fn run(&mut self, script: String) {
        self.scripts.push_back(script);
        self.flush();
    }

    /// What waits for the holder, once it has loaded.
    fn flush(&mut self) {
        if !self.delegate.ready.get() {
            return;
        }
        while let Some(script) = self.scripts.pop_front() {
            let delegate = Rc::clone(&self.delegate);
            self.canvas
                .webview
                .evaluate_javascript(script, move |result| {
                    if let Err(error) = result {
                        delegate.note(format!("a view's holder refused a call: {error:?}"));
                    }
                });
        }
    }
}

/// The views open, those that wait for their resource's page, and those closing.
#[derive(Default)]
pub(super) struct Views {
    open: BTreeMap<u32, View>,
    /// Views whose resource's page the host was not given yet.
    waiting: BTreeMap<u32, Order>,
    /// Closed views, kept until their page has stopped its sound.
    closing: Vec<(Instant, View)>,
    /// Each resource whose page the host was given.
    origins: BTreeMap<String, Origin>,
    /// The view that has the player's hands, open or not yet, and whether with the mouse.
    focused: Option<(u32, bool)>,
    /// The view painting starts at next turn (in turn, by number).
    next: u32,
    /// Whether views say where their pictures' time goes (`ROMEVI_NUI_STATS=1`).
    stats: bool,
    /// What went wrong, for the game's log.
    notes: Vec<String>,
}

impl Views {
    /// No views yet; `stats`: say where each view's pictures' time goes.
    pub(super) fn new(stats: bool) -> Self {
        Self {
            stats,
            ..Self::default()
        }
    }

    /// The game asked for a view: opened now, or once its resource's page comes. The same number
    /// again replaces it.
    pub(super) fn order(&mut self, servo: &Servo, order: Order) {
        self.close(order.view);
        self.waiting.remove(&order.view);
        if self.open.len() + self.waiting.len() >= MAX_VIEWS {
            self.notes.push(format!(
                "view {}: the host keeps at most {MAX_VIEWS} views",
                order.view
            ));
            return;
        }
        let opened = match self.origins.get(&order.resource) {
            Some(origin) => View::open(servo, order, origin, self.stats),
            None => {
                self.waiting.insert(order.view, order);
                return;
            }
        };
        self.keep(opened);
    }

    /// Keep a view opened, or say why it could not be.
    fn keep(&mut self, opened: Result<(u32, View), String>) {
        match opened {
            Ok((number, mut view)) => {
                if let Some((_, cursor)) = self.focused.filter(|(view, _)| *view == number) {
                    view.focus(true, cursor);
                }
                self.open.insert(number, view);
            }
            Err(why) => self.notes.push(why),
        }
    }

    /// `resource`'s page came (or came again): its views' pages come from `origin`, and the views
    /// that waited for it open.
    pub(super) fn origin(&mut self, servo: &Servo, resource: &str, origin: Origin) {
        let ready: Vec<u32> = self
            .waiting
            .iter()
            .filter(|(_, order)| order.resource == resource)
            .map(|(view, _)| *view)
            .collect();
        for number in ready {
            if let Some(order) = self.waiting.remove(&number) {
                let opened = View::open(servo, order, &origin, self.stats);
                self.keep(opened);
            }
        }
        self.origins.insert(resource.to_owned(), origin);
    }

    /// The view goes: its page stops its sound, then the view is dropped.
    pub(super) fn close(&mut self, number: u32) {
        self.waiting.remove(&number);
        if let Some(mut view) = self.open.remove(&number) {
            let quote = serde_json::to_string(&view.resource).unwrap_or_else(|_| "\"\"".into());
            view.run(format!("__nui.remove({quote})"));
            self.closing.push((Instant::now() + CLOSE_GRACE, view));
        }
    }

    /// [`ToHost::ViewFocus`]: a view is given the player's hands, which leaves any other without
    /// them, or gives them back.
    pub(super) fn focus(&mut self, given: &ToHost) {
        let ToHost::ViewFocus {
            view: number,
            focus,
            cursor,
        } = *given
        else {
            return;
        };
        let before = self.focused.map(|(view, _)| view);
        if !focus && before != Some(number) {
            return;
        }
        if let Some(view) = before
            .filter(|before| !focus || *before != number)
            .and_then(|before| self.open.get_mut(&before))
        {
            view.focus(false, false);
        }
        self.focused = focus.then_some((number, cursor));
        if focus && let Some(view) = self.open.get_mut(&number) {
            view.focus(true, cursor);
        }
    }

    /// The mouse or a key for the view that has the player's hands. False when none has them. One
    /// that is not open yet misses it.
    pub(super) fn input(&mut self, input: &ToHost) -> bool {
        let Some((number, _)) = self.focused else {
            return false;
        };
        if let Some(view) = self.open.get_mut(&number) {
            view.hands.take(&view.canvas.webview, input);
        }
        true
    }

    /// `resource` stopped: its views go, and those waiting for it.
    pub(super) fn unload(&mut self, resource: &str) {
        self.origins.remove(resource);
        self.waiting.retain(|_, order| order.resource != resource);
        let numbers: Vec<u32> = self
            .open
            .iter()
            .filter(|(_, view)| view.resource == resource)
            .map(|(number, _)| *number)
            .collect();
        for number in numbers {
            self.close(number);
        }
    }

    /// A message to the page of view `number`, if it is `resource`'s: kept while the view waits
    /// for its resource's page.
    pub(super) fn message(&mut self, number: u32, resource: &str, data: &serde_json::Value) {
        let quote = serde_json::to_string(resource).unwrap_or_else(|_| "\"\"".into());
        let script = format!("__nui.message({quote}, {data})");
        if let Some(view) = self
            .open
            .get_mut(&number)
            .filter(|view| view.resource == resource)
        {
            view.run(script);
        } else if let Some(order) = self
            .waiting
            .get_mut(&number)
            .filter(|order| order.resource == resource)
        {
            if order.messages.len() >= MAX_WAITING_MESSAGES {
                order.messages.remove(0);
            }
            order.messages.push(script);
        }
    }

    /// A button of the phone, for the page of view `number`; one that is not open yet misses it.
    pub(super) fn press(&mut self, number: u32, press: Press) {
        if let Some(view) = self.open.get_mut(&number) {
            let quote = |value: serde_json::Result<String>| value.unwrap_or_else(|_| "\"\"".into());
            let name = quote(serde_json::to_string(&view.resource));
            let key = quote(serde_json::to_string(&press));
            view.run(format!("__nui.press({name}, {key})"));
        }
    }

    /// What waits for each view's holder, once it has loaded; closed views that had their time
    /// are dropped.
    pub(super) fn flush(&mut self) {
        for view in self.open.values_mut() {
            view.flush();
        }
        for (_, view) in &mut self.closing {
            view.flush();
        }
        let now = Instant::now();
        self.closing.retain(|(until, _)| *until > now);
    }

    /// The loads each open view's pages asked for since the last turn, with its pages.
    pub(super) fn loads(&self) -> Vec<(u32, Vec<WebResourceLoad>, Rc<RefCell<Pages>>)> {
        self.open
            .iter()
            .map(|(number, view)| {
                let loads = view.delegate.loads.borrow_mut().drain(..).collect();
                (*number, loads, Rc::clone(&view.pages))
            })
            .collect()
    }

    /// The pages of view `number`, while it is open.
    pub(super) fn pages(&self, number: u32) -> Option<Rc<RefCell<Pages>>> {
        self.open.get(&number).map(|view| Rc::clone(&view.pages))
    }

    /// Whether the page of an open view lists a site (the program then needs the network).
    pub(super) fn reach_the_web(&self) -> bool {
        self.open
            .values()
            .any(|view| view.pages.borrow().reach_the_web())
    }

    /// Once a second: the views whose page stopped answering, and each page asked again.
    pub(super) fn tick(&mut self) -> Vec<FromHost> {
        let mut hung = Vec::new();
        for (number, view) in &self.open {
            if view.delegate.hung.borrow_mut().drain(..).count() > 0 {
                hung.push(FromHost::Hung {
                    resource: view.resource.clone(),
                    view: Some(*number),
                });
            }
            if view.delegate.ready.get() {
                let delegate = Rc::clone(&view.delegate);
                view.canvas
                    .webview
                    .evaluate_javascript("__nui.tick()", move |result| {
                        if let Ok(JSValue::String(names)) = result {
                            delegate
                                .hung
                                .borrow_mut()
                                .extend(names.lines().map(str::to_owned));
                        }
                    });
            }
        }
        hung
    }

    /// Paint the views that have a new picture and are due, in turn from where the last turn
    /// stopped, until `budget` is spent.
    pub(super) fn publish(&mut self, budget: Duration) {
        let started = Instant::now();
        let numbers: Vec<u32> = self
            .open
            .range(self.next..)
            .chain(self.open.range(..self.next))
            .map(|(number, _)| *number)
            .collect();
        for number in numbers {
            if started.elapsed() >= budget {
                break;
            }
            let Some(view) = self.open.get_mut(&number) else {
                continue;
            };
            let now = Instant::now();
            if !view.delegate.dirty.get() || !view.frames.may(now) || !view.canvas.room() {
                continue;
            }
            view.delegate.dirty.set(false);
            view.canvas
                .publish(0, &view.delegate.log, view.stats.as_mut());
            view.frames.made(now);
            self.next = number.wrapping_add(1);
        }
    }

    /// The game presented a frame at `at`.
    pub(super) fn presented(&self, at: Instant) {
        for view in self.open.values() {
            view.frames.presented(at, view.canvas.room());
        }
    }

    /// Whether a view wants to hear of the frames the game presents.
    pub(super) fn keep_pace(&self, now: Instant) -> bool {
        self.open.values().fold(false, |wanted, view| {
            view.frames.limit(if view.canvas.picture.unseen() {
                view.fps.min(FPS_UNSEEN)
            } else {
                view.fps
            });
            if let Some(said) = view.frames.turn(now) {
                view.delegate.note(said);
            }
            wanted | view.frames.wanted(now)
        })
    }

    /// Hand over the views' pictures that have come from the graphics card. Whether others are on
    /// their way.
    pub(super) fn collect(&mut self) -> bool {
        self.open.values_mut().fold(false, |awaited, view| {
            if let Some(took) = view.canvas.collect(view.stats.as_mut()) {
                view.frames.handed(took);
            }
            awaited | view.canvas.awaits()
        })
    }

    /// Whether a view has a picture to make soon. One that nobody can see and that made its last a
    /// moment ago is not waited for turn by turn.
    pub(super) fn dirty(&self) -> bool {
        let now = Instant::now();
        self.open.values().any(|view| {
            view.delegate.dirty.get() && (!view.canvas.picture.unseen() || view.frames.may(now))
        })
    }

    /// What the views have to say for the game's log.
    pub(super) fn notes(&mut self) -> Vec<String> {
        let mut notes = std::mem::take(&mut self.notes);
        for view in self.open.values_mut() {
            notes.extend(view.delegate.log.take());
            if let Some(note) = view.stats.as_mut().and_then(Stats::note) {
                notes.push(note);
            }
        }
        notes
    }
}

impl Host {
    /// Show `resource`'s page (`index`, its version `version`, from `server`): over the screen
    /// when it has one, and as the origin of its views.
    pub(super) fn show_page(
        &mut self,
        resource: String,
        version: String,
        server: &str,
        index: &serde_json::Value,
    ) {
        if self.versions.get(&resource) == Some(&version) {
            return;
        }
        let index = serde_json::to_vec(index)
            .ok()
            .and_then(|bytes| UiIndex::parse(&bytes).ok());
        let Some(index) = index else {
            self.delegate
                .note(format!("{resource}: its page's file list is not valid"));
            return;
        };
        let added = self.pages.borrow_mut().add(&resource, server, &index.sites);
        let Some((base, _)) = added else {
            self.delegate.note(format!(
                "{resource}: its page cannot be shown under that name"
            ));
            return;
        };
        self.versions.insert(resource.clone(), version);
        let quote = |value: &str| serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into());
        // A resource with only pages drawn into the world shows nothing over the screen.
        if let Some(page) = &index.page {
            let url = format!("{base}{}", web::encode_path(page));
            self.run(format!("__nui.add({}, {})", quote(&resource), quote(&url)));
        }
        let origin = Origin {
            server: server.to_owned(),
            sites: index.sites,
            dui_pages: index.dui_pages,
        };
        self.views.origin(&self.servo, &resource, origin);
    }
}
