// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `profiler`: what each resource costs, and recordings of the functions they run.
use super::super::paint::{DIM, YELLOW, done, fail, heading, paint, say};
use crate::{
    app::{
        Hub,
        profiling::{FOLDER, ProfileStatus, ResourceFigures},
    },
    config::{Command, Param, Runs, Table},
};
use romevi_script::ParamKind;

/// Where `help` lists it.
const GROUP: &str = "Resources";
/// Microseconds in a millisecond.
const MICROS_PER_MILLI: f64 = 1000.0;
/// Bytes in a megabyte and in a kilobyte, as the table counts them.
const MEGABYTE: f64 = 1_000_000.0;
const KILOBYTE: f64 = 1000.0;
/// The columns of the table after the name: their titles, each as wide as its column.
const TITLES: &str = "  script ms/s  turn avg/max µs  memory MB  events in/out  net kB/s out/in    db /s  timers  threads";
/// The narrowest the name's column gets.
const NAME_COLUMN: usize = 12;

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[Command {
        name: "profiler",
        aliases: &[],
        group: GROUP,
        help: "What each resource costs now; start and stop record the functions they run, into a file for speedscope.app",
        params: &[
            Param::choice(
                "action",
                &["start", "stop"],
                true,
                "start or stop a recording; without one, the table",
            ),
            Param::new(
                "resource",
                ParamKind::String,
                true,
                "Record this resource only; without one, all that run",
            ),
            Param::new(
                "seconds",
                ParamKind::Integer,
                true,
                "How long, 1 to 300; 30 when not given",
            ),
        ],
        runs: Runs::Here,
    }],
};

pub(super) fn profiler(shared: &Hub, args: &[&str]) {
    match args {
        [] => table(shared),
        ["stop"] => match shared.profile_stop() {
            // A resource asked: its own thread ends the recording next.
            Ok(status) if status.running => done("the recording ends now"),
            Ok(status) => summary(&status),
            Err(why) => fail(&why),
        },
        ["start", rest @ ..] => match wanted(rest) {
            Ok((resource, seconds)) => match shared.profile_start(resource, seconds) {
                Ok(status) => done(&format!(
                    "recording {} for {} seconds; `profiler stop` ends it sooner",
                    status.resource.as_deref().unwrap_or("every resource"),
                    status.seconds
                )),
                Err(why) => fail(&why),
            },
            Err(why) => fail(&why),
        },
        _ => fail("profiler, profiler start [resource] [seconds], or profiler stop"),
    }
}

/// The resource and the seconds after `start`: either may be left out.
fn wanted(args: &[&str]) -> Result<(Option<String>, Option<u32>), String> {
    let seconds = |word: &str| {
        word.parse::<u32>()
            .map_err(|_| format!("{word} is no number of seconds"))
    };
    match args {
        [] => Ok((None, None)),
        [one] => Ok(match one.parse::<u32>() {
            Ok(seconds) => (None, Some(seconds)),
            Err(_) => (Some((*one).to_owned()), None),
        }),
        [resource, length] => Ok((Some((*resource).to_owned()), Some(seconds(length)?))),
        _ => Err("profiler start [resource] [seconds]".to_owned()),
    }
}

/// The resources' figures, the busiest first, and the recording under way or the last one.
fn table(shared: &Hub) {
    let figures = shared.resource_figures();
    if figures.resources.is_empty() {
        say("No figures yet: they come once a resource has run for two seconds.");
    } else {
        let mut list: Vec<&ResourceFigures> = figures.resources.iter().collect();
        list.sort_by_key(|figures| std::cmp::Reverse(figures.script_micros_per_second));
        let width = list
            .iter()
            .map(|figures| figures.name.chars().count())
            .max()
            .unwrap_or_default()
            .max(NAME_COLUMN);
        heading(&format!("  {:width$}{TITLES}", "resource"));
        for figures in list {
            say(&row(figures, width));
        }
        say(&paint(
            DIM,
            &format!(
                "  over {:.1} s and {} turns of the resources' thread",
                figures.seconds, figures.turns
            ),
        ));
    }
    let status = shared.profile_status();
    if status.running {
        say(&paint(
            YELLOW,
            &format!(
                "  recording {}",
                status.resource.as_deref().unwrap_or("every resource")
            ),
        ));
    } else if !status.summary.is_empty() || status.error.is_some() {
        summary(&status);
    }
}

