// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Lua's string patterns (`string.find`, `match`, `gmatch`, `gsub`) for code a server runs in a
//! player's game, and Pluto's `rfind` in every sandbox, with every step of the matcher counted
//! against the thread's instruction budget.
//!
//! Lua's own matcher runs inside one C call: a pattern that backtracks (`a*a*a*b` against a
//! long text) can take minutes there, and the instruction limit never sees it. This is the
//! same matcher, the matcher of Lua as Pluto 0.14.0 has it (its `lstrlib.cpp` differs from Lua
//! 5.4.8's `lstrlib.c` there in casts only), ported as it is, with a meter: every
//! [`STEPS_PER_INSTRUCTION`] steps cost one instruction of the budget the thread runs on. A
//! match that would run longer than the thread may stops the thread the way the instruction
//! limit does; any other pattern runs, whatever it looks like.
use memchr::memmem;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

mod strings;

pub(crate) use strings::{install, install_rfind};

/// Matcher steps that cost one Lua instruction. A step (one character compared, one
/// backtrack) takes about as long as an instruction: 4 to 6 ns against 4.8 ns on the machine
/// `tests::a_step_costs_about_an_instruction` measured on.
pub const STEPS_PER_INSTRUCTION: usize = 1;
/// Steps counted before the budget is charged.
const CHUNK: usize = 1024;
const MAXCCALLS: usize = 200;
/// Pluto's number; Lua's is 32.
const MAXCAPTURES: usize = 64;
const CAP_UNFINISHED: isize = -1;
const CAP_POSITION: isize = -2;
const ESC: u8 = b'%';
const SPECIALS: &[u8] = b"^$*+?.([%-";

/// What a thread may still spend: the sandbox's instruction budget.
pub(crate) struct Meter {
    budget: Arc<AtomicUsize>,
    steps: usize,
}

impl Meter {
    pub(crate) fn new(budget: Arc<AtomicUsize>) -> Self {
        Self { budget, steps: 0 }
    }

    fn step(&mut self) -> Result<(), String> {
        self.charge(1)
    }

    /// `bytes` of a plain search gone through.
    pub(crate) fn searched(&mut self, bytes: usize) -> Result<(), String> {
        self.spend((1 + bytes / BYTES_PER_STEP) / STEPS_PER_INSTRUCTION)
    }

    /// `instructions` at once, off the budget now.
    pub(crate) fn spend(&mut self, instructions: usize) -> Result<(), String> {
        let left = |left: usize| left.checked_sub(instructions);
        match self
            .budget
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, left)
        {
            Ok(_) => Ok(()),
            Err(_) => {
                self.budget.store(0, Ordering::Relaxed);
                Err("resource instruction limit".into())
            }
        }
    }

    /// `count` steps more; past the budget the thread is out of instructions.
    pub(crate) fn charge(&mut self, count: usize) -> Result<(), String> {
        self.steps += count;
        while self.steps >= CHUNK {
            self.steps -= CHUNK;
            let cost = CHUNK / STEPS_PER_INSTRUCTION;
            if self
                .budget
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                    n.checked_sub(cost)
                })
                .is_err()
            {
                // Spent: the instruction hook stops the thread at its next check, even if the
                // script catches this error.
                self.budget.store(0, Ordering::Relaxed);
                return Err("resource instruction limit".into());
            }
        }
        Ok(())
    }
}

/// Bytes of a plain search that cost one step: it reads many at a time.
const BYTES_PER_STEP: usize = 64;

/// Where `needle` first is in `haystack`, in time linear in the two lengths however alike they
/// are (Two-Way, in `memchr`), the bytes it went through charged to `meter`.
pub(crate) fn search(
    meter: &mut Meter,
    haystack: &[u8],
    needle: &[u8],
) -> Result<Option<usize>, String> {
    let found = memmem::find(haystack, needle);
    meter.searched(found.unwrap_or(haystack.len()) + needle.len())?;
    Ok(found)
}

/// Where `needle` last is in `haystack`, as [`search`].
fn search_last(meter: &mut Meter, haystack: &[u8], needle: &[u8]) -> Result<Option<usize>, String> {
    let found = memmem::rfind(haystack, needle);
    meter.searched(haystack.len() - found.unwrap_or(0) + needle.len())?;
    Ok(found)
}

