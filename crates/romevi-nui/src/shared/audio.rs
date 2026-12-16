// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages' sound follows the game's.
//!
//! Windows mixes each program's sound in a session of its own, with a volume and a mute (what
//! the player sets for a program in the volume mixer). Pages play their sound in the host's
//! process, so the host's session is the pages' sound, and nothing a page does reaches it.
//!
//! The game reads its own session and whether it is in front ([`game`]); [`Follow`] turns that
//! into the level the pages get; the host sets its session to it ([`set`]):
//!
//! - the pages' volume is the game's session volume, so they are never louder than the game;
//! - they are muted when the game's session is muted;
//! - when the game is not in front (minimised, or another window has the focus) they do what
//!   the game does: if the game goes silent there, so do the pages; if it keeps playing, so do
//!   they. "Silent" is the game's session meter at zero for [`SILENT_FOR`].
use std::time::{Duration, Instant};

/// The loudest sample a session may have played and still count as silent.
const SILENT_PEAK: f32 = 1e-4;

/// How long the game must be silent out of the front before the pages are muted.
pub const SILENT_FOR: Duration = Duration::from_millis(750);

/// A session's state: its volume (0 to 1), its mute, and the loudest sample it played
/// lately (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Session {
    pub volume: f32,
    pub muted: bool,
    pub peak: f32,
}

/// The level the pages' sound is given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub volume: f32,
    pub muted: bool,
}

/// Works out the pages' level from the game's session, poll after poll.
#[derive(Debug, Default)]
pub struct Follow {
    silent_since: Option<Instant>,
}

impl Follow {
    /// The pages' level now. `session` is the game's (`None`: the game has no sound yet);
    /// `in_front`: the game's window has the focus and is not minimised.
    pub fn level(&mut self, session: Option<Session>, in_front: bool, now: Instant) -> Level {
        let session = session.unwrap_or(Session {
            volume: 1.0,
            muted: false,
            peak: 0.0,
        });
        if session.peak > SILENT_PEAK {
            self.silent_since = None;
        } else if self.silent_since.is_none() {
            self.silent_since = Some(now);
        }
        let silent = self
            .silent_since
            .is_some_and(|since| now.saturating_duration_since(since) >= SILENT_FOR);
        Level {
            volume: session.volume.clamp(0.0, 1.0),
            muted: session.muted || (!in_front && silent),
        }
    }
}

#[cfg(windows)]
mod windows_audio {
    use super::{Level, Session};
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{
        IAudioSessionControl2, IAudioSessionManager, IAudioSessionManager2, IMMDeviceEnumerator,
        ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
    };
    use windows::core::Interface;

    /// COM for the calling thread, while it lives. Make one on each thread that calls
    /// [`game`] or [`set`].
    pub struct Com(bool);

    impl Com {
        pub fn new() -> Self {
            // SAFETY: plain per-thread initialisation, undone in Drop when it succeeded.
            Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
        }
    }

    impl Default for Com {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: pairs the successful CoInitializeEx of this thread.
                unsafe { CoUninitialize() };
            }
        }
    }

    fn device() -> windows::core::Result<windows::Win32::Media::Audio::IMMDevice> {
        // SAFETY: COM is initialised on this thread (`Com`); plain object creation.
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            enumerator.GetDefaultAudioEndpoint(eRender, eConsole)
        }
    }

    /// This process's session on the default output (the game: its own sound). `None` when
    /// it plays nothing there, or Windows audio is not reachable.
    pub fn game() -> Option<Session> {
        let pid = std::process::id();
        // SAFETY: COM is initialised on this thread; every object is used within the call.
        unsafe {
            let manager: IAudioSessionManager2 = device().ok()?.Activate(CLSCTX_ALL, None).ok()?;
            let sessions = manager.GetSessionEnumerator().ok()?;
            for index in 0..sessions.GetCount().ok()? {
                let Ok(control) = sessions.GetSession(index) else {
                    continue;
                };
                let Ok(control) = control.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                if control.GetProcessId().ok() != Some(pid) {
                    continue;
                }
                let volume = control.cast::<ISimpleAudioVolume>().ok()?;
                let peak = control
                    .cast::<IAudioMeterInformation>()
                    .ok()
                    .and_then(|meter| meter.GetPeakValue().ok())
                    .unwrap_or(0.0);
                return Some(Session {
                    volume: volume.GetMasterVolume().ok()?,
                    muted: volume.GetMute().ok()?.as_bool(),
                    peak,
                });
            }
        }
        None
    }

    /// Set this process's session on the default output (the host: the pages' sound).
    pub fn set(level: Level) -> windows::core::Result<()> {
        // SAFETY: COM is initialised on this thread; the default session (no GUID) of this
        // process is the one GStreamer's Windows audio sinks play in.
        unsafe {
            let manager: IAudioSessionManager = device()?.Activate(CLSCTX_ALL, None)?;
            let volume = manager.GetSimpleAudioVolume(None, 0)?;
            volume.SetMasterVolume(level.volume.clamp(0.0, 1.0), std::ptr::null())?;
            volume.SetMute(level.muted, std::ptr::null())
        }
    }

    /// Whether this process's window has the focus and is not minimised.
    pub fn in_front() -> bool {
        // SAFETY: plain window queries on whatever window is in front.
        unsafe {
            let window = GetForegroundWindow();
            if window.is_invalid() {
                return false;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(window, Some(&mut pid));
            pid == GetCurrentProcessId() && !IsIconic(window).as_bool()
        }
    }
}

#[cfg(windows)]
pub use windows_audio::{Com, game, in_front, set};

#[cfg(test)]
mod tests {
    use super::*;

    fn session(volume: f32, muted: bool, peak: f32) -> Option<Session> {
        Some(Session {
            volume,
            muted,
            peak,
        })
    }

    #[test]
    fn pages_follow_the_games_volume_and_mute() {
        let mut follow = Follow::default();
        let now = Instant::now();
        assert_eq!(
            follow.level(session(0.4, false, 0.3), true, now),
            Level {
                volume: 0.4,
                muted: false
            }
        );
        assert!(follow.level(session(0.4, true, 0.3), true, now).muted);
        // No sound from the game yet: full volume while it is in front.
        assert_eq!(
            Follow::default().level(None, true, now),
            Level {
                volume: 1.0,
                muted: false
            }
        );
    }

    #[test]
    fn out_of_the_front_pages_go_silent_only_when_the_game_does() {
        let mut follow = Follow::default();
        let start = Instant::now();
        // The game keeps playing in the background: so do the pages.
        for step in 0..10 {
            let now = start + Duration::from_millis(step * 100);
            assert!(!follow.level(session(1.0, false, 0.2), false, now).muted);
        }
        // It goes silent: the pages follow once it has been silent long enough.
        let quiet = start + Duration::from_secs(1);
        assert!(!follow.level(session(1.0, false, 0.0), false, quiet).muted);
        assert!(
            follow
                .level(session(1.0, false, 0.0), false, quiet + SILENT_FOR)
                .muted
        );
        // A silent moment in front mutes nothing.
        assert!(
            !follow
                .level(session(1.0, false, 0.0), true, quiet + SILENT_FOR)
                .muted
        );
        // Sound again: the pages come back at once.
        assert!(
            !follow
                .level(session(1.0, false, 0.5), false, quiet + SILENT_FOR * 2)
                .muted
        );
    }
}
