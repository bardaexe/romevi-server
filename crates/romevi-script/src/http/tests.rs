//! `Http` against a small HTTP server on 127.0.0.1.
use super::Limits;
use crate::{Outbound, Runtime, Side};
use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// A test server: what it answers is in `answer`.
struct Server {
    base: String,
    /// `/hold` requests being answered now, and the most at once.
    active: Arc<AtomicUsize>,
    most: Arc<AtomicUsize>,
    /// `/count` requests seen.
    counted: Arc<AtomicUsize>,
}

fn serve() -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = Server {
        base,
        active: Arc::default(),
        most: Arc::default(),
        counted: Arc::default(),
    };
    let (active, most, counted) = (
        Arc::clone(&server.active),
        Arc::clone(&server.most),
        Arc::clone(&server.counted),
    );
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let (active, most, counted) =
                (Arc::clone(&active), Arc::clone(&most), Arc::clone(&counted));
            thread::spawn(move || answer(stream, &active, &most, &counted));
        }
    });
    server
}

fn answer(mut stream: TcpStream, active: &AtomicUsize, most: &AtomicUsize, counted: &AtomicUsize) {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut received = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(at) = received.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => received.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&received[..head_end]).into_owned();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (method, path) = (
        first.next().unwrap_or_default().to_owned(),
        first.next().unwrap_or_default().to_owned(),
    );
    let headers: BTreeMap<String, String> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    let length: usize = headers
        .get("content-length")
        .and_then(|l| l.parse().ok())
        .unwrap_or(0);
    while received.len() < head_end + length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => received.extend_from_slice(&chunk[..n]),
        }
    }
    let body = String::from_utf8_lossy(&received[head_end..head_end + length]).into_owned();
    let (status, extra, text): (&str, &str, String) = match path.as_str() {
        "/hello" => (
            "200 OK",
            "X-Test: one\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\n",
            "hi".into(),
        ),
        "/echo" => (
            "200 OK",
            "",
            format!(
                "{method} {} {} {body}",
                headers.get("x-token").map_or("-", String::as_str),
                headers.get("content-type").map_or("-", String::as_str),
            ),
        ),
        "/missing" => ("404 Not Found", "", "nope".into()),
        "/slow" => {
            thread::sleep(Duration::from_secs(2));
            ("200 OK", "", "late".into())
        }
        "/big" => ("200 OK", "", "x".repeat(2048)),
        "/redirect" => ("302 Found", "Location: /hello\r\n", String::new()),
        "/loop" => ("302 Found", "Location: /loop\r\n", String::new()),
        "/hold" => {
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(150));
            active.fetch_sub(1, Ordering::SeqCst);
            ("200 OK", "", "held".into())
        }
        "/count" => {
            counted.fetch_add(1, Ordering::SeqCst);
            ("200 OK", "", "counted".into())
        }
        _ => ("500 Internal Server Error", "", "what".into()),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{text}",
        text.len()
    );
}

fn bundle(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        ("manifest.lua".into(), b"script 'main.lua'".to_vec()),
        ("main.lua".into(), script.as_bytes().to_vec()),
    ]);
    CachedResource {
        info: ResourceInfo {
            name: name.into(),
            version_hash: version_hash(&files),
        },
        files,
    }
}

fn started(limits: Limits, script: &str) -> Runtime {
    let mut runtime = Runtime::new(Side::Server);
    runtime.http_limits = limits;
    runtime.start(&bundle("web", script), None).unwrap();
    runtime
}

/// What scripts printed and the debug lines, ticking the runtime until `enough` printed lines
/// came (or 15 seconds passed).
struct Seen {
    printed: Vec<String>,
    debug: Vec<String>,
}

