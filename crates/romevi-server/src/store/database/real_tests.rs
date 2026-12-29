// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The database on a real MySQL, MariaDB or PostgreSQL server. These tests run only when
//! `ROMEVI_TEST_DATABASE` names one, and say that they were skipped otherwise:
//!
//! ```text
//! ROMEVI_TEST_DATABASE=mysql://user:password@127.0.0.1:3306/mysql
//! ROMEVI_TEST_DATABASE=postgres://user:password@127.0.0.1:5432/postgres
//! ROMEVI_TEST_DATABASE_CA=ca.pem      (for the TLS tests: who signed its certificate)
//! ```
//!
//! The user has to be allowed to make databases: each test makes one of its own and removes it.
//! For PostgreSQL the user is to be a superuser, who may end another's connection.

use super::{bulk::Bulk, settings::Tls, *};
use crate::config::Password;
use serde_json::json;
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

const NAMED: &str = "ROMEVI_TEST_DATABASE";
const CA: &str = "ROMEVI_TEST_DATABASE_CA";
/// How long a test waits for something that comes at once on a server that is not broken.
const GIVE_UP: Duration = Duration::from_secs(60);

/// A database of a test's own on the server the environment names, removed when dropped.
pub(crate) struct Real {
    pub options: Options,
    /// The database the environment names.
    first: Options,
}

impl Real {
    /// None, and a line that says so, when the environment names no server.
    pub(crate) fn new() -> Option<Self> {
        let Ok(url) = std::env::var(NAMED) else {
            eprintln!("skipped: {NAMED} names no database");
            return None;
        };
        let first = named(&url).unwrap_or_else(|| {
            panic!("{NAMED} is mysql:// or postgres://user:password@host:port/database")
        });
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("romevi_test_{:x}", u64::from_le_bytes(random));
        let how = match first.kind {
            Kind::Mysql => " CHARACTER SET utf8mb4 COLLATE utf8mb4_bin",
            _ => "",
        };
        let mut server = Bulk::connect(&first).unwrap();
        server
            .execute(&format!("CREATE DATABASE {name}{how}"))
            .unwrap();
        let options = Options {
            name,
            ..first.clone()
        };
        Some(Self { options, first })
    }

    pub(crate) fn is_mysql(&self) -> bool {
        self.options.kind == Kind::Mysql
    }

    /// A connection that is not the pool's.
    pub(crate) fn beside(&self) -> Bulk {
        Bulk::connect(&self.options).unwrap()
    }

    /// What `sql` answers there, as text.
    pub(crate) fn texts(&self, sql: &str) -> Vec<Vec<String>> {
        self.beside().texts(sql).unwrap()
    }

    /// One of the two, by the server's kind.
    fn pick<'a>(&self, mysql: &'a str, postgres: &'a str) -> &'a str {
        if self.is_mysql() { mysql } else { postgres }
    }

    /// The connections other than the asking one that are at work on a statement with `part`
    /// in it.
    fn at_work(&self, part: &str) -> Vec<String> {
        let sql = self.pick(
            "SELECT ID FROM information_schema.PROCESSLIST WHERE ID <> CONNECTION_ID() AND DB = DATABASE() AND INFO LIKE '%PART%'",
            "SELECT pid::text FROM pg_stat_activity WHERE pid <> pg_backend_pid() AND datname = current_database() AND state = 'active' AND query LIKE '%PART%'",
        );
        let rows = self.texts(&sql.replace("PART", part));
        rows.into_iter().flatten().collect()
    }

    /// Ends a connection from outside, as a server that restarts or an administrator does.
    fn end(&self, id: &str) {
        let sql = self.pick("KILL ID", "SELECT pg_terminate_backend(ID)::text");
        self.beside().execute(&sql.replace("ID", id)).unwrap();
    }
}

impl Drop for Real {
    fn drop(&mut self) {
        let force = self.pick("", " WITH (FORCE)");
        let sql = format!("DROP DATABASE {}{force}", self.options.name);
        let dropped = Bulk::connect(&self.first).and_then(|mut server| server.execute(&sql));
        if let Err(error) = dropped {
            eprintln!("{} is left: {error:#}", self.options.name);
        }
    }
}

