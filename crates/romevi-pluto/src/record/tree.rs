// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a recording keeps: the functions seen, and the tree of who called whom, with the calls
//! and the own time of each place in it. It is told of calls and returns by address and never
//! looks at the state itself.

use std::{
    collections::HashMap,
    hash::{BuildHasherDefault, Hasher},
    time::{Duration, Instant},
};

/// How large a recording may grow. Past a limit the time goes on being counted, at the nearest
/// place that is kept.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The most different functions.
    pub functions: usize,
    /// The most places in the tree.
    pub nodes: usize,
    /// How deep the calls are followed.
    pub depth: usize,
}

/// A function of the recorded scripts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Function {
    /// The name it was first called by; empty when the call had none.
    pub name: String,
    /// The chunk it was written in (`@bank/server.lua`), or `=[C]` for one of the server's own.
    pub source: String,
    /// The line it begins at: 0 for a whole file, -1 for one of the server's own.
    pub line: i32,
}

/// A function in one place of the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    /// The place that called it, always before it in the list; none for one the server started.
    pub parent: Option<u32>,
    /// Its place in [`Recorded::functions`].
    pub function: u32,
    pub calls: u64,
    /// How long it ran itself, without what it called.
    pub own: Duration,
}

/// A recording that ended.
#[derive(Clone, Debug, Default)]
pub struct Recorded {
    pub functions: Vec<Function>,
    pub nodes: Vec<Node>,
    /// A limit was reached: some calls are counted at their caller.
    pub cut: bool,
}

/// A call or a return, by the addresses of what takes part in it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    pub(super) thread: usize,
    /// The call.
    pub(super) frame: usize,
    /// The call below it, none at the bottom of the thread.
    pub(super) caller: Option<usize>,
}

/// A function, by its address and the line it begins at: an address may be used again once
/// its function is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Key {
    pub(super) address: usize,
    pub(super) line: i32,
}

/// The state's own calls, for a stack the tree has not followed from its start.
pub(super) trait Calls {
    /// The calls of the thread from the bottom up to and with `frame`, each with its function: of a
    /// deeper stack the `most` at the bottom.
    fn up_to(&mut self, frame: usize, most: usize) -> Vec<(usize, Key)>;
    /// The function that runs in `frame`.
    fn describe(&mut self, frame: usize) -> Function;
}

/// The calls of one thread that are under way: each with its place in the tree.
struct Stack {
    thread: usize,
    /// The place that resumed the thread, or the root.
    base: u32,
    frames: Vec<(usize, u32)>,
}

impl Stack {
    fn top(&self) -> u32 {
        self.frames.last().map_or(self.base, |(_, node)| *node)
    }
}

/// The place everything the server starts hangs from. It is no function and is left out at the end.
const ROOT: u32 = 0;
/// The most calls of a function without a name that are looked at for one.
const NAME_LOOKS: u32 = 64;
/// The most coroutines whose stacks are remembered within one run of a thread.
const COROUTINES: usize = 256;

/// A recording under way.
pub(super) struct Tree {
    limits: Limits,
    functions: Vec<Function>,
    keys: HashMap<Key, u32, Addresses>,
    /// The functions by what they are: a closure made anew each time is one function.
    known: HashMap<Function, u32>,
    /// How often a function without a name was asked for one.
    asked: HashMap<u32, u32, Addresses>,
    nodes: Vec<Node>,
    children: HashMap<(u32, u32), u32, Addresses>,
    /// The threads running now, the innermost last. The others wait for it.
    running: Vec<Stack>,
    /// Coroutines that waited within this run.
    aside: Vec<Stack>,
    /// Until when the time is counted.
    counted: Instant,
    cut: bool,
}

impl Tree {
    pub(super) fn new(limits: Limits) -> Self {
        Self {
            limits,
            functions: Vec::new(),
            keys: HashMap::default(),
            known: HashMap::new(),
            asked: HashMap::default(),
            nodes: vec![Node {
                parent: None,
                function: 0,
                calls: 0,
                own: Duration::ZERO,
            }],
            children: HashMap::default(),
            running: Vec::new(),
            aside: Vec::new(),
            counted: Instant::now(),
            cut: false,
        }
    }

