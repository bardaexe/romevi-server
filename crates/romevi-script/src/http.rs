//! Outgoing HTTP from server scripts, in FiveM's words:
//!
//! - `PerformHttpRequest(url, callback, method, data, headers, options)`: send a request; the
//!   callback gets `(statusCode, body, responseHeaders, errorData)` later, on the resource's
//!   script thread, in a server tick, as timers and events run. Never on a network thread.
//! - `PerformHttpRequestAwait(url, method, data, headers, options)`: the same inside a thread;
//!   returns what the callback would get.
//!
//! As FiveM does: an answer under 400 gives its body and headers and no `errorData`; one of 400
//! or more gives a nil body and `errorData` `HTTP <status>: <body>`; a request that got no
//! answer gives status 0, a nil body and the reason in `errorData`.
//!
//! Each request runs on a thread of its own, up to [`Limits::running`] at a time per resource;
//! more wait their turn. A request still out when its resource stops is forgotten: its answer
//! is dropped and its callback never runs.
use crate::runtime::{Outbound, Resource, Runtime};
use mlua::{Function, MultiValue, Table, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};
use ureq::http;

/// What a resource's requests may do.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    /// From sending to the last byte of the answer, redirects included.
    pub timeout: Duration,
    /// The largest answer body.
    pub body: u64,
    /// Redirects followed (with `followLocation`, the default).
    pub redirects: u32,
    /// Requests out at once per resource.
    pub running: usize,
    /// Requests waiting for a turn per resource.
    pub queued: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            body: 16 * 1024 * 1024,
            redirects: 5,
            running: 32,
            queued: 256,
        }
    }
}

/// A request to send.
struct Job {
    id: u64,
    url: String,
    method: String,
    body: Vec<u8>,
    headers: Vec<(String, String)>,
    follow: bool,
    /// `Http`'s requests keep the body of an answer of 400 or more; `PerformHttpRequest` turns
    /// it into the error, as FiveM does.
    keep: bool,
}

/// What came back, or why nothing did.
pub(crate) struct Answer {
    id: u64,
    /// It ran on a thread (it was not refused before it started).
    ran: bool,
    status: u16,
    body: Option<Vec<u8>>,
    headers: Vec<(String, String)>,
    error: Option<String>,
    /// `GET https://example.com`, for the log: never the path or query, which may hold a token.
    label: String,
}

/// A resource's requests.
#[derive(Default)]
pub(crate) struct Requests {
    limits: Limits,
    /// One agent that follows redirects, one that does not.
    agents: Option<(ureq::Agent, ureq::Agent)>,
    next: u64,
    /// Requests whose callback has not run, by id; `None`: no callback.
    waiting: BTreeMap<u64, Option<Function>>,
    queue: VecDeque<Job>,
    running: usize,
    /// Where the request threads put answers. Only the resource holds it: once it stops, the
    /// threads find it gone and drop what they got.
    inbox: Arc<Mutex<Vec<Answer>>>,
    /// The Lua that hands an answer to a callback.
    deliver: Option<Function>,
}

const LUA: &str = r#"
local perform, waitable, new, await, pack, unpack, setmetatable, type, error = ...

-- Header names come lower case; a script may ask in any case (`headers['Content-Type']`).
local Headers = {
    __index = function(headers, name)
        if type(name) == 'string' then return rawget(headers, name:lower()) end
    end,
}

function PerformHttpRequestAwait(url, method, data, headers, options)
    if not waitable() then
        error('PerformHttpRequestAwait waits for the answer, so it runs only in a thread: '
            .. 'CreateThread(function() local status, body = PerformHttpRequestAwait(url) end)', 2)
    end
    local answer = new()
    perform(url, function(...) answer:resolve(pack(...)) end, method, data, headers, options)
    local got = await(answer)
    return unpack(got, 1, 4)
end

return function(callback, status, body, headers, why)
    callback(status, body, setmetatable(headers, Headers), why)
end
"#;

fn agent(limits: &Limits, redirects: u32) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(limits.timeout))
        .http_status_as_error(false)
        .max_redirects(redirects)
        .max_redirects_will_error(true)
        .allow_non_standard_methods(true)
        .save_redirect_history(false)
        .build()
        .new_agent()
}

fn usage(what: &str) -> mlua::Error {
    mlua::Error::runtime(format!(
        "PerformHttpRequest(url, callback, method, data, headers, options): {what}"
    ))
}

