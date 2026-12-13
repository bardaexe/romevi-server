//! `PerformHttpRequest` against a small HTTP server on 127.0.0.1.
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
        ("manifest.lua".into(), b"server_script 'main.lua'".to_vec()),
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
fn answers_reach_callbacks_as_on_fivem() {
    let server = serve();
    let mut runtime = started(
        Limits::default(),
        &format!(
            r#"
        local base = '{}'
        PerformHttpRequest(base .. '/hello', function(status, body, headers, err)
            print(('get %d %s %s %s %s'):format(status, body, headers['X-Test'], headers['x-test'], tostring(err)))
            print(('cookies %d %s'):format(#headers['set-cookie'], headers['Set-Cookie'][2]))
        end)
        PerformHttpRequest(base .. '/echo', function(status, body, headers, err)
            print(('post %d %s %s'):format(status, body, tostring(err)))
        end, 'POST', json.encode({{ a = 1 }}), {{ ['X-Token'] = 'abc', ['Content-Type'] = 'application/json' }})
        PerformHttpRequest(base .. '/echo', function(status, body)
            print('method ' .. body)
        end, 'put')
        PerformHttpRequest(base .. '/missing', function(status, body, headers, err)
            print(('404 %d %s %s'):format(status, tostring(body), err))
        end)
        PerformHttpRequest(base .. '/redirect', function(status, body)
            print(('followed %d %s'):format(status, body))
        end)
        PerformHttpRequest(base .. '/redirect', function(status, body, headers)
            print(('kept %d %s [%s]'):format(status, headers.Location, body))
        end, 'GET', nil, nil, {{ followLocation = false }})
        PerformHttpRequest(base .. '/loop', function(status, body, headers, err)
            print(('loop %d %s %s'):format(status, tostring(body), err))
        end)
        PerformHttpRequest('ftp://example.com/file', function(status, body, headers, err)
            print(('scheme %d %s %s'):format(status, tostring(next(headers)), err))
        end)
        PerformHttpRequest(base .. '/count')   -- no callback: fine
        print('sent')
        "#,
            server.base
        ),
    );
    // Nothing is answered while the script runs: answers come in ticks.
    let first = runtime.drain();
    assert!(
        matches!(&first[..], [Outbound::Log { message, .. }] if message == "sent"),
        "{first:?}"
    );
    let seen = run(&mut runtime, 9);
    let printed = &seen.printed;
    assert!(has(printed, "get 200 hi one one nil"), "{printed:?}");
    assert!(has(printed, "cookies 2 b=2"), "{printed:?}");
    assert!(
        has(printed, r#"post 200 POST abc application/json {"a":1} nil"#),
        "{printed:?}"
    );
    assert!(has(printed, "method PUT - - "), "{printed:?}");
    assert!(has(printed, "404 404 nil HTTP 404: nope"), "{printed:?}");
    assert!(has(printed, "followed 200 hi"), "{printed:?}");
    assert!(has(printed, "kept 302 /hello []"), "{printed:?}");
    assert!(
        has(printed, "loop 0 nil more than 5 redirects"),
        "{printed:?}"
    );
    assert!(
        has(
            printed,
            "scheme 0 nil only http:// and https:// URLs can be requested"
        ),
        "{printed:?}"
    );
    assert_eq!(server.counted.load(Ordering::SeqCst), 1);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    // Failures are logged at debug, without the path (a webhook's token lives there).
    let port = server.base.rsplit(':').next().unwrap();
    assert!(
        seen.debug.iter().any(|line| line
            == &format!("HTTP GET http://127.0.0.1:{port} failed: HTTP 404: nope")),
        "{:?}",
        seen.debug
    );
    assert!(seen.debug.iter().all(|line| !line.contains("/missing")));
    assert_eq!(seen.debug.len(), 3, "{:?}", seen.debug);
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
        PerformHttpRequest('{base}/slow', function(status, body, headers, err)
            print(('slow %d %s %s'):format(status, tostring(body), err))
        end)
        PerformHttpRequest('{base}/big', function(status, body, headers, err)
            print(('big %d %s %s'):format(status, tostring(body), err))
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
            PerformHttpRequest('{}/hold', function(status, body) print(('%d %s'):format(status, body)) end)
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
            PerformHttpRequest('{base}/hold', function(status, body) print(body) end)
        end
        local ok, err = pcall(PerformHttpRequest, '{base}/hold', function() print('never') end)
        print(('sixth %s %s'):format(tostring(ok), err))
        "#,
            base = server.base
        ),
    );
    let seen = run(&mut runtime, 6);
    assert!(
        seen.printed[0].starts_with("sixth false")
            && seen.printed[0].contains("too many HTTP requests at once: 5 wait for an answer"),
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
        PerformHttpRequest('{}/hold', function() print('stopped one answered') end)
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
        PerformHttpRequest('{}/hold', function(status, body) print('other ' .. body) end)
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
fn a_thread_awaits_an_answer_and_only_a_thread_may() {
    let server = serve();
    let mut runtime = started(
        Limits::default(),
        &format!(
            r#"
        local ok, err = pcall(PerformHttpRequestAwait, '{base}/count')
        print(('outside %s %s'):format(tostring(ok), err))
        CreateThread(function()
            local status, body, headers, err = PerformHttpRequestAwait('{base}/hello')
            print(('await %d %s %s %s'):format(status, body, headers['X-Test'], tostring(err)))
            status, body, headers, err = PerformHttpRequestAwait('{base}/missing', 'GET')
            print(('await %d %s %s'):format(status, tostring(body), err))
            -- A promise of a request, awaited.
            local p = promise.new()
            PerformHttpRequest('{base}/echo', function(status, body) p:resolve(body) end, 'POST', 'x')
            print('promised ' .. Citizen.Await(p))
        end)
        "#,
            base = server.base
        ),
    );
    let seen = run(&mut runtime, 4);
    assert!(
        seen.printed[0].starts_with("outside false")
            && seen.printed[0].contains("runs only in a thread"),
        "{:?}",
        seen.printed
    );
    assert_eq!(
        seen.printed[1..],
        [
            "await 200 hi one nil",
            "await 404 nil HTTP 404: nope",
            "promised POST - - x"
        ]
    );
    assert_eq!(
        server.counted.load(Ordering::SeqCst),
        0,
        "nothing is sent outside a thread"
    );
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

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
