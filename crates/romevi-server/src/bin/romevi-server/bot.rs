// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `bot`: headless players on a development server on this PC, each on a thread of its own,
//! stepped every [`TICK`] with the real clock passed in, until their time is up or Ctrl+C.
use anyhow::{Context, Result, bail};
use romevi_link::Connection;
use romevi_link::headless::{Bot, Fire, Path, Pilot, Plan, Streets, TICK};
use romevi_session::entity::EntityId;
use romevi_session::{Error, MAX_SEAT, PlayerId, validate_name};
use std::io::Write;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::cli::BotOptions;
use crate::tone::{Source, Tone};

/// The most bots one command starts: as many players as a server can seat.
const MAX_BOTS: usize = romevi_session::PLAYER_CEILING;
/// The largest path file read, in bytes.
const MAX_PATH_FILE: u64 = 16 * 1024 * 1024;
/// How often a bot that plays streets says how many the server took.
const STREETS_TOLD_EVERY: u32 = 200;

/// Runs the bots `options` describe until their time is up or Ctrl+C.
pub(crate) fn run(options: BotOptions) -> Result<()> {
    if !options.server.ip().to_canonical().is_loopback() {
        bail!(
            "bots join a development server on this PC only (--server 127.0.0.1:<port>); see development under [server] in its server.toml"
        );
    }
    if !(1..=MAX_BOTS).contains(&options.count) {
        bail!("--count is 1 to {MAX_BOTS}");
    }
    let names = names(&options.name, options.count)?;
    let base = plan(&options)?;
    let voice = match &options.speech {
        Some(file) => Some(Source::file(file)?),
        None => options.tone.then_some(Source::Beep),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let on_signal = Arc::clone(&stop);
    ctrlc::set_handler(move || on_signal.store(true, Ordering::Release))
        .context("installing the Ctrl+C handler")?;
    let until = options.seconds.map(Duration::from_secs);
    let start = options.at.unwrap_or_default();
    let fire = options.shoot.map(|target| Fire {
        target: PlayerId::new(target),
        every: Duration::from_secs_f32(options.every),
    });
    let mut threads = Vec::new();
    for (index, name) in names.into_iter().enumerate() {
        let plan = plan_for(&base, index)?;
        let (stop, address, voice) = (Arc::clone(&stop), options.server, voice.clone());
        let recordable = options.recordable;
        let files = (options.record_streets.clone(), options.play_streets.clone());
        threads.push(std::thread::spawn(move || {
            let pilot = Pilot::new(plan, start);
            let pilot = match fire {
                Some(fire) => pilot.shooting(fire),
                None => pilot,
            };
            let result = one(
                address,
                &name,
                (pilot, voice, recordable),
                files,
                (until, &stop),
            );
            if let Err(error) = &result {
                eprintln!("{name}: {error:#}");
            }
            result.is_ok()
        }));
    }
    let failed = threads
        .into_iter()
        .map(|thread| thread.join().unwrap_or(false))
        .filter(|ran_well| !ran_well)
        .count();
    if failed > 0 {
        bail!("{failed} of {} bots stopped with an error", options.count);
    }
    Ok(())
}

/// The bots' names: `name` alone, or `name1`, `name2`, ...
fn names(name: &str, count: usize) -> Result<Vec<String>> {
    let names: Vec<String> = if count == 1 {
        vec![name.to_owned()]
    } else {
        (1..=count)
            .map(|number| format!("{name}{number}"))
            .collect()
    };
    for name in &names {
        if validate_name(name).is_err() {
            bail!("{name} is not a player name: up to 20 letters, digits, - and _");
        }
    }
    Ok(names)
}

/// What the options ask the first bot to do.
fn plan(options: &BotOptions) -> Result<Plan> {
    if let Some(file) = &options.path {
        let size = std::fs::metadata(file)
            .with_context(|| format!("reading {}", file.display()))?
            .len();
        if size > MAX_PATH_FILE {
            bail!("{} is larger than 16 MiB", file.display());
        }
        let text =
            std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
        let path = Path::parse(&text).with_context(|| format!("reading {}", file.display()))?;
        return Ok(Plan::Path {
            path,
            from_spawn: options.from_spawn,
        });
    }
    if let Some(vehicle) = options.vehicle {
        let entity = EntityId::new(vehicle)
            .with_context(|| format!("{vehicle} is not a shared vehicle's id"))?;
        return Ok(Plan::Seat {
            entity,
            seat: options.seat,
        });
    }
    Ok(if options.walk {
        Plan::Walk
    } else {
        Plan::Stand
    })
}

/// The `index`th bot's plan: the same, but each further bot asks for the next seat.
fn plan_for(base: &Plan, index: usize) -> Result<Plan> {
    match base {
        Plan::Seat { entity, seat } => {
            let seat = i8::try_from(index)
                .ok()
                .and_then(|index| seat.checked_add(index))
                .filter(|seat| *seat <= MAX_SEAT)
                .context("more bots than the vehicle's seats")?;
            Ok(Plan::Seat {
                entity: *entity,
                seat,
            })
        }
        other => Ok(other.clone()),
    }
}

/// One bot: joined, stepped every [`TICK`] until `until` (from its start) or `stop`; with
/// a `voice`, it says that ([`Tone`]), and with `recordable` that its voice may be recorded.
fn one(
    address: SocketAddr,
    name: &str,
    (pilot, voice, recordable): (Pilot, Option<Source>, bool),
    (record, play): (Option<PathBuf>, Option<PathBuf>),
    (until, stop): (Option<Duration>, &AtomicBool),
) -> Result<()> {
    let streets = play.as_deref().map(streets).transpose()?;
    let mut written = record
        .map(|file| {
            std::fs::File::create_new(&file).with_context(|| format!("making {}", file.display()))
        })
        .transpose()?;
    let connection = Connection::join(address, name, "").map_err(refused)?;
    let mut tone = match voice {
        Some(source) => Some(Tone::new(connection.voice_lane(), source)?),
        None => None,
    };
    let mut bot = Bot::enter(connection, pilot).map_err(refused)?;
    if recordable {
        bot.allow_voice_recording().map_err(refused)?;
    }
    if let Some(streets) = streets {
        bot.play(streets);
    }
    if written.is_some() {
        bot.record();
    }
    println!("{name} joined as player {}", bot.player_id().get());
    let started = Instant::now();
    let mut steps: u32 = 0;
    while !stop.load(Ordering::Acquire) {
        let now = started.elapsed();
        if until.is_some_and(|until| now >= until) {
            break;
        }
        if let Err(error) = bot.step(now) {
            if let Some(closed) = bot.closed() {
                bail!("the server closed the connection: {}", refused(closed));
            }
            eprintln!("{name}: {error}");
        }
        for note in bot.notes() {
            println!("{name}: {note}");
        }
        if let Some(tone) = &mut tone {
            tone.speak(now);
        }
        for line in bot.recorded() {
            if let Some(file) = &mut written {
                writeln!(file, "{line}").context("writing the streets down")?;
            }
        }
        if let Some((taken, refused)) = bot
            .streets()
            .filter(|_| steps.is_multiple_of(STREETS_TOLD_EVERY))
        {
            println!("{name}: streets: {taken} taken, {refused} refused so far");
        }
        steps = steps.saturating_add(1);
        let due = started + TICK * steps;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
    }
    println!("{name} leaves");
    Ok(())
}

/// The recorded streets in `file`.
fn streets(file: &std::path::Path) -> Result<Streets> {
    let text =
        std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    Streets::parse(&text).map_err(|error| anyhow::anyhow!("reading {}: {error}", file.display()))
}

/// Why a server did not take a bot, in words that say what to do.
fn refused(error: Error) -> anyhow::Error {
    match error {
        Error::Ticket | Error::Launcher => anyhow::anyhow!(
            "the server lets in signed-in players only: bots join a development server (development = true under [server] in its server.toml, without a license key)"
        ),
        Error::Key => anyhow::anyhow!("the server asks for a join key, which bots do not have"),
        Error::Full => anyhow::anyhow!("the server is full"),
        Error::Version => anyhow::anyhow!(
            "the server speaks another protocol: run the bot from the same build as the server"
        ),
        other => anyhow::Error::new(other).context("joining the server"),
    }
}
