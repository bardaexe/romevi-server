// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The stock phone under a DUI on the phone's screen (`dui:SetPhoneApp`, `dui:OpenPhoneApp`):
//! one stock app kept selected under the page, which the player's next launch opens once the
//! function lets it. Only the DUI on the phone's screen changes it; it goes when that DUI leaves
//! the screen. What goes out are [`Page::DuiPhoneApp`] and [`Page::DuiPhoneOpen`].

use super::*;
use romevi_session::phone::STOCK_APPS;

/// Why `app` is not a stock app ROME VI names, or nothing.
fn unknown_app(app: Option<&str>) -> Option<String> {
    let app = app?;
    (!STOCK_APPS.contains(&app)).then(|| {
        format!(
            "'{app}' is not a stock app of the phone: one of {}",
            STOCK_APPS.join(", ")
        )
    })
}

/// `duiPhoneApp(id, app)` and `duiPhoneOpen(id)` for resource `name`. Each raises with why.
pub(super) fn install(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    shared: &Arc<Mutex<Shared>>,
    duis: &Arc<Mutex<Duis>>,
    name: &str,
) -> mlua::Result<()> {
    let (out, registry, owner) = (Arc::clone(shared), Arc::clone(duis), name.to_owned());
    primitives.set(
        "duiPhoneApp",
        lua.create_function(move |_, (id, app): (u32, Option<String>)| {
            let refused = |why: String| mlua::Error::runtime(format!("dui:SetPhoneApp: {why}"));
            if let Some(why) = unknown_app(app.as_deref()) {
                return Err(refused(why));
            }
            locked(&registry)?
                .holds_phone(&owner, id)
                .map_err(refused)?;
            say(&out, Page::DuiPhoneApp { id, app })
        })?,
    )?;
    let (out, registry, owner) = (Arc::clone(shared), Arc::clone(duis), name.to_owned());
    primitives.set(
        "duiPhoneOpen",
        lua.create_function(move |_, id: u32| {
            locked(&registry)?
                .holds_phone(&owner, id)
                .map_err(|why| mlua::Error::runtime(format!("dui:OpenPhoneApp: {why}")))?;
            say(&out, Page::DuiPhoneOpen { id })
        })?,
    )
}

#[cfg(test)]
mod tests {
    use super::unknown_app;

    #[test]
    fn only_a_stock_app_can_be_kept_under_the_page() {
        assert_eq!(unknown_app(Some("camera")), None);
        assert_eq!(unknown_app(None), None);
        assert!(unknown_app(Some("bank")).unwrap().contains("camera"));
    }
}