/// What a capture holds once the match is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Capture {
    /// `start`, `length` in the subject.
    Text(usize, usize),
    /// `()`: a position, counted from 1.
    Position(usize),
}

struct State<'a> {
    src: &'a [u8],
    pat: &'a [u8],
    depth: usize,
    level: usize,
    capture: [(usize, isize); MAXCAPTURES],
    meter: &'a mut Meter,
}

type Step<T> = Result<T, String>;

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// `%a` and the other classes, in the C locale as Lua has them.
fn match_class(c: u8, class: u8) -> bool {
    let result = match class.to_ascii_lowercase() {
        b'a' => c.is_ascii_alphabetic(),
        b'c' => c.is_ascii_control(),
        b'd' => c.is_ascii_digit(),
        b'g' => c.is_ascii_graphic(),
        b'l' => c.is_ascii_lowercase(),
        b'p' => c.is_ascii_punctuation(),
        b's' => is_space(c),
        b'u' => c.is_ascii_uppercase(),
        b'w' => c.is_ascii_alphanumeric(),
        b'x' => c.is_ascii_hexdigit(),
        b'z' => c == 0,
        _ => return class == c,
    };
    if class.is_ascii_lowercase() {
        result
    } else {
        !result
    }
}

impl<'a> State<'a> {
    fn new(src: &'a [u8], pat: &'a [u8], meter: &'a mut Meter) -> Self {
        Self {
            src,
            pat,
            depth: MAXCCALLS,
            level: 0,
            capture: [(0, 0); MAXCAPTURES],
            meter,
        }
    }

    /// The pattern's byte at `i`; past its end, the terminating zero C sees.
    fn p(&self, i: usize) -> u8 {
        self.pat.get(i).copied().unwrap_or(0)
    }

    /// The subject's byte at `i`, the same way.
    fn s(&self, i: usize) -> u8 {
        self.src.get(i).copied().unwrap_or(0)
    }

    fn check_capture(&self, l: u8) -> Step<usize> {
        let l = i32::from(l) - i32::from(b'1');
        match usize::try_from(l) {
            Ok(l) if l < self.level && self.capture[l].1 != CAP_UNFINISHED => Ok(l),
            _ => Err(format!("invalid capture index %{}", l + 1)),
        }
    }

    fn capture_to_close(&self) -> Step<usize> {
        (0..self.level)
            .rev()
            .find(|level| self.capture[*level].1 == CAP_UNFINISHED)
            .ok_or_else(|| "invalid pattern capture".to_owned())
    }

    fn classend(&mut self, p: usize) -> Step<usize> {
        let first = self.p(p);
        let mut p = p + 1;
        match first {
            ESC => {
                if p >= self.pat.len() {
                    return Err("malformed pattern (ends with '%')".into());
                }
                Ok(p + 1)
            }
            b'[' => {
                if self.p(p) == b'^' {
                    p += 1;
                }
                loop {
                    self.meter.step()?;
                    if p >= self.pat.len() {
                        return Err("malformed pattern (missing ']')".into());
                    }
                    let c = self.pat[p];
                    p += 1;
                    if c == ESC && p < self.pat.len() {
                        p += 1;
                    }
                    if self.p(p) == b']' {
                        break;
                    }
                }
                Ok(p + 1)
            }
            _ => Ok(p),
        }
    }

    fn matchbracketclass(&mut self, c: u8, p: usize, ec: usize) -> Step<bool> {
        let mut sig = true;
        let mut p = p;
        if self.p(p + 1) == b'^' {
            sig = false;
            p += 1;
        }
        loop {
            p += 1;
            if p >= ec {
                break;
            }
            self.meter.step()?;
            if self.p(p) == ESC {
                p += 1;
                if match_class(c, self.p(p)) {
                    return Ok(sig);
                }
            } else if self.p(p + 1) == b'-' && p + 2 < ec {
                p += 2;
                if self.p(p - 2) <= c && c <= self.p(p) {
                    return Ok(sig);
                }
            } else if self.p(p) == c {
                return Ok(sig);
            }
        }
        Ok(!sig)
    }

