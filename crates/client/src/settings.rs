//! What the framework's parts read from the environment, decided once at attach.
//!
//! The launcher sets `ROMEVI_*`; the shared session, Lua and voice crates read `DARNER_*`. Each
//! feature switch is taken from its `ROMEVI_` name, or else its default. Local voice settings may
//! also come from `client-settings.json` in the ROME VI home folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Feature switches and their defaults.
pub const SWITCHES: [(&str, &str); 9] = [
    ("COOP_GUEST_ACTORS", "1"),
    ("COOP_FULL_PED", "1"),
    ("COOP_SCRIPT_THREAD", "1"),
    ("COOP_WALK", "1"),
    ("COMPANION_INTERACTION", "1"),
    ("PROXIMITY_VOICE", "1"),
    ("COMPANION_VOICE", "1"),
    ("SCRIPTS", "1"),
    ("SHARED_WORLD_PEDS", "0"),
];

/// Passed through when the launcher sets them.
const PASSED: [&str; 2] = ["COMPANION_NAME", "COMPANION_TASK_FILE"];

/// Local voice settings `client-settings.json` may hold.
pub const VOICE: [&str; 6] = ["ASR_MODEL", "ASR_PYTHON", "TTS_PYTHON", "TTS_REFERENCE", "TTS_REFERENCE_TEXT_FILE", "TTS_ROOT"];

/// The Lua runtime the framework loads, beside this DLL.
pub const LUA_PLUGIN: &str = "romevi-lua.dll";
pub const SETTINGS_FILE: &str = "client-settings.json";
const SETTINGS_LIMIT: u64 = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{SETTINGS_FILE} is larger than {SETTINGS_LIMIT} bytes")]
    TooLarge,
    #[error("{SETTINGS_FILE} could not be read: {0}")]
    Read(#[from] std::io::Error),
    #[error("{SETTINGS_FILE} is not a JSON object of strings: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{SETTINGS_FILE} has an unsupported setting: {0}")]
    Unsupported(String),
}

/// The `DARNER_*` values to set, from the launcher's environment (`get`), the voice settings file,
/// the home folder and this DLL's folder.
pub fn resolve(
    get: impl Fn(&str) -> Option<String>,
    voice: &BTreeMap<String, String>,
    home: Option<&Path>,
    dll_dir: Option<&Path>,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (name, default) in SWITCHES {
        let value = get(&format!("ROMEVI_{name}")).filter(|v| v == "0" || v == "1").unwrap_or_else(|| default.into());
        out.insert(format!("DARNER_{name}"), value);
    }
    for name in PASSED {
        if let Some(value) = get(&format!("ROMEVI_{name}")) {
            out.insert(format!("DARNER_{name}"), value);
        }
    }
    for name in VOICE {
        // The launcher's environment wins over the file.
        if let Some(value) = get(&format!("ROMEVI_{name}")).or_else(|| voice.get(&format!("ROMEVI_{name}")).cloned()) {
            out.insert(format!("DARNER_{name}"), value);
        }
    }
    if let Some(home) = home {
        out.insert("DARNER_HOME".into(), home.display().to_string());
    }
    if let Some(dir) = dll_dir {
        out.insert("DARNER_SCRIPT_PLUGIN".into(), dir.join(LUA_PLUGIN).display().to_string());
    }
    out
}

/// Read the voice settings from `home`: a JSON object of `ROMEVI_<voice setting>` strings. A
/// missing file is no settings.
pub fn voice_settings(home: &Path) -> Result<BTreeMap<String, String>, Error> {
    let path = home.join(SETTINGS_FILE);
    match std::fs::metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(error.into()),
        Ok(meta) if meta.len() > SETTINGS_LIMIT => return Err(Error::TooLarge),
        Ok(_) => {}
    }
    parse_voice(&std::fs::read_to_string(path)?)
}

pub fn parse_voice(text: &str) -> Result<BTreeMap<String, String>, Error> {
    let values: BTreeMap<String, String> = serde_json::from_str(text)?;
    for key in values.keys() {
        let known = key.strip_prefix("ROMEVI_").is_some_and(|name| VOICE.contains(&name));
        if !known {
            return Err(Error::Unsupported(key.clone()));
        }
    }
    Ok(values)
}

/// The ROME VI home folder the launcher passes.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("ROMEVI_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_default_and_follow_the_launcher() {
        let env = |name: &str| match name {
            "ROMEVI_COOP_WALK" => Some("0".to_string()),
            "ROMEVI_SCRIPTS" => Some("yes".to_string()), // not 0/1: the default stays
            "ROMEVI_COMPANION_NAME" => Some("Ana".to_string()),
            _ => None,
        };
        let out = resolve(env, &BTreeMap::new(), Some(Path::new("C:/home")), Some(Path::new("C:/fw")));
        assert_eq!(out["DARNER_COOP_WALK"], "0");
        assert_eq!(out["DARNER_SCRIPTS"], "1");
        assert_eq!(out["DARNER_SHARED_WORLD_PEDS"], "0");
        assert_eq!(out["DARNER_COMPANION_NAME"], "Ana");
        assert!(!out.contains_key("DARNER_COMPANION_TASK_FILE"));
        assert_eq!(out["DARNER_HOME"], "C:/home");
        assert!(out["DARNER_SCRIPT_PLUGIN"].ends_with(LUA_PLUGIN));
    }

    #[test]
    fn voice_settings_take_only_known_keys_and_the_environment_wins() {
        let voice = parse_voice(r#"{"ROMEVI_TTS_ROOT":"D:/tts","ROMEVI_ASR_MODEL":"D:/m"}"#).unwrap();
        let env = |name: &str| (name == "ROMEVI_ASR_MODEL").then(|| "E:/m".to_string());
        let out = resolve(env, &voice, None, None);
        assert_eq!(out["DARNER_TTS_ROOT"], "D:/tts");
        assert_eq!(out["DARNER_ASR_MODEL"], "E:/m");
        assert!(matches!(parse_voice(r#"{"ROMEVI_CLIENT_DLL":"x"}"#), Err(Error::Unsupported(_))));
        assert!(parse_voice(r#"{"ROMEVI_TTS_ROOT":1}"#).is_err());
    }
}