/// `PerformHttpRequest` and `PerformHttpRequestAwait`, for server scripts.
pub(crate) fn install(resource: &Resource, limits: Limits) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    let perform = lua.create_function(move |_, args: MultiValue| {
        let mut args = args.into_iter();
        let url = match args.next() {
            Some(Value::String(url)) => url.to_str()?.to_owned(),
            _ => return Err(usage("the URL is a string")),
        };
        let callback = match args.next() {
            None | Some(Value::Nil) => None,
            Some(Value::Function(callback)) => Some(callback),
            Some(_) => return Err(usage("the callback is a function")),
        };
        let method = match args.next() {
            None | Some(Value::Nil) => "GET".to_owned(),
            Some(Value::String(method)) => method.to_str()?.to_ascii_uppercase(),
            Some(_) => return Err(usage("the method is a string, such as 'POST'")),
        };
        let body = match args.next() {
            None | Some(Value::Nil) => Vec::new(),
            Some(Value::String(data)) => data.as_bytes().to_vec(),
            Some(_) => {
                return Err(usage(
                    "the data is a string: json.encode(table) for a table",
                ));
            }
        };
        let headers = match args.next() {
            None | Some(Value::Nil) => Vec::new(),
            Some(Value::Table(table)) => headers(&table)?,
            Some(_) => return Err(usage("the headers are a table of names and values")),
        };
        let follow = match args.next() {
            None | Some(Value::Nil) => true,
            Some(Value::Table(options)) => options
                .get::<Option<bool>>("followLocation")?
                .unwrap_or(true),
            Some(_) => return Err(usage("the options are a table: { followLocation = false }")),
        };
        let mut state = state
            .lock()
            .map_err(|error| mlua::Error::runtime(error.to_string()))?;
        let requests = &mut state.http;
        if requests.waiting.len() >= requests.limits.running + requests.limits.queued {
            return Err(mlua::Error::runtime(format!(
                "too many HTTP requests at once: {} wait for an answer",
                requests.waiting.len()
            )));
        }
        requests.next += 1;
        let id = requests.next;
        requests.waiting.insert(id, callback);
        let job = Job {
            id,
            url,
            method,
            body,
            headers,
            follow,
            keep: false,
        };
        match check(&job) {
            Err(why) => {
                let answer = Answer::failed(&job, false, why);
                requests
                    .inbox
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?
                    .push(answer);
            }
            Ok(()) if requests.running < requests.limits.running => requests.start(job),
            Ok(()) => requests.queue.push_back(job),
        }
        Ok(())
    })?;
    let waitable: Function = lua.named_registry_value(crate::scheduler::WAITABLE)?;
    let promise: Table = lua.globals().get("promise")?;
    let citizen: Table = lua.globals().get("Citizen")?;
    let table: Table = lua.globals().get("table")?;
    let deliver: Function = lua.load(LUA).set_name("=http").call((
        perform.clone(),
        waitable,
        promise.get::<Function>("new")?,
        citizen.get::<Function>("Await")?,
        table.get::<Function>("pack")?,
        table.get::<Function>("unpack")?,
        lua.globals().get::<Function>("setmetatable")?,
        lua.globals().get::<Function>("type")?,
        lua.globals().get::<Function>("error")?,
    ))?;
    lua.globals().set("PerformHttpRequest", perform)?;
    let mut state = resource
        .state
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))?;
    state.http.limits = limits;
    state.http.agents = Some((agent(&limits, limits.redirects), agent(&limits, 0)));
    state.http.deliver = Some(deliver);
    Ok(())
}

/// The primitive of `Http` (`api/http.lua`): `httpRequest(url, method, body, headers, follow,
/// callback)` sends a request whose answer `callback(status, body, headers, why)` gets at a later
/// tick, the body kept whatever the status. Returns why it cannot be sent, for the script's error:
/// an address that is not http or https, a bad method or header, or too many requests at once.
pub(crate) fn primitives(resource: &Resource, p: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    p.set(
        "httpRequest",
        lua.create_function(
            move |_,
                  (url, method, body, list, follow, callback): (
                String,
                String,
                Option<mlua::String>,
                Option<Table>,
                bool,
                Function,
            )| {
                let headers = match list.as_ref().map(headers).transpose() {
                    Ok(headers) => headers.unwrap_or_default(),
                    Err(error) => return Ok(Some(crate::failure::message(&error))),
                };
                let mut job = Job {
                    id: 0,
                    url,
                    method: method.to_ascii_uppercase(),
                    body: body
                        .map(|body| body.as_bytes().to_vec())
                        .unwrap_or_default(),
                    headers,
                    follow,
                    keep: true,
                };
                if let Err(why) = check(&job) {
                    return Ok(Some(why));
                }
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                let requests = &mut state.http;
                let limits = requests.limits;
                if requests.waiting.len() >= limits.running + limits.queued {
                    return Ok(Some(format!(
                        "a resource has at most {} requests going and {} waiting; await some first",
                        limits.running, limits.queued
                    )));
                }
                requests.next += 1;
                job.id = requests.next;
                requests.waiting.insert(job.id, Some(callback));
                if requests.running < limits.running {
                    requests.start(job);
                } else {
                    requests.queue.push_back(job);
                }
                Ok(None)
            },
        )?,
    )
}