    fn singlematch(&mut self, s: usize, p: usize, ep: usize) -> Step<bool> {
        self.meter.step()?;
        if s >= self.src.len() {
            return Ok(false);
        }
        let c = self.src[s];
        Ok(match self.p(p) {
            b'.' => true,
            ESC => match_class(c, self.p(p + 1)),
            b'[' => self.matchbracketclass(c, p, ep - 1)?,
            other => other == c,
        })
    }

    fn matchbalance(&mut self, s: usize, p: usize) -> Step<Option<usize>> {
        if p + 1 >= self.pat.len() {
            return Err("malformed pattern (missing arguments to '%b')".into());
        }
        if self.s(s) != self.p(p) {
            return Ok(None);
        }
        let (open, close) = (self.p(p), self.p(p + 1));
        let mut count = 1;
        let mut s = s;
        loop {
            s += 1;
            if s >= self.src.len() {
                return Ok(None);
            }
            self.meter.step()?;
            if self.src[s] == close {
                count -= 1;
                if count == 0 {
                    return Ok(Some(s + 1));
                }
            } else if self.src[s] == open {
                count += 1;
            }
        }
    }

    fn max_expand(&mut self, s: usize, p: usize, ep: usize) -> Step<Option<usize>> {
        let mut i = 0;
        while self.singlematch(s + i, p, ep)? {
            i += 1;
        }
        loop {
            if let Some(end) = self.do_match(s + i, ep + 1)? {
                return Ok(Some(end));
            }
            if i == 0 {
                return Ok(None);
            }
            i -= 1;
        }
    }

    fn min_expand(&mut self, s: usize, p: usize, ep: usize) -> Step<Option<usize>> {
        let mut s = s;
        loop {
            if let Some(end) = self.do_match(s, ep + 1)? {
                return Ok(Some(end));
            } else if self.singlematch(s, p, ep)? {
                s += 1;
            } else {
                return Ok(None);
            }
        }
    }

    fn start_capture(&mut self, s: usize, p: usize, what: isize) -> Step<Option<usize>> {
        if self.level >= MAXCAPTURES {
            return Err("too many captures".into());
        }
        self.capture[self.level] = (s, what);
        self.level += 1;
        let result = self.do_match(s, p)?;
        if result.is_none() {
            self.level -= 1;
        }
        Ok(result)
    }

    fn end_capture(&mut self, s: usize, p: usize) -> Step<Option<usize>> {
        let l = self.capture_to_close()?;
        self.capture[l].1 = (s - self.capture[l].0) as isize;
        let result = self.do_match(s, p)?;
        if result.is_none() {
            self.capture[l].1 = CAP_UNFINISHED;
        }
        Ok(result)
    }

    fn match_capture(&mut self, s: usize, l: u8) -> Step<Option<usize>> {
        let l = self.check_capture(l)?;
        let (init, len) = (self.capture[l].0, self.capture[l].1 as usize);
        self.meter.charge(len)?;
        if self.src.len() - s >= len && self.src[init..init + len] == self.src[s..s + len] {
            Ok(Some(s + len))
        } else {
            Ok(None)
        }
    }

