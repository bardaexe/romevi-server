//! The in-game ROME VI client. The game runtime loads this DLL (`ROMEVI_CLIENT_DLL`), tells it the
//! save scope (`romevi_storage_context_v1`) and calls `romevi_attach_host_v1` before the game starts.
pub use romevi_abi as abi;
pub mod attach;
mod blasts;
pub mod compose;
mod fatal;
mod features;
mod fight;
mod hits;
mod ingame;
pub mod launcher;
mod local;
mod log;
mod natives;
pub mod nui;
mod objects;
mod others;
mod pages;
mod peds;
mod profile_prompt;
mod scripts;
pub mod session;
pub mod settings;
pub mod storage;
mod streets;
mod telemetry;
mod vehicles;
mod world;
