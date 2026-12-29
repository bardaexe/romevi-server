// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `[database]` in server.toml: which database the resources' tables are in and how it is
//! reached. The password is read from secrets.toml alone.

use crate::config::{Password, Setting, Takes, Value, place, shown};
use anyhow::{Context, bail};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

const TABLE: &str = "database";
/// The most connections to one database.
const MAX_CONNECTIONS: u64 = 32;
const DEFAULT_CONNECTIONS: u64 = 4;
/// The shortest and the longest time a statement may be given, in milliseconds.
const TIMEOUT_MS: std::ops::RangeInclusive<u64> = 100..=60_000;
const DEFAULT_TIMEOUT_MS: u64 = 2000;
const DEFAULT_HOST: &str = "127.0.0.1";
const DEFAULT_NAME: &str = "romevi";
const MYSQL_PORT: u16 = 3306;
const POSTGRES_PORT: u16 = 5432;

/// The settings of the resources' database, each read at the start.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::start(
        "database_type",
        place(TABLE, "type"),
        Takes::Choice(&["sqlite", "mysql", "mariadb", "postgres"]),
        Value::Word("sqlite"),
        module_path!(),
    ),
    Setting::start(
        "database_host",
        place(TABLE, "host"),
        Takes::Text,
        Value::Text(DEFAULT_HOST),
        module_path!(),
    ),
    Setting::start(
        "database_port",
        place(TABLE, "port"),
        Takes::Whole(1, 65_535, ""),
        Value::Unset,
        module_path!(),
    ),
    Setting::start(
        "database_name",
        place(TABLE, "name"),
        Takes::Text,
        Value::Text(DEFAULT_NAME),
        module_path!(),
    ),
    Setting::start(
        "database_user",
        place(TABLE, "user"),
        Takes::Text,
        Value::Text(DEFAULT_NAME),
        module_path!(),
    ),
    Setting::start(
        "database_password",
        place(TABLE, "password"),
        Takes::Text,
        Value::Unset,
        module_path!(),
    )
    .secret(),
    Setting::start(
        "database_connections",
        place(TABLE, "connections"),
        Takes::Whole(1, MAX_CONNECTIONS, " connections"),
        Value::Whole(DEFAULT_CONNECTIONS),
        module_path!(),
    ),
    Setting::start(
        "database_timeout_ms",
        place(TABLE, "timeout_ms"),
        Takes::Whole(*TIMEOUT_MS.start(), *TIMEOUT_MS.end(), " ms"),
        Value::Whole(DEFAULT_TIMEOUT_MS),
        module_path!(),
    ),
    Setting::start(
        "database_tls",
        place(TABLE, "tls"),
        Takes::Choice(&["auto", "on", "off"]),
        Value::Word("auto"),
        module_path!(),
    ),
    Setting::start(
        "database_ca_file",
        place(TABLE, "ca_file"),
        Takes::Text,
        Value::Unset,
        module_path!(),
    ),
];

/// Which database it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Sqlite,
    /// MySQL and MariaDB.
    Mysql,
    Postgres,
}

impl Kind {
    /// Its word, as `Database.GetType` gives it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Mysql => "mysql",
            Self::Postgres => "postgres",
        }
    }
}

/// Whether the connection is encrypted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tls {
    /// Unless the database is on this PC or in its own network.
    Auto,
    On,
    Off,
}

/// The resources' database as the settings describe it.
#[derive(Clone, Debug)]
pub struct Options {
    pub kind: Kind,
    /// `db/framework.sqlite`: the tables with SQLite, and `Storage` whatever `kind` is.
    pub file: PathBuf,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) name: String,
    pub(crate) user: String,
    pub(crate) password: Option<Password>,
    pub(crate) connections: usize,
    /// How long a statement (or a transaction's statements together) may take.
    pub(crate) limit: Duration,
    pub(crate) tls: Tls,
    pub(crate) ca_file: Option<PathBuf>,
}

impl Options {
    /// SQLite in `file`, as without any setting.
    pub fn sqlite(file: &Path) -> Self {
        Self {
            kind: Kind::Sqlite,
            file: file.to_owned(),
            host: DEFAULT_HOST.to_owned(),
            port: 0,
            name: DEFAULT_NAME.to_owned(),
            user: DEFAULT_NAME.to_owned(),
            password: None,
            connections: 1,
            limit: Duration::from_millis(DEFAULT_TIMEOUT_MS),
            tls: Tls::Auto,
            ca_file: None,
        }
    }

