//! Private resource service. Lua and SQLite live on a single bounded-tick worker.
use std::{io::BufRead, path::PathBuf, sync::{Arc, Weak, mpsc}, thread, time::{Duration, Instant}};
use darner_script::ScriptPlayer;
use darner_session::{Error, PlayerId};
use crate::{Server, Shared};
mod catalog;
pub use catalog::Assets;
mod host;
mod storage;
mod entry;
mod population;
mod security_audit;
#[cfg(test)]
mod population_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod character_tests;
#[cfg(test)]
mod respawn_tests;
#[cfg(test)]
mod esx_tests;
#[cfg(test)]
mod sdk_tests;
#[cfg(test)]
mod chat_tests;
#[cfg(test)]
mod phone_tests;
#[cfg(test)]
mod moderation_tests;

enum Request {
    #[cfg(test)]
    Stop(mpsc::SyncSender<()>),
    Frame(u64,u64,String,mpsc::SyncSender<Result<String, Error>>),
    Append(u64, String, mpsc::SyncSender<Result<String, Error>>),
    Console(String),
}

pub(crate) struct Service(mpsc::SyncSender<Request>);

impl Service {
    #[cfg(test)]
    fn stop_for_test(&self){
        let (send,receive)=mpsc::sync_channel(1);
        self.0.send(Request::Stop(send)).expect("resource worker accepts stop");
        receive.recv_timeout(Duration::from_secs(3)).expect("resource database closed");
    }
    fn call(&self, build: impl FnOnce(mpsc::SyncSender<Result<String, Error>>) -> Request) -> Result<String, Error> {
        let (send, receive) = mpsc::sync_channel(1);
        self.0.try_send(build(send)).map_err(|_| Error::Resource)?;
        receive.recv_timeout(Duration::from_secs(2)).map_err(|_| Error::Resource)?
    }

    pub fn frame(&self, id: PlayerId,connection:u64,frame: &str) -> Result<String, Error> {
        self.call(|reply| Request::Frame(id.get(),connection,frame.into(),reply))
    }

    pub fn append(&self, id: PlayerId, frame: String) -> Result<String, Error> {
        self.call(|reply| Request::Append(id.get(), frame, reply))
    }
}

impl Server {
    /// Starts the resources server.cfg lists (`ensure`), in order, from `root`.
    pub fn set_resource_list(&self,root:PathBuf,database:PathBuf,starts:Vec<String>)->anyhow::Result<()>{
        self.set_resources_with_assets(root,database,starts,Assets::new())
    }

    /// As `set_resource_list`; a name in `assets` (protected assets from the portal, kept only
    /// in memory) is used before a folder of the same name.
    pub fn set_resources_with_assets(&self,root:PathBuf,database:PathBuf,starts:Vec<String>,assets:Assets)->anyhow::Result<()>{
        if self.shared.resources.get().is_some() { anyhow::bail!("resource host already configured"); }
        let (send, receive) = mpsc::sync_channel(128);
        let (ready, startup) = mpsc::sync_channel(1);
        let shared = Arc::downgrade(&self.shared);
        let mode = self.shared.mode;
        thread::Builder::new().name("darner-resources".into()).spawn(move || {
            let host=host::Host::with_assets(root,database,mode,starts,assets,Some(shared.clone()));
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
                Some(ScriptPlayer { id: player.id.get(), name: player.name.clone(), identifier: seat.profile.map(|id| format!("{}:{id}",if id&(1u64<<63)!=0{"leonida"}else{"discord"})), coords: player.motion.and_then(|m| m.transform).map(|p| p.position()), dead: player.motion.and_then(|m|m.transform).map(|pose|pose.action().has(darner_session::action::DEAD)||pose.combat().is_some_and(|combat|combat.health==0)) })
            }).collect()
        };
        host.players(players);
        synchronize_connections(&server,&mut host);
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
                    Some(ScriptPlayer { id: player.id.get(), name: player.name.clone(), identifier: seat.profile.map(|id| format!("{}:{id}",if id&(1u64<<63)!=0{"leonida"}else{"discord"})), coords: player.motion.and_then(|m| m.transform).map(|p| p.position()), dead: player.motion.and_then(|m|m.transform).map(|pose|pose.action().has(darner_session::action::DEAD)||pose.combat().is_some_and(|combat|combat.health==0)) })
                }).collect()
            };
            host.players(current);
            synchronize_connections(&server,&mut host);
            match request {
                #[cfg(test)]
                Request::Stop(reply)=>{
                    drop(host);drop(server);
                    if reply.send(()).is_err(){eprintln!("Resource shutdown receiver closed");}
                    return;
                },
                Request::Frame(id,connection,frame,reply) => {
                    let current=server.lobby.lock().is_ok_and(|lobby|lobby.seats.get(&PlayerId::new(id)).is_some_and(|seat|seat.connection==connection&&seat.left.is_none()));
                    let response=if current{host.connection(id,connection);host.frame(id,&frame)}else{Err(Error::Key)};
                    if current&&response.is_err(){server.audit.refusal("resource_refused",id,"resource request refused by server validation");}
                    if reply.send(response).is_err(){eprintln!("Resource reply receiver closed");}
                },
                Request::Append(id, frame, reply) => { if reply.send(host.append(id, frame)).is_err() { eprintln!("Event reply receiver closed"); } },
                Request::Console(line) => if let Err(error) = host.console(&line) { eprintln!("Resource console failed: {error}"); },
            }
            apply(&server,&mut host);
        }
        apply(&server,&mut host);
        drop(server);
    }
}

