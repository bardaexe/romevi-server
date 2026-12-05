//! Private resource service. Lua and SQLite live on a single bounded-tick worker.
use std::{io::BufRead, path::PathBuf, sync::{Arc, Weak, mpsc}, thread, time::{Duration, Instant}};
use darner_script::ScriptPlayer;
use darner_session::{Error, PlayerId};
use crate::{Server, Shared};
mod catalog;
mod host;
mod storage;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod character_tests;
#[cfg(test)]
mod esx_tests;

enum Request {
    Frame(u64, String, mpsc::SyncSender<Result<String, Error>>),
    Append(u64, String, mpsc::SyncSender<Result<String, Error>>),
    Console(String),
}

pub(crate) struct Service(mpsc::SyncSender<Request>);

impl Service {
    fn call(&self, build: impl FnOnce(mpsc::SyncSender<Result<String, Error>>) -> Request) -> Result<String, Error> {
        let (send, receive) = mpsc::sync_channel(1);
        self.0.try_send(build(send)).map_err(|_| Error::Resource)?;
        receive.recv_timeout(Duration::from_secs(2)).map_err(|_| Error::Resource)?
    }

    pub fn frame(&self, id: PlayerId, frame: &str) -> Result<String, Error> {
        self.call(|reply| Request::Frame(id.get(), frame.into(), reply))
    }

    pub fn append(&self, id: PlayerId, frame: String) -> Result<String, Error> {
        self.call(|reply| Request::Append(id.get(), frame, reply))
    }
}

impl Server {
    pub fn set_resources(&self, root: PathBuf, database: PathBuf) -> anyhow::Result<()> {
        self.set_resource_list(root,database,None)
    }
    pub fn set_resource_list(&self,root:PathBuf,database:PathBuf,starts:Option<Vec<String>>)->anyhow::Result<()>{
        if self.shared.resources.get().is_some() { anyhow::bail!("resource host already configured"); }
        let (send, receive) = mpsc::sync_channel(128);
        let (ready, startup) = mpsc::sync_channel(1);
        let shared = Arc::downgrade(&self.shared);
        let mode = self.shared.mode;
        thread::Builder::new().name("darner-resources".into()).spawn(move || {
            let host=match starts{Some(starts)=>host::Host::with_starts(root,database,mode,Some(starts)),None=>host::Host::new(root,database,mode)};
            match host {
                Ok(host) => {
                    if ready.send(Ok(())).is_ok() { run(host, receive, shared); }
                },
                Err(error) => { if ready.send(Err(error)).is_err() { eprintln!("Resource startup receiver closed"); } },
            }
        })?;
        startup.recv().map_err(|_| anyhow::anyhow!("resource worker stopped during startup"))??;
        self.shared.resources.set(Service(send)).map_err(|_| anyhow::anyhow!("resource host already configured"))?;
        Ok(())
    }

    pub fn resource_console(&self) -> std::io::Result<()> {
        let Some(service) = self.shared.resources.get() else { return Ok(()); };
        let send = service.0.clone();
        thread::Builder::new().name("darner-console".into()).spawn(move || {
            for line in std::io::stdin().lock().lines() {
                match line {
                    Ok(line) => if send.send(Request::Console(line)).is_err() { break; },
                    Err(error) => { eprintln!("Console input failed: {error}"); break; },
                }
            }
        })?;
        Ok(())
    }
}

fn run(mut host: host::Host, receive: mpsc::Receiver<Request>, shared: Weak<Shared>) {
    let start = Instant::now();
    loop {
        let Some(server) = shared.upgrade() else { break; };
        let players = {
            let mut lobby = server.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby.expire(Instant::now(), server.mode);
            lobby.players.values().filter_map(|player| {
                let seat = lobby.seats.get(&player.id)?;
                if seat.left.is_some() { return None; }
                Some(ScriptPlayer { id: player.id.get(), name: player.name.clone(), identifier: seat.profile.map(|id| format!("{}:{id}",if id&(1u64<<63)!=0{"leonida"}else{"discord"})), coords: player.motion.and_then(|m| m.transform).map(|p| p.position()) })
            }).collect()
        };
        host.players(players);
        host.runtime.tick(start.elapsed(), Duration::from_millis(5));
        let requests = receive.recv_timeout(Duration::from_millis(10));
        let mut batch = Vec::new();
        match requests {
            Ok(request) => batch.push(request),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {},
        }
        batch.extend(receive.try_iter().take(31));
        for request in batch {
            // JOIN/RESUME may arrive while the worker was waiting for this request.
            // Refresh identities before dispatching any player event.
            let current = {
                let lobby = server.lobby.lock().unwrap_or_else(|e| e.into_inner());
                lobby.players.values().filter_map(|player| {
                    let seat = lobby.seats.get(&player.id)?;
                    if seat.left.is_some() { return None; }
                    Some(ScriptPlayer { id: player.id.get(), name: player.name.clone(), identifier: seat.profile.map(|id| format!("{}:{id}",if id&(1u64<<63)!=0{"leonida"}else{"discord"})), coords: player.motion.and_then(|m| m.transform).map(|p| p.position()) })
                }).collect()
            };
            host.players(current);
            match request {
                Request::Frame(id, frame, reply) => { if reply.send(host.frame(id, &frame)).is_err() { eprintln!("Resource reply receiver closed"); } },
                Request::Append(id, frame, reply) => { if reply.send(host.append(id, frame)).is_err() { eprintln!("Event reply receiver closed"); } },
                Request::Console(line) => if let Err(error) = host.console(&line) { eprintln!("Resource console failed: {error}"); },
            }
            apply(&server, host.outgoing());
        }
        apply(&server, host.outgoing());
        drop(server);
    }
}

fn apply(server: &Shared, actions: Vec<host::WorldAction>) {
    let mut lobby = server.lobby.lock().unwrap_or_else(|e| e.into_inner());
    for action in actions {
        match action {
            host::WorldAction::Character(id,ready)=>{
                let id=PlayerId::new(id);
                if server.mode==darner_session::Mode::FreeRoam {
                    if let Some(seat)=lobby.seats.get_mut(&id){seat.character_ready=ready&&seat.profile.is_some();if !seat.character_ready{seat.motion.restart();}}
                    if !ready{if let Some(player)=lobby.players.get_mut(&id){player.motion=None;}}
                }
            },
            host::WorldAction::Drop(id) => lobby.remove(PlayerId::new(id), server.mode),
            host::WorldAction::Teleport(id, coords) => {
                let id = PlayerId::new(id);
                if let Some(seat) = lobby.seats.get_mut(&id) { seat.motion.restart(); }
                if let Some(player) = lobby.players.get_mut(&id)
                    && let Some(motion) = &mut player.motion
                    && let Ok(pose) = darner_session::Transform::new(coords, 0.0)
                { motion.transform = Some(pose); }
            },
        }
    }
}