    /// What server.toml (`variables`) and secrets.toml (`password`) say; paths are seen from
    /// `folder`, the server's.
    pub fn read(
        variables: &[(String, String)],
        password: Option<Password>,
        (folder, file): (&Path, &Path),
    ) -> anyhow::Result<Self> {
        let text = |name: &str| {
            variables
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.trim())
                .filter(|value| !value.is_empty())
        };
        let whole = |name: &str| text(name).and_then(|value| value.parse::<u64>().ok());
        let word = |name: &str| text(name).map(str::to_ascii_lowercase);
        let limit = whole("database_timeout_ms").unwrap_or(DEFAULT_TIMEOUT_MS);
        let mut options = Self {
            limit: Duration::from_millis(limit.clamp(*TIMEOUT_MS.start(), *TIMEOUT_MS.end())),
            ..Self::sqlite(file)
        };
        (options.kind, options.port) = match word("database_type").as_deref() {
            Some("mysql" | "mariadb") => (Kind::Mysql, MYSQL_PORT),
            Some("postgres") => (Kind::Postgres, POSTGRES_PORT),
            _ => return Ok(options),
        };
        if let Some(port) = whole("database_port") {
            options.port = u16::try_from(port).context("port under [database]")?;
        }
        for (setting, place) in [
            ("database_host", &mut options.host),
            ("database_name", &mut options.name),
            ("database_user", &mut options.user),
        ] {
            if let Some(value) = text(setting) {
                value.clone_into(place);
            }
        }
        if options.host.contains(['/', '@', ' ']) || options.host.contains("://") {
            bail!(
                "host under [database] takes the database's address alone, such as \"db.example.com\"; the port, the name and the user have keys of their own"
            );
        }
        options.password = password;
        let connections = whole("database_connections").unwrap_or(DEFAULT_CONNECTIONS);
        options.connections = usize::try_from(connections.clamp(1, MAX_CONNECTIONS))?;
        options.tls = match word("database_tls").as_deref() {
            Some("on") => Tls::On,
            Some("off") => Tls::Off,
            _ => Tls::Auto,
        };
        options.ca_file = text("database_ca_file").map(|file| folder.join(file));
        Ok(options)
    }

    /// Where the tables are, as the console says it; never the password.
    pub fn place(&self) -> String {
        match self.kind {
            Kind::Sqlite => format!("SQLite in {}", shown(&self.file)),
            kind => format!(
                "{} at {}:{}, database {}, user {}",
                kind.word(),
                self.host,
                self.port,
                self.name,
                self.user
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pairs: &[(&str, &str)]) -> anyhow::Result<Options> {
        let pairs: Vec<_> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        let password = Some(Password::new("hunter2"));
        Options::read(&pairs, password, (Path::new("srv"), Path::new("f.sqlite")))
    }

    #[test]
    fn nothing_set_is_sqlite_and_the_rest_has_defaults() {
        let options = read(&[("database_host", "ignored")]).unwrap();
        assert_eq!((options.kind, options.connections), (Kind::Sqlite, 1));
        let options = read(&[("database_type", "mariadb")]).unwrap();
        assert_eq!((options.kind, options.port), (Kind::Mysql, 3306));
        assert_eq!(
            options.place(),
            "mysql at 127.0.0.1:3306, database romevi, user romevi"
        );
        let options = read(&[
            ("database_type", "postgres"),
            ("database_port", "6000"),
            ("database_ca_file", "ca.pem"),
        ])
        .unwrap();
        assert_eq!((options.kind, options.port), (Kind::Postgres, 6000));
        assert_eq!(options.ca_file, Some(Path::new("srv").join("ca.pem")));
    }

    #[test]
    fn an_address_with_more_than_the_host_is_refused_and_the_password_is_never_shown() {
        let wrong = [
            ("database_type", "mysql"),
            ("database_host", "mysql://a:b@c/d"),
        ];
        assert!(read(&wrong).unwrap_err().to_string().contains("host"));
        let options = read(&[("database_type", "mysql")]).unwrap();
        assert!(!format!("{options:?}").contains("hunter2"));
    }
}
