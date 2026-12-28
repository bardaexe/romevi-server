// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The weather-plan primitives of `Bucket` (`bucket:SetWeatherPlan`, `GetWeatherForecast`): the
//! class checks the steps' shapes; the server checks a plan's limits and counts it on the
//! bucket's clock (`crate::world::routing::Plan`).
//!
//! - `P.bucketSetWeatherPlan(number, weathers, hours)`: the steps as two lists of the same
//!   length (empty ends the plan); `true`, or `false, why` when the server refused.
//! - `P.bucketForecast(number, ahead)`: a list of `{ weather, startsIn, hours? }`, in game hours.
use std::sync::Weak;

use romevi_script::mlua::{self, Lua, Table};

use crate::app::Hub;
use crate::world::routing::{Outlook, Step};

use super::done;
use crate::resources::api::entity::server;

pub(in crate::resources) fn primitives(
    lua: &Lua,
    primitives: &Table,
    world: &Weak<Hub>,
) -> mlua::Result<()> {
    let hub = world.clone();
    primitives.set(
        "bucketSetWeatherPlan",
        lua.create_function(
            move |_, (number, weathers, hours): (u32, Vec<u32>, Vec<f64>)| {
                let steps = weathers
                    .into_iter()
                    .zip(hours)
                    .map(|(weather, hours)| Step { weather, hours })
                    .collect();
                Ok(done(server(&hub)?.set_bucket_weather_plan(number, steps)))
            },
        )?,
    )?;
    let hub = world.clone();
    primitives.set(
        "bucketForecast",
        lua.create_function(move |lua, (number, ahead): (u32, Option<f64>)| {
            let forecast = server(&hub)?.bucket_forecast(number, ahead);
            forecast
                .into_iter()
                .map(|outlook| entry(lua, outlook))
                .collect::<mlua::Result<Vec<Table>>>()
        })?,
    )?;
    Ok(())
}

/// One entry of a forecast as the class gives it.
fn entry(lua: &Lua, outlook: Outlook) -> mlua::Result<Table> {
    let entry = lua.create_table()?;
    entry.set("weather", outlook.weather)?;
    entry.set("startsIn", outlook.starts_in)?;
    entry.set("hours", outlook.hours)?;
    Ok(entry)
}
