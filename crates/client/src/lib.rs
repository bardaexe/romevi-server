//! The in-game LeonidaMP client. The game runtime loads this DLL (`LEONIDA_CLIENT_DLL`) and calls
//! `leonida_attach_host_v1` before the game starts.
pub mod abi;
pub mod launcher;
