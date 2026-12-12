//! The server's page in the server list, from server.cfg. Everything is optional:
//!
//! ```text
//! set sv_description "Free roam with friends."
//! set sv_tags "freeroam, racing"
//! set sv_region "DE"                     # the country, as its ISO 3166-1 two-letter code
//! set sv_icon "page/icon.png"            # square: the server's logo, shown in the list
//! set sv_banner "page/banner.jpg"        # 3:1, across the top of the page
//! sets Discord "https://discord.gg/..."  # up to 12 details, shown as label and value
//! ```
//!
//! The portal holds every field to the same rules and draws pictures again at fixed sizes; the
//! checks here only report a mistake at startup instead of from the portal.
use anyhow::{bail, Context};
use std::path::{Path, PathBuf};

/// The countries a server can name (`set sv_region`): ISO 3166-1 alpha-2, and XK (Kosovo). The
/// portal holds the same list and shows each with its flag.
#[rustfmt::skip]
pub const COUNTRIES: &[&str] = &[
    "AD", "AE", "AF", "AG", "AI", "AL", "AM", "AO", "AQ", "AR", "AS", "AT", "AU", "AW", "AX", "AZ", "BA", "BB", "BD", "BE",
    "BF", "BG", "BH", "BI", "BJ", "BL", "BM", "BN", "BO", "BQ", "BR", "BS", "BT", "BV", "BW", "BY", "BZ", "CA", "CC", "CD",
    "CF", "CG", "CH", "CI", "CK", "CL", "CM", "CN", "CO", "CR", "CU", "CV", "CW", "CX", "CY", "CZ", "DE", "DJ", "DK", "DM",
    "DO", "DZ", "EC", "EE", "EG", "EH", "ER", "ES", "ET", "FI", "FJ", "FK", "FM", "FO", "FR", "GA", "GB", "GD", "GE", "GF",
    "GG", "GH", "GI", "GL", "GM", "GN", "GP", "GQ", "GR", "GS", "GT", "GU", "GW", "GY", "HK", "HM", "HN", "HR", "HT", "HU",
    "ID", "IE", "IL", "IM", "IN", "IO", "IQ", "IR", "IS", "IT", "JE", "JM", "JO", "JP", "KE", "KG", "KH", "KI", "KM", "KN",
    "KP", "KR", "KW", "KY", "KZ", "LA", "LB", "LC", "LI", "LK", "LR", "LS", "LT", "LU", "LV", "LY", "MA", "MC", "MD", "ME",
    "MF", "MG", "MH", "MK", "ML", "MM", "MN", "MO", "MP", "MQ", "MR", "MS", "MT", "MU", "MV", "MW", "MX", "MY", "MZ", "NA",
    "NC", "NE", "NF", "NG", "NI", "NL", "NO", "NP", "NR", "NU", "NZ", "OM", "PA", "PE", "PF", "PG", "PH", "PK", "PL", "PM",
    "PN", "PR", "PS", "PT", "PW", "PY", "QA", "RE", "RO", "RS", "RU", "RW", "SA", "SB", "SC", "SD", "SE", "SG", "SH", "SI",
    "SJ", "SK", "SL", "SM", "SN", "SO", "SR", "SS", "ST", "SV", "SX", "SY", "SZ", "TC", "TD", "TF", "TG", "TH", "TJ", "TK",
    "TL", "TM", "TN", "TO", "TR", "TT", "TV", "TW", "TZ", "UA", "UG", "UM", "US", "UY", "UZ", "VA", "VC", "VE", "VG", "VI",
    "VN", "VU", "WF", "WS", "XK", "YE", "YT", "ZA", "ZM", "ZW",
];
/// The page's pictures, as the portal names them: the logo (icon) and the banner.
pub const PICTURES: [&str; 2] = ["icon", "banner"];
const MAX_PICTURE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_DETAILS: usize = 12;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Page {
    pub description: String,
    pub tags: Vec<String>,
    pub region: String,
    /// Label and value, in server.cfg order.
    pub details: Vec<(String, String)>,
    /// A picture's name ([`PICTURES`]) and its file.
    pub pictures: Vec<(&'static str, PathBuf)>,
}

/// Characters that change how the text around them reads (direction overrides, invisible
/// marks): the portal refuses them in anything shown to players.
pub(super) fn deceptive(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{061c}')
}

fn shown(what: &str, value: &str, min: usize, max: usize) -> anyhow::Result<String> {
    let value = value.trim();
    let count = value.chars().count();
    if count < min || count > max {
        bail!("{what} must be {min} to {max} characters");
    }
    if value.chars().any(|c| c.is_control() || deceptive(c)) {
        bail!("{what} has a control, invisible or direction-changing character");
    }
    Ok(value.to_owned())
}

impl Page {
    pub(super) fn description(&mut self, value: &str) -> anyhow::Result<()> {
        self.description = shown("sv_description", value, 0, 500)?;
        Ok(())
    }

    pub(super) fn tags(&mut self, value: &str) -> anyhow::Result<()> {
        let mut tags = Vec::new();
        for tag in value.split([',', ' ']).map(str::trim).filter(|t| !t.is_empty()) {
            let tag = tag.to_ascii_lowercase();
            if tag.len() > 24 || !tag.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
                bail!("a tag is 1 to 24 letters, digits or dashes");
            }
            if !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        if tags.len() > 8 {
            bail!("at most 8 tags");
        }
        self.tags = tags;
        Ok(())
    }

    pub(super) fn region(&mut self, value: &str) -> anyhow::Result<()> {
        let region = value.trim().to_ascii_uppercase();
        if !region.is_empty() && !COUNTRIES.contains(&region.as_str()) {
            bail!("sv_region must be a country's two-letter code (ISO 3166-1), such as US, DE or BR; {value:?} is not one");
        }
        self.region = region;
        Ok(())
    }

    pub(super) fn detail(&mut self, label: &str, value: &str) -> anyhow::Result<()> {
        let label = shown("a detail's label", label, 1, 32)?;
        let value = shown("a detail's value", value, 1, 200)?;
        if let Some(known) = self.details.iter_mut().find(|(l, _)| l.eq_ignore_ascii_case(&label)) {
            known.1 = value;
            return Ok(());
        }
        if self.details.len() >= MAX_DETAILS {
            bail!("at most {MAX_DETAILS} sets details");
        }
        self.details.push((label, value));
        Ok(())
    }

    /// A picture file beside server.cfg (or in a folder under it). Empty: none.
    pub(super) fn picture(&mut self, root: &Path, kind: &str, value: &str) -> anyhow::Result<()> {
        let kind = PICTURES.into_iter().find(|k| *k == kind).context("unknown picture")?;
        self.pictures.retain(|(k, _)| *k != kind);
        if value.is_empty() {
            return Ok(());
        }
        let path = root.join(value).canonicalize().with_context(|| format!("sv_{kind}: no file at {value}"))?;
        if !path.starts_with(root) {
            bail!("sv_{kind} must be a file in the server's folder");
        }
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") {
            bail!("sv_{kind} must be a PNG, JPEG, WebP or GIF");
        }
        if std::fs::metadata(&path)?.len() > MAX_PICTURE_BYTES {
            bail!("sv_{kind} is larger than 4 MB");
        }
        self.pictures.push((kind, path));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_fields_are_checked() {
        let mut page = Page::default();
        page.tags("Freeroam, racing racing").unwrap();
        assert_eq!(page.tags, ["freeroam", "racing"]);
        assert!(page.tags("<script>").is_err());
        page.region(" de ").unwrap();
        assert_eq!(page.region, "DE");
        page.region("XK").unwrap();
        assert!(page.region("eu-west").is_err());
        assert!(page.region("EU").is_err());
        assert!(page.region("ZZ").is_err());
        page.region("").unwrap();
        assert_eq!(page.region, "");
        assert_eq!(COUNTRIES.len(), 250);
        assert!(page.description(&"x".repeat(501)).is_err());
        assert!(page.description("innocent\u{202e}txt.exe").is_err());
        page.detail("Discord", "https://discord.gg/a").unwrap();
        page.detail("discord", "https://discord.gg/b").unwrap();
        assert_eq!(page.details, [("Discord".to_owned(), "https://discord.gg/b".to_owned())]);
        for i in 1..MAX_DETAILS {
            page.detail(&format!("Detail {i}"), "value").unwrap();
        }
        assert!(page.detail("One more", "value").is_err());
    }

    #[test]
    fn pictures_stay_in_the_server_folder() {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let root = std::env::temp_dir().join(format!("romevi-page-{}", u64::from_le_bytes(random)));
        std::fs::create_dir_all(root.join("page")).unwrap();
        let root = root.canonicalize().unwrap();
        std::fs::write(root.join("page/icon.png"), b"png").unwrap();
        std::fs::write(root.join("notes.txt"), b"text").unwrap();
        let mut page = Page::default();
        page.picture(&root, "icon", "page/icon.png").unwrap();
        assert_eq!(page.pictures, [("icon", root.join("page").join("icon.png"))]);
        assert!(page.picture(&root, "banner", "missing.jpg").is_err());
        assert!(page.picture(&root, "thumbnail", "page/icon.png").is_err());
        assert!(page.picture(&root, "banner", "notes.txt").is_err());
        assert!(page.picture(&root.join("page"), "banner", "../notes.txt").is_err());
        page.picture(&root, "icon", "").unwrap();
        assert!(page.pictures.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}