    /// The server resumes `thread`, whose innermost call is `frame` (none in a new thread).
    pub(super) fn enter(&mut self, thread: usize, frame: Option<usize>, calls: &mut impl Calls) {
        self.count(Instant::now());
        // Within another run, it hangs from the function that led to it.
        let base = self.running.last().map_or(ROOT, Stack::top);
        self.push(thread, base);
        if let Some(frame) = frame {
            self.follow(frame, calls);
        }
        self.counted = Instant::now();
    }

    /// That run of a thread ended: waiting, done or failed. `depth` is how many were running
    /// before it.
    pub(super) fn leave(&mut self, depth: usize) {
        self.count(Instant::now());
        self.running.truncate(depth);
        if depth == 0 {
            self.aside.clear();
        }
        self.counted = Instant::now();
    }

    /// How many threads are running, one within the other.
    pub(super) fn depth(&self) -> usize {
        self.running.len()
    }

    /// `function` is called at `place`.
    pub(super) fn called(&mut self, place: Place, function: Key, calls: &mut impl Calls) {
        self.count(Instant::now());
        self.switch(place.thread);
        self.back_to(place.caller, calls);
        self.step(place.frame, function, true, calls);
        self.counted = Instant::now();
    }

    /// The call at `place` returns.
    pub(super) fn returned(&mut self, place: Place) {
        self.count(Instant::now());
        self.switch(place.thread);
        if let Some(stack) = self.running.last_mut()
            && let Some(at) = position(&stack.frames, place.frame)
        {
            stack.frames.truncate(at);
        }
        self.counted = Instant::now();
    }

    /// What was recorded, without the root.
    pub(super) fn finished(self) -> Recorded {
        let nodes = self.nodes.iter().skip(1).map(|node| Node {
            parent: node.parent.and_then(|parent| parent.checked_sub(1)),
            ..*node
        });
        Recorded {
            nodes: nodes.collect(),
            functions: self.functions,
            cut: self.cut,
        }
    }

    /// The time since the last word belongs to the function that ran.
    fn count(&mut self, now: Instant) {
        if let Some(stack) = self.running.last() {
            let node = &mut self.nodes[stack.top() as usize];
            node.own += now.saturating_duration_since(self.counted);
        }
        self.counted = now;
    }

    fn push(&mut self, thread: usize, base: u32) {
        self.running.push(Stack {
            thread,
            base,
            frames: Vec::new(),
        });
    }

    /// `thread` is the one that runs. A coroutine the scripts resume hangs from the function that
    /// resumed it; the server hears of it only by its calls, and of its end by the resumer's.
    fn switch(&mut self, thread: usize) {
        if self.running.last().is_some_and(|top| top.thread == thread) {
            return;
        }
        if let Some(at) = self
            .running
            .iter()
            .rposition(|stack| stack.thread == thread)
        {
            let waiting = self.running.split_off(at + 1);
            self.aside.extend(waiting);
            // The oldest go: one of those that runs again is followed anew.
            let extra = self.aside.len().saturating_sub(COROUTINES);
            self.aside.drain(..extra);
            return;
        }
        let base = self.running.last().map_or(ROOT, Stack::top);
        match self.aside.iter().rposition(|stack| stack.thread == thread) {
            Some(at) => {
                let mut stack = self.aside.remove(at);
                stack.base = base;
                self.running.push(stack);
            }
            None => self.push(thread, base),
        }
    }

    /// The calls above `caller` are over: they returned, failed, or make place for a tail call.
    fn back_to(&mut self, caller: Option<usize>, calls: &mut impl Calls) {
        let Some(stack) = self.running.last_mut() else {
            return;
        };
        let Some(caller) = caller else {
            stack.frames.clear();
            return;
        };
        match position(&stack.frames, caller) {
            Some(at) => stack.frames.truncate(at + 1),
            // Deeper than what is followed.
            None if stack.frames.len() >= self.limits.depth => {}
            None => {
                stack.frames.clear();
                self.follow(caller, calls);
            }
        }
    }

