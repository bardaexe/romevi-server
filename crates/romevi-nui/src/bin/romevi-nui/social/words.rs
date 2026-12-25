// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the launcher and the game say, each heard on a thread of its own.

use super::super::Waker;
use romevi_nui::{
    ipc,
    launch::social::{await_game, let_go_of_game},
    social::ipc::{Input, ToSocial},
};
use std::{
    fs::File,
    io::BufReader,
    os::windows::io::{FromRawHandle, RawHandle},
    sync::mpsc::{Receiver, Sender, channel},
};

/// One thing said to the host.
pub(super) enum Said {
    /// The launcher's word, with a file's bytes.
    Launcher(ToSocial, Option<Vec<u8>>),
    Game(Input),
    /// The engine has something to do.
    Woken,
    /// The launcher is gone.
    Gone,
}

pub(super) type Words = Receiver<Said>;

/// Hear the launcher on `launcher` and the game on the pipe `input`; and what wakes the loop that
/// waits for their words.
pub(super) fn listen(launcher: File, input: usize) -> (Words, Waker) {
    let (said, words) = channel();
    let woken = said.clone();
    let waker = Waker::new(move || {
        let _ = woken.send(Said::Woken);
    });
    let from_game = said.clone();
    std::thread::spawn(move || hear_launcher(launcher, &said));
    // SAFETY: the starting process handed this one the input pipe's handle, for it alone.
    let pipe = unsafe { File::from_raw_handle(input as RawHandle) };
    std::thread::spawn(move || hear_games(&pipe, &from_game));
    (words, waker)
}

fn hear_launcher(launcher: File, said: &Sender<Said>) {
    let mut launcher = BufReader::new(launcher);
    while let Ok(Some(word)) = ipc::read::<ToSocial>(&mut launcher) {
        let bytes = match word {
            ToSocial::File {
                size: Some(size), ..
            } => match ipc::read_bytes(&mut launcher, size) {
                Ok(bytes) => Some(bytes),
                Err(_) => break,
            },
            _ => None,
        };
        if said.send(Said::Launcher(word, bytes)).is_err() {
            return;
        }
    }
    let _ = said.send(Said::Gone);
}

/// One game after another. A game that goes, or says what is no input, is let go of, and the
/// overlay closes with it: nobody shows it any more.
fn hear_games(pipe: &File, said: &Sender<Said>) {
    while await_game(pipe) {
        let mut game = BufReader::new(pipe);
        while let Ok(Some(input)) = ipc::read::<Input>(&mut game) {
            if said.send(Said::Game(input)).is_err() {
                return;
            }
        }
        let_go_of_game(pipe);
        if said.send(Said::Game(Input::Shown { open: false })).is_err() {
            return;
        }
    }
}
