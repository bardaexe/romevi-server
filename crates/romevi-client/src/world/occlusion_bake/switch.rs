// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bake's switches read: the area and the rays.
use super::probe::RayKind;
use super::store::Area;
use super::{SEE_THROUGH, SWITCH};

/// What the switches ask for: the area and the rays; none without the switch, and an error
/// for a switch that does not read.
pub(crate) fn asked(
    bake: Option<&str>,
    see_through: Option<&str>,
) -> Result<Option<(Area, RayKind)>, String> {
    let Some(bake) = bake else {
        return Ok(None);
    };
    let parts: Vec<&str> = bake.split(',').map(str::trim).collect();
    let [x0, y0, x1, y1, flags, options] = parts[..] else {
        return Err(format!(
            "{SWITCH} takes <x0>,<y0>,<x1>,<y1>,<flags>,<options>"
        ));
    };
    let metres = |text: &str| {
        text.parse::<f32>()
            .map_err(|_| format!("{SWITCH}: {text} is not a number"))
    };
    let area = Area::of(metres(x0)?, metres(y0)?, metres(x1)?, metres(y1)?)
        .ok_or_else(|| format!("{SWITCH}: the rectangle is off the map's grid"))?;
    let whole =
        |text: &str| number(text).ok_or_else(|| format!("{SWITCH}: {text} is not a whole number"));
    let see_through = see_through
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|hash| !hash.is_empty())
        .map(|hash| {
            number(hash)
                .map(|hash| hash as u32)
                .ok_or_else(|| format!("{SEE_THROUGH}: {hash} is not a hash"))
        })
        .collect::<Result<Vec<u32>, String>>()?;
    Ok(Some((
        area,
        RayKind {
            flags: whole(flags)?,
            options: whole(options)?,
            see_through,
        },
    )))
}

/// A whole number, decimal or `0x` hex.
fn number(text: &str) -> Option<i64> {
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => i64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}
