//! Bounded transport between a network owner and a thread-affine Lua DLL host.
use std::{collections::VecDeque, sync::{Mutex, OnceLock}};
use romevi_session::resource::{Event, MAX_PENDING, cache::CachedResource};
pub mod network;
pub mod runtime;

#[derive(Default)]
struct Hub { generation: u64, session: Option<Session> }
struct Session {
    generation: u64,
    bundles: Option<Vec<CachedResource>>,
    incoming: VecDeque<Event>,
    outgoing: VecDeque<Event>,
}
pub(crate) enum Poll {
    Busy,
    Offline,
    Ready { generation: u64, bundles: Option<Vec<CachedResource>>, incoming: Vec<Event> },
}
static HUB: OnceLock<Mutex<Hub>> = OnceLock::new();
static LOGGER:OnceLock<fn(&str,&str)>=OnceLock::new();
pub fn register_logger(logger:fn(&str,&str))->bool{LOGGER.set(logger).is_ok()}
pub(crate) fn log(resource:&str,message:&str){if let Some(logger)=LOGGER.get(){logger(resource,message);}}
/// Submit a registered server command using the current authenticated session.
pub fn command(text:&str)->bool {
    if text.is_empty()||text.len()>1023||text.chars().any(char::is_control){return false;}
    let text=if text.starts_with('/'){text.to_owned()}else{format!("/{text}")};
    let Ok(event)=Event::new("dar:chatCommand",vec![serde_json::json!(text)]) else{return false;};
    let Ok(mut hub)=hub().try_lock() else{return false;};
    let Some(generation)=hub.session.as_ref().map(|session|session.generation) else{return false;};
    hub.outgoing(generation,event)
}
/// Send proximity text through the same authenticated resource queue as Lua.
pub fn chat(text:&str)->bool{
    if text.trim().is_empty()||text.len()>1023||text.chars().count()>240||text.chars().any(char::is_control){return false;}
    let Ok(event)=Event::new("dar:chatSend",vec![serde_json::json!(text)]) else{return false;};
    let Ok(mut hub)=hub().try_lock() else{return false;};
    let Some(generation)=hub.session.as_ref().map(|session|session.generation) else{return false;};
    hub.outgoing(generation,event)
}
fn hub() -> &'static Mutex<Hub> { HUB.get_or_init(Mutex::default) }

pub fn wanted() -> bool { std::env::var("ROMEVI_SCRIPTS").is_ok_and(|value|value=="1") }

impl Hub {
    fn begin(&mut self, bundles: Vec<CachedResource>) -> Result<u64,romevi_session::Error> {
        self.generation=self.generation.checked_add(1).ok_or(romevi_session::Error::BadFrame)?;
        self.session=Some(Session {generation:self.generation,bundles:Some(bundles),incoming:VecDeque::new(),outgoing:VecDeque::new()});
        Ok(self.generation)
    }
    fn end(&mut self, generation: u64) {
        if self.session.as_ref().is_some_and(|session|session.generation==generation) { self.session=None; }
    }
    fn outgoing(&mut self, generation: u64, event: Event) -> bool {
        let Some(session)=self.session.as_mut().filter(|session|session.generation==generation) else {return false;};
        if session.outgoing.len()>=MAX_PENDING {return false;}
        session.outgoing.push_back(event);true
    }
}

pub(crate) fn poll() -> Poll {
    let Ok(mut hub)=hub().try_lock() else {return Poll::Busy;};
    let Some(session)=&mut hub.session else {return Poll::Offline;};
    Poll::Ready {generation:session.generation,bundles:session.bundles.take(),incoming:session.incoming.drain(..).collect()}
}
pub(crate) fn outgoing(generation: u64,event: Event) -> bool {
    hub().try_lock().is_ok_and(|mut hub|hub.outgoing(generation,event))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconnect_discards_old_events_and_late_shutdown_cannot_close_new_session() {
        let mut hub=Hub::default();
        let old=hub.begin(Vec::new()).unwrap();
        assert!(hub.outgoing(old,Event::new("chat:send",vec![]).unwrap()));
        let new=hub.begin(Vec::new()).unwrap();
        hub.end(old);
        assert!(!hub.outgoing(old,Event::new("chat:send",vec![]).unwrap()));
        let session=hub.session.as_ref().unwrap();
        assert_eq!(session.generation,new);
        assert!(session.outgoing.is_empty());
    }
    #[test]
    fn outgoing_queue_is_bounded_and_preserves_order() {
        let mut hub=Hub::default();let generation=hub.begin(Vec::new()).unwrap();
        for id in 0..MAX_PENDING {assert!(hub.outgoing(generation,Event::new("chat:send",vec![serde_json::json!(id)]).unwrap()));}
        assert!(!hub.outgoing(generation,Event::new("chat:send",vec![]).unwrap()));
        let mut session=hub.session.take().unwrap();
        assert_eq!(session.outgoing.pop_front().unwrap().args,vec![serde_json::json!(0)]);
        assert_eq!(session.outgoing.pop_back().unwrap().args,vec![serde_json::json!(MAX_PENDING-1)]);
    }
}