/// A script's header table as name and value pairs.
fn headers(table: &Table) -> mlua::Result<Vec<(String, String)>> {
    let mut list = Vec::new();
    for pair in table.pairs::<Value, Value>() {
        let (name, value) = pair?;
        let Value::String(name) = name else {
            return Err(usage("each header's name is a string"));
        };
        let value = match value {
            Value::String(text) => text.to_str()?.to_owned(),
            Value::Integer(number) => number.to_string(),
            Value::Number(number) => number.to_string(),
            Value::Boolean(flag) => flag.to_string(),
            _ => return Err(usage("each header's value is a string or a number")),
        };
        list.push((name.to_str()?.to_owned(), value));
    }
    Ok(list)
}

/// Why `job` cannot be sent, before it is.
fn check(job: &Job) -> Result<(), String> {
    let uri: http::Uri = job
        .url
        .parse()
        .map_err(|_| format!("`{}` is not a URL", job.url))?;
    if !matches!(uri.scheme_str(), Some("http" | "https")) || uri.host().is_none() {
        return Err("only http:// and https:// URLs can be requested".into());
    }
    http::Method::from_bytes(job.method.as_bytes())
        .map_err(|_| format!("`{}` is not an HTTP method", job.method))?;
    for (name, value) in &job.headers {
        http::HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| format!("`{name}` is not a header name"))?;
        http::HeaderValue::from_str(value)
            .map_err(|_| format!("header `{name}` has a value HTTP cannot carry"))?;
    }
    Ok(())
}

/// `GET https://example.com`: what a log line may say of a request.
fn label(job: &Job) -> String {
    let place = job
        .url
        .parse::<http::Uri>()
        .ok()
        .and_then(|uri| {
            Some(format!(
                "{}://{}",
                uri.scheme_str()?,
                uri.authority()?.as_str().rsplit('@').next()?
            ))
        })
        .unwrap_or_else(|| "an invalid URL".into());
    format!("{} {place}", job.method)
}

fn amount(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    if bytes >= MIB && bytes.is_multiple_of(MIB) {
        format!("{} MiB", bytes / MIB)
    } else {
        format!("{bytes} bytes")
    }
}

fn duration(time: Duration) -> String {
    if time.subsec_millis() == 0 {
        format!("{} s", time.as_secs())
    } else {
        format!("{} ms", time.as_millis())
    }
}

impl Answer {
    fn failed(job: &Job, ran: bool, why: String) -> Self {
        Self {
            id: job.id,
            ran,
            status: 0,
            body: None,
            headers: Vec::new(),
            error: Some(why),
            label: label(job),
        }
    }
}

impl Requests {
    /// Send `job` on a thread of its own.
    fn start(&mut self, job: Job) {
        self.running += 1;
        let inbox = Arc::downgrade(&self.inbox);
        let Some((follow, direct)) = &self.agents else {
            deliver(
                &inbox,
                Answer::failed(&job, true, "HTTP is not set up".into()),
            );
            return;
        };
        let agent = if job.follow { follow } else { direct }.clone();
        let limits = self.limits;
        let id = job.id;
        let label = label(&job);
        let spawned = std::thread::Builder::new()
            .name("script-http".into())
            .spawn({
                let inbox = inbox.clone();
                move || deliver(&inbox, perform(&agent, &limits, job))
            });
        if let Err(error) = spawned {
            deliver(
                &inbox,
                Answer {
                    id,
                    ran: true,
                    status: 0,
                    body: None,
                    headers: Vec::new(),
                    error: Some(format!("the server could not start the request: {error}")),
                    label,
                },
            );
        }
    }
}

/// Hand `answer` to the resource, if it still runs.
fn deliver(inbox: &Weak<Mutex<Vec<Answer>>>, answer: Answer) {
    if let Some(inbox) = inbox.upgrade() {
        inbox
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(answer);
    }
}

