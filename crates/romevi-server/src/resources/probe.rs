// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Resources started alone for the reference (`crate::reference`): each example started, ticked and
//! stopped, and what a server script sees.

use super::{Assets, host};
use crate::app::Hub;
use std::{path::PathBuf, sync::Weak, time::Duration};

/// How long one tick of a probed resource may run.
const TICK_BUDGET: Duration = Duration::from_millis(100);

/// Start each resource of `names` in `root` alone, as the server starts resources, with `world`'s
/// entity functions; tick it once and stop it (`crate::reference::start_scripts`). For each, none
/// when it started, ran its first tick and stopped without an error, or what went wrong.
pub(crate) fn try_resources(
    root: PathBuf,
    database: PathBuf,
    world: Weak<Hub>,
    names: &[String],
) -> anyhow::Result<Vec<Option<String>>> {
    let mut host = host::Host::with_assets(root, database, Vec::new(), Assets::new(), Some(world))?;
    let mut results = Vec::with_capacity(names.len());
    for (at, name) in names.iter().enumerate() {
        host.runtime.errors.clear();
        if let Err(error) = host.console(&format!("start {name}")) {
            results.push(Some(format!("{error:#}")));
            continue;
        }
        // A top level that waits goes on in the next tick.
        let now = Duration::from_secs(at as u64 + 1);
        host.runtime.tick(now, TICK_BUDGET);
        host.outgoing();
        let stopped = host.console(&format!("stop {name}"));
        let mut errors: Vec<String> = host.runtime.errors.drain(..).collect();
        if let Err(error) = stopped {
            errors.push(format!("{error:#}"));
        }
        results.push((!errors.is_empty()).then(|| errors.join("\n")));
    }
    Ok(results)
}

/// What a server script sees (`crate::reference`): the globals of the resource `probe` in `root`,
/// started as the server starts resources, with `world`'s entity functions, and the classes its
/// class helper recorded.
pub(crate) fn surface(
    root: PathBuf,
    database: PathBuf,
    world: Weak<Hub>,
) -> anyhow::Result<(
    Vec<romevi_script::surface::Global>,
    Vec<romevi_script::surface::ClassRecord>,
)> {
    let probe = romevi_script::surface::PROBE.to_owned();
    let mut host = host::Host::with_assets(
        root,
        database,
        vec![probe.clone()],
        Assets::new(),
        Some(world),
    )?;
    if let Some((_, why)) = host.failed.first() {
        anyhow::bail!("the probe resource did not start: {why}");
    }
    let globals = host
        .runtime
        .surface(&probe)
        .ok_or_else(|| anyhow::anyhow!("the probe resource is not running"))?
        .map_err(|error| anyhow::anyhow!("{error}"));
    let classes = host
        .runtime
        .records(&probe)
        .ok_or_else(|| anyhow::anyhow!("the probe resource is not running"))?
        .map_err(|error| anyhow::anyhow!("{error}"));
    host.stop_all();
    Ok((globals?, classes?))
}
