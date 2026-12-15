// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Optional owner-configured local TTS runner; never executes on a title thread.
use crate::VoiceError;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(super) fn synthesize(root: &Path, text: &str) -> Result<Vec<i16>, VoiceError> {
    let python = configured("ROMEVI_TTS_PYTHON")?;
    let source = configured("ROMEVI_TTS_ROOT")?;
    let reference = configured("ROMEVI_TTS_REFERENCE")?;
    let transcript = configured("ROMEVI_TTS_REFERENCE_TEXT_FILE")?;
    let mut reference_text = String::new();
    std::fs::File::open(transcript)?
        .take(1025)
        .read_to_string(&mut reference_text)?;
    let reference_text = reference_text.trim();
    if reference_text.is_empty() || reference_text.len() > 1024 {
        return Err(VoiceError::Frame);
    }
    let output = root.join("zero-shot.wav");
    let input = root.join("zero-shot-input.txt");
    let errors = root.join("zero-shot.stderr.txt");
    let cache = source.join("cache");
    std::fs::create_dir_all(cache.join("tmp"))?;
    let paths = std::env::var_os("PATH").unwrap_or_default();
    let paths = std::env::join_paths(
        std::iter::once(source.join("bin")).chain(std::env::split_paths(&paths)),
    )
    .map_err(|error| VoiceError::Speech(error.to_string()))?;
    std::fs::write(&input, text)?;
    let mut command = Command::new(python);
    command
        .current_dir(&source)
        .arg(source.join("synthesize.py"))
        .arg("--reference")
        .arg(reference)
        .arg("--reference-text")
        .arg(reference_text)
        .arg("--text-file")
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .env("HF_HOME", cache.join("huggingface"))
        .env("TORCH_HOME", cache.join("torch"))
        .env("XDG_CACHE_HOME", &cache)
        .env("TEMP", cache.join("tmp"))
        .env("TMP", cache.join("tmp"))
        .env("HF_HUB_OFFLINE", "1")
        .env("TRANSFORMERS_OFFLINE", "1")
        .env("PYTHONUTF8", "1")
        .env("OMP_NUM_THREADS", "2")
        .env("OPENBLAS_NUM_THREADS", "2")
        .env("PATH", paths)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(std::fs::File::create(&errors)?));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let result = run(command, &errors).and_then(|()| super::read_wave(&output));
    // Keep no conversation text or generated wave after returning the PCM buffer.
    for path in [
        output.with_extension("24k.wav"),
        output.with_extension("json"),
        output,
        errors,
        input,
    ] {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    result
}

fn configured(name: &str) -> Result<PathBuf, VoiceError> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .ok_or_else(|| VoiceError::Speech(format!("{name} is required for local TTS")))
}

fn run(mut command: Command, errors: &Path) -> Result<(), VoiceError> {
    let mut child = command.spawn()?;
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Err(VoiceError::Speech("local TTS timed out".into()));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    if child.wait()?.success() {
        return Ok(());
    }
    let mut message = String::new();
    std::fs::File::open(errors)?
        .take(4096)
        .read_to_string(&mut message)?;
    Err(VoiceError::Speech(format!(
        "local TTS failed: {}",
        message.chars().take(512).collect::<String>()
    )))
}
