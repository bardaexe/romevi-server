//! The in-game ROME VI client. The game runtime loads this DLL (`LEONIDA_CLIENT_DLL`) and calls
//! `leonida_attach_host_v1` before the game starts.
pub use leonidamp_abi as abi;
pub mod launcher;
