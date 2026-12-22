// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Hear a voice effect without the game: runs a sound file through the same chain the game runs a
//! voice through, frame by frame, with what is left once the voice stops.
//!
//! ```text
//! cargo run -p romevi-voice --example effect -- <in.wav> <out.wav> [key=value ...]
//! cargo run -p romevi-voice --example effect -- - radio.wav highpass=350 lowpass=3000 drive=35
//! ```
//!
//! The input is mono, 16-bit, 48,000 samples a second; `-` makes a test sound in its place (a
//! rising tone, then bursts of noise with pauses as between words). The keys are those of
//! `Voice.SetEffect`.
use std::error::Error;

use romevi_session::voice_effect::{EVEN_FADE, VoiceEffect};
use romevi_voice::{
    FRAME_SAMPLES, SAMPLE_RATE,
    effects::{Chains, STOPPED_AFTER},
    wav,
};

/// The one speaker of the file.
const SPEAKER: u64 = 1;
/// The largest 16-bit sample.
const FULL_SCALE: f32 = i16::MAX as f32;
/// The test sound's rising tone: from and to, in hertz, over two seconds.
const SWEEP: (f32, f32) = (80.0, 8_000.0);
const SWEEP_SAMPLES: usize = 2 * SAMPLE_RATE as usize;
/// The test sound's syllables, and the frames each lasts.
const SYLLABLES: usize = 8;
const SYLLABLE_SAMPLES: usize = 5 * FRAME_SAMPLES;
/// How loud the test sound is, of full scale.
const LOUDNESS: f32 = 0.4;

/// A rising tone, then bursts of noise that swell and fade as syllables do.
fn test_sound() -> Vec<f32> {
    let mut phase = 0.0f32;
    let mut sound: Vec<f32> = (0..SWEEP_SAMPLES)
        .map(|index| {
            let along = index as f32 / SWEEP_SAMPLES as f32;
            let hertz = SWEEP.0 * (SWEEP.1 / SWEEP.0).powf(along);
            phase = (phase + hertz / SAMPLE_RATE as f32).fract();
            (phase * std::f32::consts::TAU).sin() * LOUDNESS
        })
        .collect();
    let mut noise: u32 = 1;
    for index in 0..SYLLABLES * 2 * SYLLABLE_SAMPLES {
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        let along = (index % (2 * SYLLABLE_SAMPLES)) as f32 / SYLLABLE_SAMPLES as f32;
        let swell = (along.min(1.0) * std::f32::consts::PI).sin().max(0.0);
        let hiss = noise as f32 / u32::MAX as f32 * 2.0 - 1.0;
        sound.push(hiss * swell * LOUDNESS);
    }
    sound
}

/// The effect the `key=value` arguments describe.
fn effect(arguments: &[String]) -> Result<VoiceEffect, Box<dyn Error>> {
    let mut effect = VoiceEffect::neutral(1);
    for argument in arguments {
        let (key, value) = argument
            .split_once('=')
            .ok_or_else(|| format!("{argument} is not key=value"))?;
        match key {
            "highpass" => effect.highpass = value.parse()?,
            "lowpass" => effect.lowpass = value.parse()?,
            "drive" => effect.drive = value.parse()?,
            "noise" => effect.noise = value.parse()?,
            "squelch" => effect.squelch = value.parse()?,
            "reverb" => effect.reverb = value.parse()?,
            "room" => effect.room = value.parse()?,
            "volume" => effect.volume = value.parse()?,
            // Distance is not heard here; taken so a line can be copied as it is.
            "fade" => {
                effect.fade = (value.parse::<f32>()? * f32::from(EVEN_FADE)).round() as u16;
            }
            _ => return Err(format!("an effect has no {key}").into()),
        }
    }
    Ok(effect
        .checked()
        .map_err(|_| "a number is out of its bounds, or highpass is not below lowpass")?)
}

/// `sound` through `effect`, with its tail.
fn through(mut sound: Vec<f32>, effect: &VoiceEffect) -> Vec<f32> {
    let mut chains = Chains::new(1);
    sound.resize(sound.len().next_multiple_of(FRAME_SAMPLES), 0.0);
    for frame in sound.as_chunks_mut::<FRAME_SAMPLES>().0 {
        chains.speak(SPEAKER, Some(effect), frame);
    }
    while let Some(tail) = chains.tail(SPEAKER, STOPPED_AFTER) {
        sound.extend_from_slice(tail);
    }
    sound
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [from, to, numbers @ ..] = arguments.as_slice() else {
        return Err("give <in.wav or -> <out.wav> [key=value ...]".into());
    };
    let effect = effect(numbers)?;
    let sound = if from == "-" {
        test_sound()
    } else {
        let samples = wav::read(&std::fs::read(from)?)
            .map_err(|_| "the file must be a mono 16-bit WAV at 48,000 samples a second")?;
        samples
            .into_iter()
            .map(|sample| f32::from(sample) / FULL_SCALE)
            .collect()
    };
    let out: Vec<i16> = through(sound, &effect)
        .into_iter()
        .map(|sample| (sample.clamp(-1.0, 1.0) * FULL_SCALE) as i16)
        .collect();
    std::fs::write(to, wav::write(&out))?;
    println!("wrote {to}: {:.1} s", out.len() as f32 / SAMPLE_RATE as f32);
    Ok(())
}
