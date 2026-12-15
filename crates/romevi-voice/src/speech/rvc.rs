// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::VoiceError;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// Voice conversion is optional, local, and runs on the speech worker only.
pub(super) fn convert(root: &Path, samples: Vec<i16>) -> Result<Vec<i16>, VoiceError> {
    let Some(python) = std::env::var_os("ROMEVI_RVC_PYTHON") else {
        return Ok(samples);
    };
    let source = configured("ROMEVI_RVC_ROOT")?;
    let model = configured("ROMEVI_RVC_MODEL")?;
    let index = configured("ROMEVI_RVC_INDEX")?;
    let rate = std::env::var("ROMEVI_RVC_INDEX_RATE").unwrap_or_else(|_| "0.625".into());
    let rate_value: f32 = rate.parse().map_err(|_| VoiceError::Frame)?;
    if !rate_value.is_finite() || !(0.5..=0.75).contains(&rate_value) {
        return Err(VoiceError::Frame);
    }
    let input = root.join("rvc-input.wav");
    let output = root.join("rvc-output.wav");
    super::write_wave(&input, &samples)?;
    let mut command = Command::new(python);
    command
        .current_dir(&source)
        .arg(source.join("infer/cli.py"))
        .args(["--model"])
        .arg(model)
        .arg("--index")
        .arg(index)
        .arg("--input")
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .args([
            "--f0-method",
            "rmvpe",
            "--resample-sr",
            "48000",
            "--overwrite",
        ])
        .args(["--pitch", "0", "--index-rate", &rate])
        .env("PYTHONPATH", &source)
        .env("PYTHONUTF8", "1")
        .env("USE_TF", "0")
        .env("OMP_NUM_THREADS", "2")
        .env("OPENBLAS_NUM_THREADS", "2")
        .env("HF_HUB_OFFLINE", "1")
        .env("RVC_AUDIO_FORCE_CPU", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let result = run(command).and_then(|()| super::read_wave(&output));
    for path in [&input, &output] {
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
        .ok_or_else(|| VoiceError::Speech(format!("{name} is required for voice conversion")))
}

fn run(mut command: Command) -> Result<(), VoiceError> {
    let mut child = command.spawn()?;
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Err(VoiceError::Speech(
                "local voice conversion timed out".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let result = child.wait_with_output()?;
    if result.status.success() {
        Ok(())
    } else {
        Err(VoiceError::Speech(format!(
            "local voice conversion failed: {}",
            String::from_utf8_lossy(&result.stderr)
                .chars()
                .take(512)
                .collect::<String>()
        )))
    }
}
