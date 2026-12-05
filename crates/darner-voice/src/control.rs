//! Small shared state for the render/input thread; audio never runs here.
use std::{collections::BTreeMap, sync::{Mutex,OnceLock}, time::Instant};

#[derive(Clone,Debug)]
pub struct Status { pub enabled:bool, pub transmitting:bool, pub message:String }
#[derive(Clone,Debug)]
pub struct Scene { pub listener:[f32;3], pub heading:f32, pub speakers:BTreeMap<u64,[f32;3]> }
#[derive(Clone,Debug)]
pub struct LipSync {pub utterance:u64,pub started:Instant,pub visemes:Vec<crate::speech::Viseme>}
pub(crate) struct State {
    pub held:bool,
    pub scene:Option<(Instant,Scene)>,
    pub status:Status,
    pub reply:Option<String>,
    pub lips:Option<LipSync>,
}
pub(crate) fn state() -> &'static Mutex<State> {
    static STATE:OnceLock<Mutex<State>>=OnceLock::new();
    STATE.get_or_init(||Mutex::new(State { held:false,scene:None,status:Status {enabled:false,transmitting:false,message:"Voice off".into()},reply:None,lips:None }))
}
pub fn set_push_to_talk(held:bool) {
    let mut state=state().lock().unwrap_or_else(|e|e.into_inner());
    state.held=held;
    if !held {state.status.transmitting=false;}
}
pub fn update_scene(scene:Scene) {
    state().lock().unwrap_or_else(|e|e.into_inner()).scene=Some((Instant::now(),scene));
}
pub fn status() -> Status {state().lock().unwrap_or_else(|e|e.into_inner()).status.clone()}
pub fn lip_sync()->Option<LipSync> {state().lock().unwrap_or_else(|e|e.into_inner()).lips.clone()}
pub fn speak_reply(text:&str) {
    if text.len()<=512 && !text.trim().is_empty() {state().lock().unwrap_or_else(|e|e.into_inner()).reply=Some(text.into());}
}
