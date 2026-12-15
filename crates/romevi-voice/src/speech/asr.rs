// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::VoiceError;
use std::{
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(super) fn recognize(root: &Path) -> Result<Option<String>, VoiceError> {
    let python = std::env::var_os("ROMEVI_ASR_PYTHON")
        .ok_or_else(|| VoiceError::Speech("local speech Python is not configured".into()))?;
    let model = std::env::var_os("ROMEVI_ASR_MODEL")
        .ok_or_else(|| VoiceError::Speech("local English speech model is not configured".into()))?;
    let script = root.join("asr.py");
    std::fs::write(&script, include_str!("asr.py"))?;
    let mut command = Command::new(python);
    command
        .arg(script)
        .arg(model)
        .arg(root.join("input.wav"))
        .env("USE_TF", "0")
        .env("PYTHONUTF8", "1")
        .env("HF_HUB_OFFLINE", "1")
        .env("OMP_NUM_THREADS", "2")
        .env("OPENBLAS_NUM_THREADS", "2")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command.spawn()?;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Err(VoiceError::Speech(
                "local English recognition timed out".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let result = child.wait_with_output()?;
    if !result.status.success() {
        return Err(VoiceError::Speech(
            String::from_utf8_lossy(&result.stderr)
                .chars()
                .take(512)
                .collect(),
        ));
    }
    let text = String::from_utf8(result.stdout).map_err(|_| VoiceError::Frame)?;
    let text = text.trim();
    if text.len() > 1024 {
        return Err(VoiceError::Frame);
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}
