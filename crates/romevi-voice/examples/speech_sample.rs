// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Opt-in local speech smoke test; neither joins a server nor records a microphone.
use romevi_voice::speech::{Speech, write_wave};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(args.next().ok_or("expected temporary speech folder")?);
    let output = PathBuf::from(args.next().ok_or("expected output WAV path")?);
    let text = args
        .next()
        .ok_or("expected English sentence")?
        .into_string()
        .map_err(|_| "sentence must be UTF-8")?;
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    let utterance = Speech::new(&root)?.synthesize(&text)?;
    write_wave(&output, &utterance.samples)?;
    println!(
        "samples={} visemes={}",
        utterance.samples.len(),
        utterance.visemes.len()
    );
    Ok(())
}