fn synchronize_connections(server:&Shared,host:&mut host::Host){
    let connections=server.lobby.lock().map(|lobby|lobby.seats.iter().filter(|(_,seat)|seat.left.is_none()&&seat.connection!=0).map(|(id,seat)|(id.get(),seat.connection)).collect::<Vec<_>>()).unwrap_or_default();
    for (id,connection) in connections{host.connection(id,connection);}
}

fn apply(server:&Shared,host:&mut host::Host){
    let actions=host.outgoing();let mut confirmations=Vec::new();let mut moderation=Vec::new();
    let mut lobby = server.lobby.lock().unwrap_or_else(|e| e.into_inner());
    for action in actions {
        match action {
            host::WorldAction::Moderate(command)=>moderation.push(command),
            host::WorldAction::Enter{player,connection,prepared}=>{
                let id=PlayerId::new(player);let epoch=lobby.world_epoch;
                if server.mode==darner_session::Mode::FreeRoam {
                    if let Some(seat)=lobby.seats.get_mut(&id).filter(|seat|seat.profile.is_some()&&seat.connection==connection&&seat.left.is_none()&&seat.loaded==Some(epoch)){
                        if !seat.character_ready{
                            if !seat.motion.authorize_teleport(prepared.spawn,Instant::now()){continue;}
                            seat.character_ready=true;
                            if let Some(player)=lobby.players.get_mut(&id){player.motion=Some(darner_session::Motion{sequence:0,transform:Some(prepared.spawn)});}
                        }
                        confirmations.push((player,prepared));
                    }
                }
            },
            host::WorldAction::Character(id,ready)=>{
                let id=PlayerId::new(id);
                if server.mode==darner_session::Mode::FreeRoam {
                    if let Some(seat)=lobby.seats.get_mut(&id){seat.character_ready=ready&&seat.profile.is_some();if !seat.character_ready{seat.motion.restart();}}
                    if !ready{if let Some(player)=lobby.players.get_mut(&id){player.motion=None;}}
                }
            },
            host::WorldAction::Teleport(id, coords) => {
                let id = PlayerId::new(id);
                let Ok(pose)=darner_session::Transform::new(coords,0.0) else{continue;};
                if !lobby.seats.get_mut(&id).is_some_and(|seat|seat.motion.authorize_teleport(pose,Instant::now())){continue;}
                if let Some(player) = lobby.players.get_mut(&id)
                    && let Some(motion) = &mut player.motion
                { motion.transform = Some(pose); }
            },
        }
    }
    drop(lobby);
    for command in moderation{
        let source=command.source;
        match server.moderate(command){
            Ok(message)=>host.system(source,&message),
            Err(error)=>{eprintln!("Moderation command failed: {error:#}");host.system(source,"Moderation failed; check the target and server console.");},
        }
    }
    for (id,prepared) in confirmations{host.entered(id,&prepared);}
}