    fn do_match(&mut self, s: usize, p: usize) -> Step<Option<usize>> {
        if self.depth == 0 {
            return Err("pattern too complex".into());
        }
        self.depth -= 1;
        let (mut s, mut p) = (s, p);
        let result = loop {
            self.meter.step()?;
            if p == self.pat.len() {
                break Some(s);
            }
            match self.pat[p] {
                b'(' => {
                    break if self.p(p + 1) == b')' {
                        self.start_capture(s, p + 2, CAP_POSITION)?
                    } else {
                        self.start_capture(s, p + 1, CAP_UNFINISHED)?
                    };
                }
                b')' => break self.end_capture(s, p + 1)?,
                b'$' if p + 1 == self.pat.len() => break (s == self.src.len()).then_some(s),
                ESC if self.p(p + 1) == b'b' => match self.matchbalance(s, p + 2)? {
                    Some(end) => {
                        s = end;
                        p += 4;
                    }
                    None => break None,
                },
                ESC if self.p(p + 1) == b'f' => {
                    p += 2;
                    if self.p(p) != b'[' {
                        return Err("missing '[' after '%f' in pattern".into());
                    }
                    let ep = self.classend(p)?;
                    let previous = if s == 0 { 0 } else { self.src[s - 1] };
                    let current = self.s(s);
                    if !self.matchbracketclass(previous, p, ep - 1)?
                        && self.matchbracketclass(current, p, ep - 1)?
                    {
                        p = ep;
                    } else {
                        break None;
                    }
                }
                ESC if self.p(p + 1).is_ascii_digit() => {
                    match self.match_capture(s, self.p(p + 1))? {
                        Some(end) => {
                            s = end;
                            p += 2;
                        }
                        None => break None,
                    }
                }
                _ => {
                    let ep = self.classend(p)?;
                    if !self.singlematch(s, p, ep)? {
                        if matches!(self.p(ep), b'*' | b'?' | b'-') {
                            p = ep + 1;
                        } else {
                            break None;
                        }
                    } else {
                        match self.p(ep) {
                            b'?' => match self.do_match(s + 1, ep + 1)? {
                                Some(end) => break Some(end),
                                None => p = ep + 1,
                            },
                            b'+' => break self.max_expand(s + 1, p, ep)?,
                            b'*' => break self.max_expand(s, p, ep)?,
                            b'-' => break self.min_expand(s, p, ep)?,
                            _ => {
                                s += 1;
                                p = ep;
                            }
                        }
                    }
                }
            }
        };
        self.depth += 1;
        Ok(result)
    }

    /// Capture `i`, or the whole match `s..e` when the pattern has none.
    fn one(&self, i: usize, s: usize, e: usize) -> Step<Capture> {
        if i >= self.level {
            if i != 0 {
                return Err(format!("invalid capture index %{}", i + 1));
            }
            return Ok(Capture::Text(s, e - s));
        }
        let (init, len) = self.capture[i];
        match len {
            CAP_UNFINISHED => Err("unfinished capture".into()),
            CAP_POSITION => Ok(Capture::Position(init + 1)),
            len => Ok(Capture::Text(init, len as usize)),
        }
    }

    /// What a match gives back: its captures, or the whole match `s..e` (`None`: only the
    /// captures, as `find` has it).
    fn captures(&self, whole: Option<(usize, usize)>) -> Step<Vec<Capture>> {
        let count = if self.level == 0 && whole.is_some() {
            1
        } else {
            self.level
        };
        let (s, e) = whole.unwrap_or((0, 0));
        (0..count).map(|i| self.one(i, s, e)).collect()
    }

