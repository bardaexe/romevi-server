// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A small window over the game, for what `romevi.dll` does while no overlay of ROME VI's is there. It
//! never takes the keyboard, the mouse or the focus, and goes away by itself. Windows' own notifications
//! are not used: by default they stay hidden while a game fills the screen.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::words::{WHOLE, Words};

type Handle = *mut c_void;

/// Sizes at 96 dots per inch.
const WIDTH: i32 = 400;
const HEIGHT: i32 = 84;
const MARGIN: i32 = 24;
const PADDING: i32 = 16;
const TITLE_TOP: i32 = 14;
const TITLE_HEIGHT: i32 = 18;
const LINE_TOP: i32 = 42;
const LINE_HEIGHT: i32 = 15;
const BAR: i32 = 4;
const DOTS: i32 = 96;
/// Colours, as 0x00BBGGRR.
const BACKGROUND: u32 = 0x0016_1414;
const TITLE_COLOR: u32 = 0x00FF_FFFF;
const LINE_COLOR: u32 = 0x00C8_C4C4;
const BAR_COLOR: u32 = 0x00B4_69FF;
const BAR_EMPTY: u32 = 0x0038_3434;
const OPACITY: u8 = 240;
/// Weights of a font.
const LIGHT: i32 = 400;
const BOLD: i32 = 600;
/// How often the window looks at what it should show, in milliseconds.
const EVERY: u32 = 250;

/// WS_POPUP; WS_EX_TOPMOST, _TRANSPARENT, _TOOLWINDOW, _LAYERED and _NOACTIVATE.
const POPUP: u32 = 0x8000_0000;
const OVER_AND_UNTOUCHABLE: u32 = 0x8 | 0x20 | 0x80 | 0x8_0000 | 0x0800_0000;
const WM_DESTROY: u32 = 0x2;
const WM_PAINT: u32 = 0xF;
const WM_ERASEBKGND: u32 = 0x14;
const WM_TIMER: u32 = 0x113;
/// LWA_ALPHA.
const BY_OPACITY: u32 = 2;
/// HWND_TOPMOST; SWP_NOACTIVATE | SWP_SHOWWINDOW.
const TOPMOST: Handle = -1isize as Handle;
const SHOWN_QUIETLY: u32 = 0x10 | 0x40;
/// MONITOR_DEFAULTTOPRIMARY.
const ELSE_PRIMARY: u32 = 1;
/// DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2.
const EVERY_SCREENS_OWN_DOTS: Handle = -4isize as Handle;
/// SetBkMode's TRANSPARENT; DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS.
const NO_BACKGROUND: i32 = 1;
const ONE_LINE: u32 = 0x20 | 0x800 | 0x8000;
/// DEFAULT_CHARSET and CLEARTYPE_QUALITY.
const ANY_LETTERS: u32 = 1;
const CLEAR_TYPE: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct Class {
    style: u32,
    procedure: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    extra: [i32; 2],
    module: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
}

#[repr(C)]
struct Message {
    window: Handle,
    message: u32,
    wide: usize,
    long: isize,
    time: u32,
    point: [i32; 2],
}

#[repr(C)]
struct Paint {
    canvas: Handle,
    erase: i32,
    area: Rect,
    restore: i32,
    update: i32,
    reserved: [u8; 32],
}

#[repr(C)]
struct Monitor {
    size: u32,
    whole: Rect,
    work: Rect,
    flags: u32,
}

const _: () = assert!(size_of::<Class>() == 72 && size_of::<Message>() == 48);
const _: () = assert!(size_of::<Paint>() == 72 && size_of::<Monitor>() == 40);

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const Class) -> u16;
    fn CreateWindowExW(
        extended: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Handle,
        menu: Handle,
        module: Handle,
        parameter: *const c_void,
    ) -> Handle;
    fn DefWindowProcW(window: Handle, message: u32, wide: usize, long: isize) -> isize;
    fn DestroyWindow(window: Handle) -> i32;
    fn PostQuitMessage(code: i32);
    fn GetMessageW(message: *mut Message, window: Handle, first: u32, last: u32) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn SetTimer(window: Handle, id: usize, every: u32, call: *const c_void) -> usize;
    fn SetLayeredWindowAttributes(window: Handle, key: u32, alpha: u8, flags: u32) -> i32;
    fn SetWindowPos(
        window: Handle,
        after: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    fn GetForegroundWindow() -> Handle;
    fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
    fn MonitorFromWindow(window: Handle, flags: u32) -> Handle;
    fn GetMonitorInfoW(monitor: Handle, info: *mut Monitor) -> i32;
    fn GetDpiForWindow(window: Handle) -> u32;
    fn SetThreadDpiAwarenessContext(context: Handle) -> Handle;
    fn InvalidateRect(window: Handle, area: *const Rect, erase: i32) -> i32;
    fn BeginPaint(window: Handle, paint: *mut Paint) -> Handle;
    fn EndPaint(window: Handle, paint: *const Paint) -> i32;
    fn FillRect(canvas: Handle, area: *const Rect, brush: Handle) -> i32;
    fn DrawTextW(canvas: Handle, text: *const u16, length: i32, area: *mut Rect, how: u32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateSolidBrush(color: u32) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn SelectObject(canvas: Handle, object: Handle) -> Handle;
    fn SetTextColor(canvas: Handle, color: u32) -> u32;
    fn SetBkMode(canvas: Handle, mode: i32) -> i32;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        precision: u32,
        clipping: u32,
        quality: u32,
        family: u32,
        face: *const u16,
    ) -> Handle;
}