/// Send `job` and read its answer. On a request thread.
fn perform(agent: &ureq::Agent, limits: &Limits, mut job: Job) -> Answer {
    let mut request = http::Request::builder()
        .method(job.method.as_str())
        .uri(job.url.as_str());
    for (name, value) in &job.headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let body = std::mem::take(&mut job.body);
    let sent = if body.is_empty() && matches!(job.method.as_str(), "GET" | "HEAD") {
        request.body(()).map(|request| agent.run(request))
    } else {
        request.body(body).map(|request| agent.run(request))
    };
    let mut response = match sent {
        Ok(Ok(response)) => response,
        Ok(Err(error)) => return Answer::failed(&job, true, why(&error, limits)),
        Err(error) => return Answer::failed(&job, true, error.to_string()),
    };
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect();
    let body = match response
        .body_mut()
        .with_config()
        .limit(limits.body)
        .read_to_vec()
    {
        Ok(body) => body,
        Err(error) => return Answer::failed(&job, true, why(&error, limits)),
    };
    let (body, error) = if status >= 400 && !job.keep {
        let text = String::from_utf8_lossy(&body);
        (None, Some(format!("HTTP {status}: {text}")))
    } else {
        (Some(body), None)
    };
    Answer {
        id: job.id,
        ran: true,
        status,
        body,
        headers,
        error,
        label: label(&job),
    }
}

fn why(error: &ureq::Error, limits: &Limits) -> String {
    match error {
        ureq::Error::Timeout(_) => format!("timed out after {}", duration(limits.timeout)),
        ureq::Error::BodyExceedsLimit(_) => {
            format!("the answer is larger than {}", amount(limits.body))
        }
        ureq::Error::TooManyRedirects => format!("more than {} redirects", limits.redirects),
        ureq::Error::HostNotFound => "the host was not found".into(),
        other => other.to_string(),
    }
}

impl Runtime {
    /// Hand the answers that came in to their callbacks, and send what waited for a turn.
    pub(crate) fn deliver_http(&mut self) {
        let mut calls = Vec::new();
        for (name, resource) in &self.resources {
            let Ok(mut state) = resource.state.lock() else {
                continue;
            };
            let answers = std::mem::take(
                &mut *state
                    .http
                    .inbox
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            );
            for answer in answers {
                let requests = &mut state.http;
                if answer.ran {
                    requests.running = requests.running.saturating_sub(1);
                }
                let callback = requests.waiting.remove(&answer.id).flatten();
                if let Some(why) = &answer.error
                    && state.outgoing.len() < 256
                {
                    state.outgoing.push_back(Outbound::Debug {
                        resource: name.clone(),
                        message: format!("HTTP {} failed: {why}", answer.label),
                    });
                }
                if let (Some(callback), Some(deliver)) = (callback, &state.http.deliver) {
                    calls.push((name.clone(), deliver.clone(), callback, answer));
                }
            }
            let requests = &mut state.http;
            while requests.running < requests.limits.running
                && let Some(job) = requests.queue.pop_front()
            {
                requests.start(job);
            }
        }
        let mut errors = Vec::new();
        for (name, deliver, callback, answer) in calls {
            let Some(resource) = self.resources.get(&name) else {
                continue;
            };
            let lua = &resource.vm.lua;
            let result = (|| {
                let headers = lua.create_table()?;
                let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
                for (name, value) in answer.headers {
                    grouped.entry(name).or_default().push(value);
                }
                for (name, mut values) in grouped {
                    if values.len() == 1 {
                        headers.raw_set(name, values.remove(0))?;
                    } else {
                        headers.raw_set(name, values)?;
                    }
                }
                let body = match answer.body {
                    Some(body) => Value::String(lua.create_string(body)?),
                    None => Value::Nil,
                };
                let thread = lua.create_thread(deliver)?;
                resource.vm.resume(
                    &thread,
                    MultiValue::from_iter([
                        Value::Function(callback),
                        Value::Integer(i64::from(answer.status)),
                        body,
                        Value::Table(headers),
                        match answer.error {
                            Some(why) => Value::String(lua.create_string(why)?),
                            None => Value::Nil,
                        },
                    ]),
                )?;
                if thread.status() == mlua::ThreadStatus::Resumable {
                    return Err(mlua::Error::runtime(
                        "an HTTP callback must schedule Wait in CreateThread",
                    ));
                }
                Ok(())
            })();
            if let Err(error) = result {
                errors.push(crate::failure::in_handler(&name, "http callback", &error));
            }
        }
        for error in errors {
            self.record(error);
        }
    }
}

#[cfg(test)]
mod tests;