    fn reset(&mut self) {
        self.level = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::{INSTRUCTIONS, Sandbox};
    use mlua::MultiValue;

    /// Lua's own string functions and these give the same answers.
    #[test]
    fn the_same_answers_as_lua_s_own_matcher() {
        let ours = Sandbox::for_game(Arc::new(AtomicUsize::new(INSTRUCTIONS)), false).unwrap();
        let theirs = Sandbox::new().unwrap();
        // Every case is run by both, each result turned into one line of text.
        let cases = r#"
            local cases = {
                { 'find', 'hello world', 'o w' }, { 'find', 'hello world', 'l+' },
                { 'find', 'hello', 'l', 1, true }, { 'find', 'a.b', '.', 1, true },
                { 'find', 'hello', '' }, { 'find', 'hello', '', 10 }, { 'find', 'hello', 'lo', -2 },
                { 'find', 'hello', '^h' }, { 'find', 'hello', '^e' }, { 'find', 'hello', 'o$' },
                { 'find', 'a$b', '$b' }, { 'find', '  key = value ', '(%w+)%s*=%s*(%w+)' },
                { 'find', 'THE (quick) fox', '%((%a+)%)' }, { 'find', 'x = [[y]]', '%b[]' },
                { 'find', 'THE quick', '%f[%a]%a+' }, { 'find', 'hello', '()ll()' },
                { 'find', 'aaa', 'a-b' }, { 'find', 'aaab', 'a-b' }, { 'find', 'ab', 'a?b' },
                { 'find', 'b', 'a?b' }, { 'find', 'abcabc', '(abc)%1' }, { 'find', '[]]', '[]]' },
                { 'find', 'a-b', '[%-]' }, { 'find', 'x5', '[^%a]' }, { 'find', 'Q', '[a-z]' },
                { 'find', '\0a\0', '%z' }, { 'find', 'abc', '[b-]' }, { 'find', 'tab\there', '%s' },
                { 'find', 'v\11t', '%s' }, { 'find', 'caf\195\169', '%a+' }, { 'find', '12', 12 },
                { 'match', 'hello world', '(h)(.-)(o)' }, { 'match', 'key=value', '(%w+)=(%w+)' },
                { 'match', '  trim  ', '^%s*(.-)%s*$' }, { 'match', '2024-01-05', '(%d+)-(%d+)-(%d+)' },
                { 'match', 'abc', '()b()' }, { 'match', 'abc', 'x' }, { 'match', 'abc', '.-' },
                { 'match', 'f(a(b)c)d', '%b()' }, { 'match', 'hello', '.', -1 },
                { 'match', 'one two', '%f[%w]%w+', 2 }, { 'match', 'AbC', '%u%l%u' },
                { 'match', 'x', '[%]]' }, { 'match', 'x]', '[%]]' }, { 'match', '3.5e2', '^[+-]?%d+%.?%d*[eE]?%d*$' },
            }
            local out = {}
            for i, case in ipairs(cases) do
                local fn = string[case[1]]
                local results = table.pack(pcall(fn, table.unpack(case, 2)))
                for j = 1, results.n do results[j] = tostring(results[j]) end
                out[i] = table.concat(results, ',', 1, results.n)
            end
            local function each(s, p, init)
                local list = {}
                for a, b in string.gmatch(s, p, init) do list[#list + 1] = tostring(a) .. ':' .. tostring(b) end
                return table.concat(list, ' ')
            end
            out[#out + 1] = each('one two  three', '%a+')
            out[#out + 1] = each('k1=v1, k2=v2', '(%w+)=(%w+)')
            out[#out + 1] = each('abc', '')
            out[#out + 1] = each('abc', '()')
            out[#out + 1] = each('hello world', 'o', 6)
            out[#out + 1] = each('aaa', 'a*')
            local gsubs = {
                { 'hello world', 'o', '0' }, { 'hello world', '(%w+)', '<%1>' },
                { 'hello', '', '-' }, { 'abc', '%w', '%0%0' }, { 'abc', '%w', '%%' },
                { 'hello world', '%w+', { hello = 'HI', world = false } },
                { 'a b c', '%a', function(c) if c == 'b' then return nil end return c:upper() end },
                { 'hello', 'l', 'L', 1 }, { 'hello', '^h', 'H' }, { 'abc', '()', '%1' },
                { 'abc', 'b*', '-' }, { '1 2 3', '%d', function(d) return d * 2 end },
                { 'x', 'x', 5 },
            }
            for _, case in ipairs(gsubs) do
                local results = table.pack(pcall(string.gsub, table.unpack(case)))
                for j = 1, results.n do results[j] = tostring(results[j]) end
                out[#out + 1] = table.concat(results, ',', 1, results.n)
            end
            local errors = {
                { 'find', 'a', '%' }, { 'find', 'a', '[a' }, { 'find', 'a', '(a' },
                { 'find', 'a', 'a)' }, { 'find', 'a', '%1' }, { 'find', 'a', '%f' },
                { 'find', 'a', '%b' }, { 'gsub', 'a', 'a', '%2' }, { 'gsub', 'a', 'a', '%x' },
                { 'gsub', 'a', 'a', true }, { 'gsub', 'a', 'a', function() return {} end },
                { 'find', 'a', ('('):rep(40) },
            }
            for _, case in ipairs(errors) do
                local ok, why = pcall(string[case[1]], table.unpack(case, 2))
                -- Lua's messages, give or take how an error from Rust is written.
                why = tostring(why):match('[^\n]*'):gsub('^runtime error: ', '')
                    :gsub("^bad argument #%d to '[%a.]+' %((.*)%)$", '%1')
                out[#out + 1] = tostring(ok) .. ',' .. why
            end
            return table.concat(out, '\n')
        "#;
        let run = |sandbox: &Sandbox| -> String {
            let function = sandbox.lua.load(cases).into_function().unwrap();
            let thread = sandbox.lua.create_thread(function).unwrap();
            sandbox
                .resume(&thread, MultiValue::new())
                .unwrap()
                .into_iter()
                .next()
                .and_then(|v| v.as_string().map(|s| s.to_string_lossy()))
                .unwrap()
        };
        let (ours, theirs) = (run(&ours), run(&theirs));
        for (line, (a, b)) in ours.lines().zip(theirs.lines()).enumerate() {
            assert_eq!(a, b, "case {}", line + 1);
        }
        assert_eq!(ours.lines().count(), theirs.lines().count());
    }

    #[test]
    fn a_pattern_that_would_stall_the_game_stops_the_thread_and_harmless_ones_run() {
        let budget = Arc::new(AtomicUsize::new(INSTRUCTIONS));
        let sandbox = Sandbox::for_game(Arc::clone(&budget), false).unwrap();
        let run = |code: &str| {
            let function = sandbox.lua.load(code).into_function().unwrap();
            let thread = sandbox.lua.create_thread(function).unwrap();
            sandbox.resume(&thread, MultiValue::new())
        };
        // What the old estimate refused: many repetitions, quick all the same.
        run(r#"
            local text = ('word '):rep(400)
            assert(text:match('^%s*(.-)%s*$') == text:sub(1, -2))
            assert(select(2, text:gsub('(%w+)%s*', '%1')) == 400)
            assert(('a'):rep(20):find('a*a*a*b') == nil)
        "#)
        .unwrap();
        // Catastrophic backtracking: stopped, though the script catches the error.
        let started = std::time::Instant::now();
        let error = run(r#"
            local ok, why = pcall(string.find, ('a'):rep(20000), 'a*a*a*b')
            assert(not ok and tostring(why):find('instruction limit', 1, true))
            while true do end
        "#)
        .unwrap_err();
        assert!(error.to_string().contains("instruction limit"), "{error}");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
    }

    /// One budget unit (a Lua instruction) is worth `STEPS_PER_INSTRUCTION` matcher steps
    /// within a factor of a few. Run with `--release -- --ignored --nocapture` to see it.
    #[test]
    #[ignore]
    fn a_step_costs_about_an_instruction() {
        let budget = Arc::new(AtomicUsize::new(usize::MAX));
        let sandbox = Sandbox::for_game(Arc::clone(&budget), false).unwrap();
        // 1e7 instructions: LOADI, then FORLOOP and ADD five million times.
        let function = sandbox
            .lua
            .load("local x = 0 for i = 1, 5000000 do x = x + i end")
            .into_function()
            .unwrap();
        let started = std::time::Instant::now();
        function.call::<()>(()).unwrap();
        let instruction = started.elapsed().as_secs_f64() / 1e7;
        // A long backtrack once, then two patterns over many matches, as gmatch goes.
        for (text, pattern, once) in [
            (b"a".repeat(2_000_000), &b"a*b"[..], true),
            (b"key=value; ".repeat(200_000), &b"(%w+)=(%w+)"[..], false),
            (b" some words ".repeat(200_000), &b"%s*(%a+)"[..], false),
        ] {
            let spent = Arc::new(AtomicUsize::new(usize::MAX));
            let mut meter = Meter::new(Arc::clone(&spent));
            let started = std::time::Instant::now();
            let mut state = State::new(&text, pattern, &mut meter);
            let mut at = 0;
            while at < text.len() {
                state.reset();
                at = state
                    .do_match(at, 0)
                    .unwrap()
                    .map_or(at + 1, |end| end.max(at + 1));
                if once {
                    break;
                }
            }
            let steps = (usize::MAX - spent.load(Ordering::Relaxed)) * STEPS_PER_INSTRUCTION;
            let step = started.elapsed().as_secs_f64() / steps as f64;
            println!(
                "{}: an instruction {:.2} ns, a step {:.2} ns: one instruction is worth {:.1} steps",
                String::from_utf8_lossy(pattern),
                instruction * 1e9,
                step * 1e9,
                instruction / step
            );
        }
    }
}
