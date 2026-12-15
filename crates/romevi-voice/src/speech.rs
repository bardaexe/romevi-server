// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Windows English speech in a bounded child process, away from title/audio threads.
use crate::VoiceError;
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
mod asr;
mod rvc;
mod wave;
mod zero_shot;
pub use wave::{read_wave, write_wave};

#[derive(Clone, Debug)]
pub struct Viseme {
    pub offset: Duration,
    pub duration: Duration,
    pub id: u8,
    pub next: u8,
}
pub struct Utterance {
    pub samples: Vec<i16>,
    pub visemes: Vec<Viseme>,
}
pub struct Speech {
    root: PathBuf,
}

impl Speech {
    pub fn new(root: &Path) -> Result<Self, VoiceError> {
        std::fs::create_dir_all(root)?;
        std::fs::write(root.join("speech.ps1"), include_str!("speech.ps1"))?;
        Ok(Self {
            root: root.to_owned(),
        })
    }
    pub fn capabilities(&self) -> Result<String, VoiceError> {
        self.run("probe", "")
    }
    pub fn recognize(&self, samples: &[i16]) -> Result<Option<String>, VoiceError> {
        if samples.is_empty() || samples.len() > 48000 * 15 {
            return Err(VoiceError::Frame);
        }
        let input = self.root.join("input.wav");
        write_wave(&input, samples)?;
        let result = if std::env::var_os("ROMEVI_ASR_PYTHON").is_some() {
            asr::recognize(&self.root).map(|text| text.unwrap_or_default())
        } else {
            self.run("recognize", "")
        };
        std::fs::remove_file(input)?;
        let text = result?;
        let text = text.trim();
        if text.len() > 1024 {
            return Err(VoiceError::Frame);
        }
        Ok((!text.is_empty()).then(|| text.to_owned()))
    }
    pub fn synthesize(&self, text: &str) -> Result<Utterance, VoiceError> {
        if text.len() > 512 || text.trim().is_empty() {
            return Err(VoiceError::Frame);
        }
        if std::env::var_os("ROMEVI_TTS_PYTHON").is_some() {
            // A waveform alone does not provide verified phoneme timings.
            // Do not reuse SAPI timings from a different spoken performance.
            return Ok(Utterance {
                samples: zero_shot::synthesize(&self.root, text)?,
                visemes: Vec::new(),
            });
        }
        self.run("synthesize", text)?;
        let audio = self.root.join("output.wav");
        let timing = self.root.join("visemes.txt");
        let result = (|| {
            let samples = read_wave(&audio)?;
            let text = std::fs::read_to_string(&timing)?;
            let mut visemes = Vec::new();
            for line in text.lines().take(1024) {
                let values = line
                    .split(',')
                    .map(str::parse::<u64>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| VoiceError::Frame)?;
                if values.len() != 4 || values[2] > 21 || values[3] > 21 {
                    return Err(VoiceError::Frame);
                }
                visemes.push(Viseme {
                    offset: Duration::from_millis(values[0]),
                    duration: Duration::from_millis(values[1]),
                    id: u8::try_from(values[2]).map_err(|_| VoiceError::Frame)?,
                    next: u8::try_from(values[3]).map_err(|_| VoiceError::Frame)?,
                });
            }
            let original_length = samples.len();
            let samples = rvc::convert(&self.root, samples)?;
            if original_length > 0 {
                for viseme in &mut visemes {
                    // Conversion preserves speech order; align timings to the
                    // actual converted sample count rather than the TTS length.
                    viseme.offset = scale_time(viseme.offset, samples.len(), original_length)?;
                    viseme.duration = scale_time(viseme.duration, samples.len(), original_length)?;
                }
            }
            Ok(Utterance { samples, visemes })
        })();
        std::fs::remove_file(audio)?;
        std::fs::remove_file(timing)?;
        result
    }
    fn run(&self, mode: &str, text: &str) -> Result<String, VoiceError> {
        let mut command = Command::new("powershell.exe");
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(self.root.join("speech.ps1"))
            .arg(mode)
            .arg(&self.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command.spawn()?;
        child
            .stdin
            .take()
            .ok_or(VoiceError::Protocol)?
            .write_all(text.as_bytes())?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if child.try_wait()?.is_some() {
                break;
            }
            if Instant::now() >= deadline {
                child.kill()?;
                child.wait()?;
                return Err(VoiceError::Speech("English speech timed out".into()));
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
        String::from_utf8(result.stdout).map_err(|_| VoiceError::Frame)
    }
}

fn scale_time(time: Duration, converted: usize, original: usize) -> Result<Duration, VoiceError> {
    let scaled = time
        .as_micros()
        .checked_mul(u128::try_from(converted).map_err(|_| VoiceError::Frame)?)
        .ok_or(VoiceError::Frame)?
        / u128::try_from(original).map_err(|_| VoiceError::Frame)?;
    Ok(Duration::from_micros(
        u64::try_from(scaled).map_err(|_| VoiceError::Frame)?,
    ))
}
