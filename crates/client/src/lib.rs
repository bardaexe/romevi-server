//! The in-game ROME VI client. The game runtime loads this DLL (`ROMEVI_CLIENT_DLL`) and calls
//! `romevi_attach_host_v1` before the game starts.
pub use romevi_abi as abi;
pub mod launcher;