    /// Takes over the calls of the running thread up to `frame`, which began before the tree
    /// heard of the thread: none is counted as a call.
    fn follow(&mut self, frame: usize, calls: &mut impl Calls) {
        // One more than is followed: the recording then knows that it is cut.
        for (frame, function) in calls.up_to(frame, self.limits.depth + 1) {
            self.step(frame, function, false, calls);
        }
    }

    /// One call more on the running thread.
    fn step(&mut self, frame: usize, function: Key, counted: bool, calls: &mut impl Calls) {
        let Some(stack) = self.running.last() else {
            return;
        };
        if stack.frames.len() >= self.limits.depth {
            self.cut = true;
            return;
        }
        let parent = stack.top();
        let node = self
            .function(frame, function, calls)
            .and_then(|function| self.node(parent, function));
        if counted && let Some(node) = node {
            self.nodes[node as usize].calls += 1;
        }
        // Past a limit the frame still counts, at its caller's place.
        self.cut |= node.is_none();
        if let Some(stack) = self.running.last_mut() {
            stack.frames.push((frame, node.unwrap_or(parent)));
        }
    }

    fn function(&mut self, frame: usize, key: Key, calls: &mut impl Calls) -> Option<u32> {
        if let Some(function) = self.keys.get(&key).copied() {
            self.name(function, frame, calls);
            return Some(function);
        }
        let described = calls.describe(frame);
        let function = match self.known.get(&described) {
            Some(function) => *function,
            None if self.functions.len() >= self.limits.functions => return None,
            None => {
                let new = u32::try_from(self.functions.len()).ok()?;
                self.functions.push(described.clone());
                self.known.insert(described, new);
                new
            }
        };
        // Closures made again and again have ever new addresses: these are looked up each time.
        if self.keys.len() < self.limits.functions {
            self.keys.insert(key, function);
        }
        Some(function)
    }

    /// A function first called without a name (by `pcall`, from a table) takes the first name that a
    /// later call gives it.
    fn name(&mut self, function: u32, frame: usize, calls: &mut impl Calls) {
        let at = function as usize;
        if !self.functions[at].name.is_empty() {
            return;
        }
        let asked = self.asked.entry(function).or_default();
        if *asked >= NAME_LOOKS {
            return;
        }
        *asked += 1;
        self.functions[at].name = calls.describe(frame).name;
    }

    fn node(&mut self, parent: u32, function: u32) -> Option<u32> {
        if let Some(node) = self.children.get(&(parent, function)) {
            return Some(*node);
        }
        if self.nodes.len() > self.limits.nodes {
            return None;
        }
        let new = u32::try_from(self.nodes.len()).ok()?;
        self.nodes.push(Node {
            parent: Some(parent),
            function,
            calls: 0,
            own: Duration::ZERO,
        });
        self.children.insert((parent, function), new);
        Some(new)
    }
}

/// Where `frame` is among `frames`, looked for from the innermost: nearly always the first look.
fn position(frames: &[(usize, u32)], frame: usize) -> Option<usize> {
    frames.iter().rposition(|(known, _)| *known == frame)
}

type Addresses = BuildHasherDefault<AddressHasher>;

/// A quick hash for addresses and small numbers, which nobody outside chooses.
#[derive(Default)]
struct AddressHasher(u64);

/// An odd number with its bits spread evenly (2^64 divided by the golden ratio).
const SPREAD: u64 = 0x9E37_79B9_7F4A_7C15;

impl Hasher for AddressHasher {
    fn finish(&self) -> u64 {
        // The table takes its place from the low bits and its tag from the high ones.
        self.0 ^ (self.0 >> u32::BITS)
    }
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_u64(u64::from(*byte));
        }
    }
    fn write_u32(&mut self, value: u32) {
        self.write_u64(u64::from(value));
    }
    fn write_i32(&mut self, value: i32) {
        self.write_u32(value.cast_unsigned());
    }
    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(SPREAD);
    }
}