fn named(url: &str) -> Option<Options> {
    let (kind, rest) = url.split_once("://")?;
    let kind = match kind {
        "mysql" | "mariadb" => Kind::Mysql,
        "postgres" => Kind::Postgres,
        _ => return None,
    };
    let (login, place) = rest.rsplit_once('@')?;
    let (user, password) = login.split_once(':')?;
    let (address, name) = place.split_once('/')?;
    let (host, port) = address.rsplit_once(':')?;
    Some(Options {
        kind,
        host: host.to_owned(),
        port: port.parse().ok()?,
        name: name.to_owned(),
        user: user.to_owned(),
        password: Some(Password::new(password)),
        limit: Duration::from_secs(20),
        ..Options::sqlite(std::path::Path::new("unused"))
    })
}

fn until(what: &str, mut holds: impl FnMut() -> bool) {
    let began = Instant::now();
    while !holds() {
        assert!(began.elapsed() < GIVE_UP, "never came: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run(database: &Database, wants: Wants, sql: &str, values: Vec<Value>) -> Result<Json, Fault> {
    database.now(Job::One(wants, Statement::new(sql, values)))
}

fn plain(database: &Database, sql: &str) {
    run(database, Wants::Changed, sql, vec![]).unwrap_or_else(|why| panic!("{sql}: {why:?}"));
}

fn first(database: &Database, sql: &str) -> Json {
    run(database, Wants::First, sql, vec![]).unwrap_or_else(|why| panic!("{sql}: {why:?}"))
}

fn text(text: &str) -> Value {
    Value::Text(text.into())
}

#[test]
fn a_real_server_answers_and_a_wrong_login_is_said_at_once() {
    let Some(real) = Real::new() else { return };
    let version = asked(&real.options).unwrap().unwrap();
    println!("{version}");
    assert!(!version.contains(real.options.password.as_ref().unwrap().text()));
    let database = Database::new(real.options.clone()).unwrap();
    database.ready().unwrap();
    assert!(database.status().connected);

    let wrong_password = Options {
        password: Some(Password::new("not the password")),
        ..real.options.clone()
    };
    let no_database = Options {
        name: "romevi_test_nowhere".into(),
        ..real.options.clone()
    };
    for wrong in [wrong_password, no_database] {
        let link = pool::connect(&wrong).err().unwrap();
        assert!(link.lasting, "{}", link.why);
        let error = Database::new(wrong).unwrap().ready().unwrap_err();
        println!("{error:#}");
        assert!(!error.to_string().contains("not the password"));
    }
    a_plain_user_logs_in(&real);
    // Nobody there now may be there later.
    let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let nobody = Options {
        port,
        ..real.options.clone()
    };
    assert!(!pool::connect(&nobody).err().unwrap().lasting);
}

/// The user the guide has an owner make: it may do everything in one database and nothing else.
fn a_plain_user_logs_in(real: &Real) {
    let name = &real.options.name;
    let (make, remove) = match real.is_mysql() {
        true => (
            format!(
                "CREATE USER '{name}'@'%' IDENTIFIED BY 'its own'; GRANT ALL PRIVILEGES ON {name}.* TO '{name}'@'%'"
            ),
            format!("DROP USER '{name}'@'%'"),
        ),
        false => (
            format!(
                "CREATE USER {name} WITH PASSWORD 'its own'; GRANT ALL ON SCHEMA public TO {name}"
            ),
            format!("DROP OWNED BY {name}; DROP USER {name}"),
        ),
    };
    for sql in make.split("; ") {
        real.beside().execute(sql).unwrap();
    }
    let user = |password: &str| Options {
        user: name.clone(),
        password: Some(Password::new(password)),
        ..real.options.clone()
    };
    let database = Database::new(user("its own")).unwrap();
    plain(&database, "CREATE TABLE its_own (n INTEGER)");
    assert_eq!(first(&database, "SELECT COUNT(*) FROM its_own"), json!(0));
    let wrong = pool::connect(&user("another")).err().unwrap();
    println!("{}", wrong.why);
    assert!(wrong.lasting, "{}", wrong.why);
    drop(database);
    until("its connection ends", || {
        let sql = remove
            .split("; ")
            .try_for_each(|sql| real.beside().execute(sql));
        sql.is_ok()
    });
}

#[test]
fn a_real_connection_is_encrypted_when_it_is_to_be_and_the_certificate_is_checked() {
    let Some(real) = Real::new() else { return };
    let Some(ca) = std::env::var_os(CA) else {
        eprintln!("skipped: {CA} names no certificate");
        return;
    };
    let encrypted = |options: &Options| {
        let mut link = Bulk::connect(options)?;
        let rows = link.texts(real.pick(
            "SHOW SESSION STATUS LIKE 'Ssl_cipher'",
            "SELECT 'ssl', CASE WHEN ssl THEN cipher ELSE '' END FROM pg_stat_ssl WHERE pid = pg_backend_pid()",
        ))?;
        anyhow::Ok(!rows[0][1].is_empty())
    };
    let with = |tls: Tls, ca_file: Option<PathBuf>| Options {
        tls,
        ca_file,
        ..real.options.clone()
    };
    assert!(encrypted(&with(Tls::On, Some(ca.into()))).unwrap());
    assert!(!encrypted(&with(Tls::Off, None)).unwrap());
    let near = real.options.host == "127.0.0.1";
    if near {
        assert!(!encrypted(&with(Tls::Auto, None)).unwrap());
    }
    // Signed by nobody the server trusts.
    let link = pool::connect(&with(Tls::On, None)).err().unwrap();
    println!("{}", link.why);
    assert!(link.lasting && link.why.contains("ca_file"), "{}", link.why);
}

#[test]
fn values_go_to_a_real_server_and_come_back_as_they_were() {
    let Some(real) = Real::new() else { return };
    let database = Database::new(real.options.clone()).unwrap();
    let columns = json!([
        { "name": "id", "type": "id" },
        { "name": "whole", "type": "integer" },
        { "name": "part", "type": "number" },
        { "name": "word", "type": "text" },
        { "name": "yes", "type": "boolean" },
        { "name": "at", "type": "time" },
    ]);
    let table = tables::Table::described("kinds".into(), columns).unwrap();
    assert_eq!(database.now(Job::Create(table)), Ok(json!(true)));
    let words = "it's \"é\" \\ 🌴\n%?; -- $1";
    let moment = "2026-12-31 23:59:59";
    let insert = "INSERT INTO kinds (whole, part, word, yes, at) VALUES (?, ?, ?, ?, ?)";
    let rows = [
        vec![
            Value::Integer(i64::MAX),
            Value::Real(0.1),
            text(words),
            Value::Integer(1),
            text(moment),
        ],
        vec![
            Value::Integer(i64::MIN),
            Value::Integer(3),
            text(""),
            Value::Integer(0),
            Value::Null,
        ],
        vec![Value::Null; 5],
    ];
    for (row, id) in rows.into_iter().zip(1..) {
        assert_eq!(run(&database, Wants::Id, insert, row), Ok(json!(id)));
    }
    let read = "SELECT whole, part, word, yes, at FROM kinds ORDER BY id";
    assert_eq!(
        run(&database, Wants::Rows, read, vec![]).unwrap(),
        json!([
            { "whole": i64::MAX, "part": 0.1, "word": words, "yes": 1, "at": moment },
            { "whole": i64::MIN, "part": 3.0, "word": "", "yes": 0, "at": null },
            { "whole": null, "part": null, "word": null, "yes": null, "at": null },
        ])
    );
    let found = "SELECT id FROM kinds WHERE word = ? AND whole = ?";
    let values = vec![text(words), Value::Integer(i64::MAX)];
    assert_eq!(run(&database, Wants::First, found, values), Ok(json!(1)));
    assert_eq!(first(&database, "SELECT SUM(id) FROM kinds"), json!(6));
    assert_eq!(first(&database, "SELECT AVG(id) FROM kinds"), json!(2));
    assert_eq!(first(&database, "SELECT 'a' || 'b'"), json!("ab"));
    assert_eq!(
        first(&database, "SELECT id FROM kinds WHERE id = 99"),
        Json::Null
    );
}

#[test]
fn a_real_servers_own_types_are_read_or_refused_by_name() {
    let Some(real) = Real::new() else { return };
    let database = Database::new(real.options.clone()).unwrap();
    let cases: &[(&str, Json)] = match real.is_mysql() {
        true => &[
            ("CAST(12.50 AS DECIMAL(10, 2))", json!(12.5)),
            ("CAST(12 AS DECIMAL(10, 2))", json!(12)),
            (
                "CAST(18446744073709551615 AS UNSIGNED)",
                json!(u64::MAX as f64),
            ),
            ("DATE '2026-02-03'", json!("2026-02-03")),
            ("TIME '26:03:04'", json!("26:03:04")),
            (
                "TIMESTAMP '2026-02-03 04:05:06.7'",
                json!("2026-02-03 04:05:06.700000"),
            ),
            ("JSON_OBJECT('a', 1)", json!("{\"a\": 1}")),
            ("TRUE", json!(1)),
        ],
        false => &[
            ("12.50::numeric", json!(12.5)),
            ("12.00::numeric", json!(12)),
            ("true", json!(1)),
            ("DATE '2026-02-03'", json!("2026-02-03")),
            ("TIME '04:05:06'", json!("04:05:06")),
            (
                "TIMESTAMPTZ '2026-02-03 04:05:06.7+00'",
                json!("2026-02-03 04:05:06.700000"),
            ),
            ("'{\"a\": 1}'::jsonb", json!("{\"a\": 1}")),
            ("'{\"a\":1}'::json", json!("{\"a\":1}")),
            ("7::smallint", json!(7)),
            ("0.5::real", json!(0.5)),
            (
                "'00112233-4455-6677-8899-aabbccddeeff'::uuid",
                json!("00112233-4455-6677-8899-aabbccddeeff"),
            ),
        ],
    };
    for (what, expected) in cases {
        assert_eq!(
            &first(&database, &format!("SELECT {what}")),
            expected,
            "{what}"
        );
    }
    plain(
        &database,
        real.pick(
            "CREATE TABLE b (raw BLOB, bits BIT(9) DEFAULT b'100000001')",
            "CREATE TABLE b (raw BYTEA)",
        ),
    );
    plain(&database, "INSERT INTO b (raw) VALUES ('x')");
    let fault = run(&database, Wants::Rows, "SELECT raw FROM b", vec![]).unwrap_err();
    assert!(
        fault.is_harmless() && fault.message().contains("raw"),
        "{fault:?}"
    );
    if real.is_mysql() {
        assert_eq!(first(&database, "SELECT bits FROM b"), json!(257));
    }
    if asked(&real.options)
        .unwrap()
        .unwrap()
        .starts_with("MariaDB")
    {
        let own = "INSERT INTO b (raw) VALUES ('y') RETURNING 7";
        assert_eq!(run(&database, Wants::Id, own, vec![]), Ok(json!(7)));
        assert_eq!(run(&database, Wants::Changed, own, vec![]), Ok(json!(1)));
        plain(&database, "DELETE FROM b WHERE raw = 'y'");
    }
    // The answer that was refused is not in the way of the next.
    assert_eq!(first(&database, "SELECT COUNT(*) FROM b"), json!(1));
}

#[test]
fn a_real_table_is_made_once_and_keeps_its_rules() {
    let Some(real) = Real::new() else { return };
    let database = Database::new(real.options.clone()).unwrap();
    let columns = json!([
        { "name": "plate", "type": "text", "length": 8, "primaryKey": true },
        { "name": "owner", "type": "text", "length": 512, "unique": true },
        { "name": "fuel", "type": "number", "default": 100, "index": true },
        { "name": "note", "type": "text", "default": "it's" },
        { "name": "bought", "type": "time", "default": "now", "notNull": true },
    ]);
    let table = tables::Table::described("cars".into(), columns).unwrap();
    assert_eq!(database.now(Job::Create(table.clone())), Ok(json!(true)));
    assert_eq!(database.now(Job::Create(table)), Ok(json!(false)));
    let columns = database.now(Job::Columns("CARS".into())).unwrap();
    assert_eq!(columns.as_array().unwrap().len(), 5);
    assert_eq!(columns[0]["primaryKey"], json!(true));
    assert_eq!(columns[4]["notNull"], json!(true));
    assert_eq!(database.now(Job::Columns("nowhere".into())), Ok(Json::Null));

    let insert = "INSERT INTO cars (plate, owner) VALUES (?, ?)";
    let made = run(&database, Wants::Id, insert, vec![text("A"), text("bob")]);
    assert_eq!(made, Ok(json!(0)), "no column counts up");
    // Text compares by its characters, not by their case.
    let other = run(
        &database,
        Wants::Changed,
        insert,
        vec![text("a"), text("Bob")],
    );
    assert_eq!(other, Ok(json!(1)));
    for wrong in [("A", "eve"), ("B", "bob"), ("much too long", "eve")] {
        let values = vec![text(wrong.0), text(wrong.1)];
        let refused = run(&database, Wants::Changed, insert, values);
        assert!(matches!(refused, Err(Fault::Refused(_))), "{wrong:?}");
    }
    assert_eq!(
        first(&database, "SELECT fuel FROM cars WHERE plate = 'A'"),
        json!(100.0)
    );
    assert_eq!(
        first(&database, "SELECT note FROM cars WHERE plate = 'A'"),
        json!("it's")
    );
    let bought = first(&database, "SELECT bought FROM cars WHERE plate = 'A'");
    assert_eq!(
        bought.as_str().map(str::len),
        Some("2026-12-31 23:59:59".len())
    );
    // Rows matched count, also those that had the value already.
    let same = run(
        &database,
        Wants::Changed,
        "UPDATE cars SET fuel = 100",
        vec![],
    );
    assert_eq!(same, Ok(json!(2)));
    assert_eq!(
        run(&database, Wants::Changed, "SELECT 1", vec![]),
        Ok(json!(0))
    );
}

#[test]
fn a_real_transaction_is_kept_whole_or_not_at_all() {
    let Some(real) = Real::new() else { return };
    let database = Database::new(real.options.clone()).unwrap();
    plain(&database, "CREATE TABLE t (n INTEGER UNIQUE)");
    let insert = |n| Statement::new("INSERT INTO t VALUES (?)", vec![Value::Integer(n)]);
    let kept = database.now(Job::Together(vec![insert(1), insert(2)]));
    assert_eq!(kept, Ok(json!(true)));
    let broken = database.now(Job::Together(vec![insert(3), insert(1)]));
    assert!(matches!(broken, Err(Fault::Refused(_))), "{broken:?}");
    assert_eq!(first(&database, "SELECT COUNT(*) FROM t"), json!(2));
    let missing = Statement::new("INSERT INTO nowhere VALUES (1)", vec![]);
    assert!(
        database
            .now(Job::Together(vec![insert(4), missing]))
            .is_err()
    );
    let few = Statement::new("INSERT INTO t VALUES (?)", vec![]);
    assert!(database.now(Job::Together(vec![insert(5), few])).is_err());
    assert_eq!(first(&database, "SELECT COUNT(*) FROM t"), json!(2));
    assert_eq!(
        database.status().connections,
        1,
        "a refusal costs no connection"
    );
}

#[test]
fn a_real_statement_over_the_limit_is_stopped_on_the_server_too() {
    let Some(real) = Real::new() else { return };
    let options = Options {
        limit: Duration::from_millis(500),
        ..real.options.clone()
    };
    let database = Database::new(options).unwrap();
    database.ready().unwrap();
    let sleep = real.pick("SELECT SLEEP(600)", "SELECT pg_sleep(600)::text");
    let late = run(&database, Wants::First, sleep, vec![]);
    assert!(matches!(late, Err(Fault::Late(_))), "{late:?}");
    until("the server stops at it", || {
        real.at_work("sleep").is_empty() && real.at_work("SLEEP").is_empty()
    });
    assert_eq!(first(&database, "SELECT 1"), json!(1));
    let status = database.status();
    assert!(status.connected && status.last_error.is_some());
}

#[test]
fn a_real_connection_ended_under_a_statement_is_made_again() {
    let Some(real) = Real::new() else { return };
    let database = Database::new(real.options.clone()).unwrap();
    plain(&database, "CREATE TABLE t (n INTEGER)");
    let ticket = database.ask(Job::One(
        Wants::Changed,
        Statement::new(
            real.pick(
                "INSERT INTO t SELECT SLEEP(600)",
                "INSERT INTO t SELECT length(pg_sleep(600)::text)",
            ),
            vec![],
        ),
    ));
    let mut ids = Vec::new();
    until("the statement begins", || {
        ids = real.at_work("INSERT INTO t");
        !ids.is_empty()
    });
    real.end(&ids[0]);
    let mut answer = None;
    until("the answer", || {
        answer = ticket.take();
        answer.is_some()
    });
    println!("{answer:?}");
    assert!(answer.unwrap().is_err_and(|fault| !fault.is_harmless()));
    assert_eq!(first(&database, "SELECT COUNT(*) FROM t"), json!(0));
    assert!(real.at_work("INSERT INTO t").is_empty(), "not begun again");
}

#[test]
fn an_idle_real_connection_that_was_ended_is_noticed() {
    let Some(real) = Real::new() else { return };
    let mut link = pool::connect(&real.options).unwrap();
    assert!(link.answers());
    let sql = real.pick("SELECT CONNECTION_ID()", "SELECT pg_backend_pid()");
    let job = Job::One(Wants::First, Statement::new(sql, vec![]));
    let id = link.run(&job, GIVE_UP).unwrap();
    real.end(&id.to_string());
    until("the end is noticed", || !link.answers());
}

/// A way to the server that ends right after it answered a packet with `cut` in it: the
/// server did what it was asked, and who asked never hears so.
fn cutting(to: (String, u16), cut: &'static [u8], armed: Arc<AtomicBool>) -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let server = TcpStream::connect((to.0.as_str(), to.1)).unwrap();
            let armed = Arc::clone(&armed);
            std::thread::spawn(move || forward(client, server, (cut, &armed)));
        }
    });
    port
}

