// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The orders about resources: the list, starting and stopping one, and what they cost.
use serde_json::{Value, json};

use super::parts::{Parts, not_here};
use crate::app::Hub;
use crate::app::catalog::State;
use crate::panel::order::{Order, Outcome, Refusal};

/// What may be done to a resource, in the console's words.
const ACTIONS: [&str; 3] = ["start", "stop", "restart"];

pub(super) fn answer(hub: &Hub, parts: &Parts, order: &Order) -> Outcome {
    match order.kind.as_str() {
        "resources.list" => list(hub, parts),
        "resources.run" => run(hub, order),
        kind => {
            let Some(figures) = &parts.figures else {
                return Err(not_here("the profiler"));
            };
            match kind {
                "profiler.start" => {
                    let seconds = order.args["seconds"].as_u64();
                    figures.start(
                        order.args["resource"].as_str(),
                        seconds.and_then(|seconds| u32::try_from(seconds).ok()),
                    )
                }
                "profiler.stop" => figures.stop(),
                "profiler.status" => figures.status(),
                _ => Err(Refusal::unavailable("this server does not know that order")),
            }
        }
    }
}

fn list(hub: &Hub, parts: &Parts) -> Outcome {
    let catalog = hub.console.read().unwrap_or_else(|e| e.into_inner());
    let resources: Vec<Value> = catalog
        .resources
        .iter()
        .map(|resource| {
            let (state, error) = match &resource.state {
                State::Running => ("running", None),
                State::Stopped => ("stopped", None),
                State::Failed(why) => ("failed", Some(why)),
            };
            json!({
                "name": resource.name,
                "state": state,
                "error": error,
                "from_portal": resource.from_portal,
                "category": resource.category,
                "script_micros_per_second": resource.script_time,
            })
        })
        .collect();
    let figures = parts.figures.as_ref().map(|figures| figures.now());
    Ok(json!({ "resources": resources, "figures": figures }))
}

fn run(hub: &Hub, order: &Order) -> Outcome {
    let (action, name) = (order.text("action")?, order.text("name")?);
    if !ACTIONS.contains(&action) {
        return Err(Refusal::bad("a resource is started, stopped or restarted"));
    }
    let known = {
        let catalog = hub.console.read().unwrap_or_else(|e| e.into_inner());
        catalog.resources.iter().any(|one| one.name == name)
    };
    // Only a name of the list goes into a console line.
    if !known {
        return Err(Refusal::missing(format!("there is no resource {name}")));
    }
    let service = hub
        .resources
        .get()
        .ok_or_else(|| Refusal::failed("resources are not running on this server"))?;
    if !service.console(format!("{action} {name}")) {
        return Err(Refusal::failed(
            "the resources are busy; try again in a moment",
        ));
    }
    info!(
        "admin",
        "{} asked from the portal to {action} {name}", order.by.name
    );
    Ok(json!({}))
}
