//! NUI: the pages (`ui_page`) of a server's resources, shown over the game.
//!
//! The game does not run a browser. `romevi-nui.exe`, a process of its own beside the game,
//! does: it loads every resource's page in one off-screen view (each in a frame of its own,
//! as on FiveM), and hands the picture to the game through shared memory ([`shm`]). The game
//! (`romevi-client.dll`) tells it what to load and what the server said, and gives it the
//! mouse and keyboard while a page has the focus ([`ipc`]). A page's files come from the
//! player's cache through a web server on this machine only ([`web`]), which also takes the
//! page's callbacks (`fetch('https://<resource>/<name>')`).
//!
//! The engine is Servo, behind the `engine` feature; nothing else here depends on it. Its sound
//! and video (feature `media`) play in the host's process, at the level the game sets ([`audio`]).
pub mod audio;
pub mod ipc;
#[cfg(windows)]
pub mod shm;
pub mod web;