fn run(runtime: &mut Runtime, enough: usize) -> Seen {
    let started = Instant::now();
    let mut seen = Seen {
        printed: Vec::new(),
        debug: Vec::new(),
    };
    while seen.printed.len() < enough && started.elapsed() < Duration::from_secs(15) {
        runtime.tick(started.elapsed(), Duration::from_millis(50));
        for out in runtime.drain() {
            match out {
                Outbound::Log { message, .. } => seen.printed.push(message),
                Outbound::Debug { message, .. } => seen.debug.push(message),
                _ => {}
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
    seen
}

fn has(lines: &[String], line: &str) -> bool {
    lines.iter().any(|l| l == line)
}

#[test]
fn answers_reach_then_as_responses() {
    let server = serve();
    let mut runtime = started(
        Limits::default(),
        &format!(
            r#"
        local base = '{}'
        Http.Get(base .. '/hello'):Then(function(r)
            print(('get %d %s %s %s %s'):format(r.status, r.body, r.headers['X-Test'], r.headers['x-test'], tostring(r.error)))
            print(('cookies %d %s'):format(#r.headers['set-cookie'], r.headers['Set-Cookie'][2]))
        end)
        Http.Post(base .. '/echo', {{ a = 1 }}, {{ ['X-Token'] = 'abc' }}):Then(function(r)
            print(('post %d %s %s'):format(r.status, r.body, tostring(r.error)))
        end)
        Http.Request({{ url = base .. '/echo', method = 'put' }}):Then(function(r)
            print('method ' .. r.body)
        end)
        Http.Get(base .. '/missing'):Then(function(r)
            print(('404 %d %s %s'):format(r.status, tostring(r.body), tostring(r.error)))
        end)
        Http.Get(base .. '/redirect'):Then(function(r)
            print(('followed %d %s'):format(r.status, r.body))
        end)
        Http.Request({{ url = base .. '/redirect', followRedirects = false }}):Then(function(r)
            print(('kept %d %s [%s]'):format(r.status, r.headers.Location, r.body))
        end)
        Http.Get(base .. '/loop'):Then(function(r)
            print(('loop %d %s %s'):format(r.status, tostring(r.body), r.error))
        end)
        print(select(2, pcall(Http.Get, 'ftp://example.com/file')))
        Http.Get(base .. '/count')   -- its answer unread: fine
        print('sent')
        "#,
            server.base
        ),
    );
    // Nothing is answered while the script runs: answers come in ticks.
    let first = runtime.drain();
    assert!(
        matches!(&first[..], [Outbound::Log { message: scheme, .. }, Outbound::Log { message, .. }]
            if scheme.ends_with("Http.Get: only http:// and https:// URLs can be requested") && message == "sent"),
        "{first:?}"
    );
    let seen = run(&mut runtime, 8);
    let printed = &seen.printed;
    assert!(has(printed, "get 200 hi one one nil"), "{printed:?}");
    assert!(has(printed, "cookies 2 b=2"), "{printed:?}");
    assert!(
        has(printed, r#"post 200 POST abc application/json {"a":1} nil"#),
        "{printed:?}"
    );
    assert!(has(printed, "method PUT - - "), "{printed:?}");
    // A failure's body is kept.
    assert!(has(printed, "404 404 nope nil"), "{printed:?}");
    assert!(has(printed, "followed 200 hi"), "{printed:?}");
    assert!(has(printed, "kept 302 /hello []"), "{printed:?}");
    assert!(
        has(printed, "loop 0 nil more than 5 redirects"),
        "{printed:?}"
    );
    assert_eq!(server.counted.load(Ordering::SeqCst), 1);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    // No answer is logged at debug, without the path (a webhook's token lives there); a 404 is
    // an answer.
    let port = server.base.rsplit(':').next().unwrap();
    assert_eq!(
        seen.debug,
        [format!(
            "HTTP GET http://127.0.0.1:{port} failed: more than 5 redirects"
        )]
    );
}

#[test]
fn a_slow_answer_times_out_and_a_large_one_is_refused() {
    let server = serve();
    let limits = Limits {
        timeout: Duration::from_millis(300),
        body: 1024,
        ..Limits::default()
    };
    let mut runtime = started(
        limits,
        &format!(
            r#"
        Http.Get('{base}/slow'):Then(function(r)
            print(('slow %d %s %s'):format(r.status, tostring(r.body), r.error))
        end)
        Http.Get('{base}/big'):Then(function(r)
            print(('big %d %s %s'):format(r.status, tostring(r.body), r.error))
        end)
        "#,
            base = server.base
        ),
    );
    let started = Instant::now();
    let seen = run(&mut runtime, 2);
    assert!(
        has(&seen.printed, "slow 0 nil timed out after 300 ms"),
        "{:?}",
        seen.printed
    );
    assert!(
        has(
            &seen.printed,
            "big 0 nil the answer is larger than 1024 bytes"
        ),
        "{:?}",
        seen.printed
    );
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn the_defaults_are_the_documented_limits() {
    let limits = Limits::default();
    assert_eq!(limits.timeout, Duration::from_secs(30));
    assert_eq!(limits.body, 16 * 1024 * 1024);
    assert_eq!(limits.redirects, 5);
    assert_eq!(limits.running, 32);
    assert_eq!(super::amount(limits.body), "16 MiB");
    assert_eq!(super::duration(limits.timeout), "30 s");
}

#[test]
fn at_most_32_requests_are_out_at_once_and_the_rest_wait_their_turn() {
    let server = serve();
    let mut runtime = started(
        Limits::default(),
        &format!(
            r#"
        for i = 1, 40 do
            Http.Get('{}/hold'):Then(function(r) print(('%d %s'):format(r.status, r.body)) end)
        end
        "#,
            server.base
        ),
    );
    let seen = run(&mut runtime, 40);
    assert_eq!(seen.printed.len(), 40);
    assert!(seen.printed.iter().all(|line| line == "200 held"));
    let most = server.most.load(Ordering::SeqCst);
    assert!(most <= 32 && most > 1, "{most} at once");
}

#[test]
fn past_the_queue_a_request_is_an_error() {
    let server = serve();
    let limits = Limits {
        running: 2,
        queued: 3,
        ..Limits::default()
    };
    let mut runtime = started(
        limits,
        &format!(
            r#"
        for i = 1, 5 do
            Http.Get('{base}/hold'):Then(function(r) print(r.body) end)
        end
        local ok, err = pcall(Http.Get, '{base}/hold')
        print(('sixth %s %s'):format(tostring(ok), err))
        "#,
            base = server.base
        ),
    );
    let seen = run(&mut runtime, 6);
    assert!(
        seen.printed[0].starts_with("sixth false")
            && seen.printed[0]
                .contains("Http.Get: a resource has at most 2 requests going and 3 waiting"),
        "{:?}",
        seen.printed
    );
    assert_eq!(seen.printed[1..], ["held"; 5]);
    assert!(server.most.load(Ordering::SeqCst) <= 2);
}

#[test]
fn a_stopped_resource_hears_nothing_back() {
    let server = serve();
    let mut runtime = started(
        Limits::default(),
        &format!(
            r#"
        Http.Get('{}/hold'):Then(function() print('stopped one answered') end)
        "#,
            server.base
        ),
    );
    let weak = runtime.resources["web"].vm.lua.weak();
    runtime.stop("web").unwrap();
    assert!(
        weak.try_upgrade().is_none(),
        "a request out kept the stopped resource's Lua alive"
    );
    runtime
        .start(
            &bundle(
                "other",
                &format!(
                    r#"
        Http.Get('{}/hold'):Then(function(r) print('other ' .. r.body) end)
        "#,
                    server.base
                ),
            ),
            None,
        )
        .unwrap();
    runtime.drain();
    let seen = run(&mut runtime, 1);
    assert_eq!(seen.printed, ["other held"]);
    // Both were answered by the server; only the running resource heard.
    thread::sleep(Duration::from_millis(300));
    runtime.tick(Duration::from_secs(60), Duration::from_millis(50));
    assert!(runtime.drain().is_empty());
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn a_thread_awaits_an_answer() {
    let server = serve();
    let mut runtime = started(
        Limits::default(),
        &format!(
            r#"
        Thread.Create(function()
            local r = Http.Get('{base}/hello'):Await()
            print(('await %d %s %s %s'):format(r.status, r.body, r.headers['X-Test'], tostring(r.error)))
            r = Http.Request({{ url = '{base}/missing', method = 'GET' }}):Await()
            print(('await %d %s %s'):format(r.status, tostring(r.body), tostring(r.error)))
            -- A promise of a request's body, awaited.
            local p = Promise.New()
            Http.Post('{base}/echo', 'x'):Then(function(posted) p:Resolve(posted.body) end)
            print('promised ' .. p:Await())
        end)
        "#,
            base = server.base
        ),
    );
    let seen = run(&mut runtime, 3);
    assert_eq!(
        seen.printed,
        [
            "await 200 hi one nil",
            "await 404 nope nil",
            "promised POST - - x"
        ]
    );
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

// phase 6: delete with the old API (`Http` has no callbacks: a `Then` handler's error rejects
// the promise it returns)
#[test]
fn a_callback_that_waits_or_fails_is_the_script_s_error() {
    let server = serve();
    let mut runtime = started(
        Limits::default(),
        &format!(
            r#"
        PerformHttpRequest('{base}/hello', function() Wait(10) end)
        PerformHttpRequest('{base}/hello', function() error('boom') end)
        "#,
            base = server.base
        ),
    );
    let started = Instant::now();
    while runtime.errors.len() < 2 && started.elapsed() < Duration::from_secs(10) {
        runtime.tick(started.elapsed(), Duration::from_millis(50));
        thread::sleep(Duration::from_millis(5));
    }
    let errors: Vec<_> = runtime.errors.iter().cloned().collect();
    assert!(
        errors
            .iter()
            .any(|e| e.contains("web/http callback") && e.contains("schedule Wait in CreateThread")),
        "{errors:?}"
    );
    assert!(errors.iter().any(|e| e.contains("boom")), "{errors:?}");
}