/// One resource's line of the table, under [`TITLES`].
#[allow(
    clippy::cast_precision_loss,
    reason = "shown with one decimal: the digits past 2^53 do not matter"
)]
fn row(figures: &ResourceFigures, width: usize) -> String {
    let pair = |a: String, b: String| format!("{a}/{b}");
    format!(
        "  {:width$}  {:>11.1}  {:>15}  {:>9.1}  {:>13}  {:>15}  {:>7.1}  {:>6}  {:>7}",
        figures.name,
        figures.script_micros_per_second as f64 / MICROS_PER_MILLI,
        pair(
            figures.turn_average_micros.to_string(),
            figures.turn_longest_micros.to_string()
        ),
        figures.memory_bytes as f64 / MEGABYTE,
        pair(
            format!("{:.1}", figures.events_in_per_second),
            format!("{:.1}", figures.events_out_per_second)
        ),
        pair(
            format!("{:.1}", figures.sent_bytes_per_second as f64 / KILOBYTE),
            format!("{:.1}", figures.received_bytes_per_second as f64 / KILOBYTE)
        ),
        figures.database_calls_per_second,
        figures.timers,
        figures.waiting_threads,
    )
}

/// What the last recording showed.
fn summary(status: &ProfileStatus) {
    heading("  The last recording: the functions that ran longest themselves");
    for line in lines(status) {
        say(&line);
    }
    match (&status.file, &status.error) {
        (_, Some(why)) => fail(why),
        (Some(file), None) => say(&paint(
            DIM,
            &format!("  {FOLDER}/{file}: open it with speedscope.app"),
        )),
        (None, None) => say(&paint(DIM, "  its file is being written; the log names it")),
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "shown with one decimal: the digits past 2^53 do not matter"
)]
fn lines(status: &ProfileStatus) -> Vec<String> {
    status
        .summary
        .iter()
        .map(|cost| {
            let place = match (cost.file.as_str(), cost.line) {
                ("", _) => "the server's own".to_owned(),
                (file, 0) => file.to_owned(),
                (file, line) => format!("{file}:{line}"),
            };
            format!(
                "  {:>10.1} ms {:>9} calls  {} · {} ({place})",
                cost.own_micros as f64 / MICROS_PER_MILLI,
                cost.calls,
                cost.resource,
                cost.function
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_takes_a_resource_a_length_both_or_neither() {
        assert_eq!(wanted(&[]), Ok((None, None)));
        assert_eq!(wanted(&["60"]), Ok((None, Some(60))));
        assert_eq!(wanted(&["bank"]), Ok((Some("bank".into()), None)));
        assert_eq!(wanted(&["bank", "10"]), Ok((Some("bank".into()), Some(10))));
        assert!(wanted(&["bank", "long"]).is_err());
        assert!(wanted(&["bank", "10", "20"]).is_err());
    }

    #[test]
    fn a_row_ends_under_its_titles() {
        let figures = ResourceFigures {
            name: "bank".into(),
            script_micros_per_second: 1_234,
            memory_bytes: 2_500_000,
            ..ResourceFigures::default()
        };
        let row = row(&figures, NAME_COLUMN);
        assert_eq!(
            row.chars().count(),
            2 + NAME_COLUMN + TITLES.chars().count(),
            "{row}"
        );
        assert!(row.contains("1.2") && row.contains("2.5"));
    }
}