/// What the window shows, and until when.
#[derive(Default)]
struct Shown {
    words: Words,
    until: Option<Instant>,
    /// Its window's thread runs.
    open: bool,
    /// The words changed since they were drawn.
    changed: bool,
    /// Where the window lies.
    place: Rect,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

fn shown() -> std::sync::MutexGuard<'static, Option<Shown>> {
    SHOWN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Show `words`, for `time` or until others come. Where no window can be made nothing is shown, and
/// nothing else changes.
pub fn show(words: Words, time: Option<Duration>) {
    let until = time.map(|time| Instant::now() + time);
    let mut now = shown();
    if let Some(shown) = now.as_mut().filter(|shown| shown.open) {
        shown.changed |= shown.words != words;
        (shown.words, shown.until) = (words, until);
        return;
    }
    *now = Some(Shown {
        words,
        until,
        open: true,
        ..Shown::default()
    });
    drop(now);
    let made = std::thread::Builder::new()
        .name("romevi-notice".into())
        .spawn(|| {
            if !matches!(std::panic::catch_unwind(run), Ok(true)) {
                *shown() = None;
            }
        });
    if made.is_err() {
        *shown() = None;
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The window's thread, from its making until its words' time is over. False: no window was made.
fn run() -> bool {
    let (name, title) = (wide("romevi-notice"), wide("ROME VI"));
    let nothing = null_mut();
    let class = Class {
        style: 0,
        procedure,
        extra: [0; 2],
        module: nothing,
        icon: nothing,
        cursor: nothing,
        background: nothing,
        menu: null(),
        name: name.as_ptr(),
    };
    // SAFETY: Windows' own calls with structures and texts that live through them, on the thread the
    // window belongs to.
    unsafe {
        SetThreadDpiAwarenessContext(EVERY_SCREENS_OWN_DOTS);
        // Refused when an earlier notice registered it: that one serves.
        RegisterClassW(&class);
        let window = CreateWindowExW(
            OVER_AND_UNTOUCHABLE,
            name.as_ptr(),
            title.as_ptr(),
            POPUP,
            0,
            0,
            0,
            0,
            nothing,
            nothing,
            nothing,
            null(),
        );
        if window.is_null() {
            return false;
        }
        SetLayeredWindowAttributes(window, 0, OPACITY, BY_OPACITY);
        look(window);
        SetTimer(window, 1, EVERY, null());
        let mut message = std::mem::zeroed::<Message>();
        while GetMessageW(&mut message, nothing, 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
    true
}

unsafe extern "system" fn procedure(
    window: Handle,
    message: u32,
    wide: usize,
    long: isize,
) -> isize {
    // SAFETY: Windows calls this with a window of ours, on its thread.
    unsafe {
        match message {
            WM_TIMER => look(window),
            WM_PAINT => paint(window),
            WM_ERASEBKGND => return 1,
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, wide, long),
        }
    }
    0
}

/// `size` in the dots of the screen the window is on.
///
/// # Safety
/// `window` is the notice.
unsafe fn scale(window: Handle, size: i32) -> i32 {
    // SAFETY: the caller's promise; 0 when Windows cannot say.
    let dots = unsafe { GetDpiForWindow(window) } as i32;
    size * if dots == 0 { DOTS } else { dots } / DOTS
}

/// Where the window belongs: the upper right corner of the screen the game is on.
///
/// # Safety
/// `window` is the notice.
unsafe fn place(window: Handle) -> Option<Rect> {
    // SAFETY: Windows' own calls, with structures of the sizes said.
    unsafe {
        let front = GetForegroundWindow();
        let mut process = 0;
        GetWindowThreadProcessId(front, &mut process);
        let game = if process == std::process::id() {
            front
        } else {
            null_mut()
        };
        let mut monitor = std::mem::zeroed::<Monitor>();
        monitor.size = size_of::<Monitor>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(game, ELSE_PRIMARY), &mut monitor) == 0 {
            return None;
        }
        let right = monitor.work.right - scale(window, MARGIN);
        let top = monitor.work.top + scale(window, MARGIN);
        Some(Rect {
            left: right - scale(window, WIDTH),
            top,
            right,
            bottom: top + scale(window, HEIGHT),
        })
    }
}

/// Close the window when its time is over; else draw what changed, where the game is now.
///
/// # Safety
/// `window` is the notice, and this its thread.
unsafe fn look(window: Handle) {
    // SAFETY: the caller's promise.
    let place = unsafe { place(window) };
    let mut now = shown();
    let Some(shown) = now.as_mut() else { return };
    if shown.until.is_some_and(|until| Instant::now() >= until) {
        // What is shown from here on gets a window of its own.
        shown.open = false;
        drop(now);
        // SAFETY: the caller's promise.
        unsafe { DestroyWindow(window) };
        return;
    }
    let goes_to = place.filter(|place| *place != shown.place);
    shown.place = goes_to.unwrap_or(shown.place);
    let changed = std::mem::take(&mut shown.changed);
    // Windows calls the window's procedure from within these calls: nothing is held then.
    drop(now);
    // SAFETY: the caller's promise.
    unsafe {
        if let Some(to) = goes_to {
            let (width, height) = (to.right - to.left, to.bottom - to.top);
            SetWindowPos(
                window,
                TOPMOST,
                to.left,
                to.top,
                width,
                height,
                SHOWN_QUIETLY,
            );
        }
        if changed || goes_to.is_some() {
            InvalidateRect(window, null(), 0);
        }
    }
}

/// # Safety
/// `window` is the notice, asked to draw itself.
unsafe fn paint(window: Handle) {
    let words = shown()
        .as_ref()
        .map(|shown| shown.words.clone())
        .unwrap_or_default();
    // SAFETY: the canvas is the window's between the two calls.
    unsafe {
        let mut paint = std::mem::zeroed::<Paint>();
        let canvas = BeginPaint(window, &mut paint);
        if !canvas.is_null() {
            draw(window, canvas, &words);
        }
        EndPaint(window, &paint);
    }
}

/// # Safety
/// `canvas` is the one of `window`, the notice.
unsafe fn draw(window: Handle, canvas: Handle, words: &Words) {
    // SAFETY: the caller's promise, for all of these.
    unsafe {
        let whole = area(window, [0, 0, WIDTH, HEIGHT]);
        fill(canvas, whole, BACKGROUND);
        SetBkMode(canvas, NO_BACKGROUND);
        let line = |top, height| area(window, [PADDING, top, WIDTH - PADDING, top + 2 * height]);
        let title = line(TITLE_TOP, TITLE_HEIGHT);
        let height = scale(window, TITLE_HEIGHT);
        text(canvas, &words.title, title, (height, BOLD), TITLE_COLOR);
        let under = line(LINE_TOP, LINE_HEIGHT);
        let height = scale(window, LINE_HEIGHT);
        text(canvas, &words.line, under, (height, LIGHT), LINE_COLOR);
        if let Some(percent) = words.percent {
            let done = WIDTH * percent.min(WHOLE) as i32 / WHOLE as i32;
            let bar = |right| area(window, [0, HEIGHT - BAR, right, HEIGHT]);
            fill(canvas, bar(WIDTH), BAR_EMPTY);
            fill(canvas, bar(done), BAR_COLOR);
        }
    }
}

/// Left, top, right and bottom in the dots of the screen.
///
/// # Safety
/// `window` is the notice.
unsafe fn area(window: Handle, sides: [i32; 4]) -> Rect {
    // SAFETY: the caller's promise.
    let [left, top, right, bottom] = sides.map(|side| unsafe { scale(window, side) });
    Rect {
        left,
        top,
        right,
        bottom,
    }
}

/// # Safety
/// `canvas` may be drawn on.
unsafe fn fill(canvas: Handle, area: Rect, color: u32) {
    // SAFETY: the caller's promise; the brush is made here and deleted after its use.
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(canvas, &area, brush);
        DeleteObject(brush);
    }
}

/// `font`: its height and weight.
///
/// # Safety
/// `canvas` may be drawn on.
unsafe fn text(canvas: Handle, text: &str, mut area: Rect, font: (i32, i32), color: u32) {
    let (text, face) = (wide(text), wide("Segoe UI"));
    let (height, weight) = font;
    // SAFETY: the caller's promise; the font is made here and deleted once it is out of use.
    unsafe {
        let font = CreateFontW(
            -height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            ANY_LETTERS,
            0,
            0,
            CLEAR_TYPE,
            0,
            face.as_ptr(),
        );
        let before = SelectObject(canvas, font);
        SetTextColor(canvas, color);
        DrawTextW(canvas, text.as_ptr(), -1, &mut area, ONE_LINE);
        SelectObject(canvas, before);
        DeleteObject(font);
    }
}