fn forward(mut client: TcpStream, mut server: TcpStream, (cut, armed): (&[u8], &AtomicBool)) {
    let closing = Arc::new(AtomicBool::new(false));
    let (mut answers, mut back) = (server.try_clone().unwrap(), client.try_clone().unwrap());
    let quiet = Arc::clone(&closing);
    let answering = std::thread::spawn(move || {
        let mut block = [0; 65536];
        while let Ok(count @ 1..) = answers.read(&mut block) {
            if quiet.load(Ordering::Acquire) || back.write_all(&block[..count]).is_err() {
                break;
            }
        }
        let _ = back.shutdown(Shutdown::Both);
        let _ = answers.shutdown(Shutdown::Both);
    });
    let mut block = [0; 65536];
    while let Ok(count @ 1..) = client.read(&mut block) {
        let hit = block[..count].windows(cut.len()).any(|part| part == cut);
        if hit && armed.swap(false, Ordering::AcqRel) {
            // The answer to this packet is the one that is kept back.
            closing.store(true, Ordering::Release);
        }
        if server.write_all(&block[..count]).is_err() {
            break;
        }
    }
    let _ = answering.join();
}

#[test]
fn a_statement_whose_answer_was_lost_is_never_done_again() {
    let Some(real) = Real::new() else { return };
    let armed = Arc::new(AtomicBool::new(false));
    let to = (real.options.host.clone(), real.options.port);
    let port = cutting(to, b"cut here", Arc::clone(&armed));
    let options = Options {
        host: "127.0.0.1".into(),
        port,
        tls: Tls::Off,
        ..real.options.clone()
    };
    let database = Database::new(options).unwrap();
    plain(&database, "CREATE TABLE t (word TEXT)");
    let insert = "INSERT INTO t (word) VALUES (?)";
    // Whole first: the way itself changes nothing.
    let whole = run(&database, Wants::Changed, insert, vec![text("cut here")]);
    assert_eq!(whole, Ok(json!(1)));
    armed.store(true, Ordering::Release);
    let lost = run(&database, Wants::Changed, insert, vec![text("cut here")]);
    println!("{lost:?}");
    assert!(matches!(lost, Err(Fault::Lost(_))), "{lost:?}");
    assert!(!armed.load(Ordering::Acquire), "the way was cut");
    // On a new connection. Both rows are there, and no third.
    assert_eq!(first(&database, "SELECT COUNT(*) FROM t"), json!(2));
    assert_eq!(database.status().connections, 1);
}
