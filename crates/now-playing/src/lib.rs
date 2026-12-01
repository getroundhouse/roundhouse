//! Each of [`pause`] and [`play_again`] waits on another process, so `dictation` calls them on a thread of its own.
//!
//! A Mac pauses its Now Playing app through `MediaRemote`, a private framework that answers only Apple's own programs.
//! `/usr/bin/perl` is one of them, and loads a library it's given, so [`pause`] starts perl with this crate as a
//! library, which the build script compiles with `perl_library` set. The part perl runs uses no crates.
//! `docs/decisions/pause-media-through-perl.md` says why, and `docs/reference/media-remote.md` what it depends on of
//! `MediaRemote`.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(not(any(target_os = "macos", windows)))]
mod elsewhere;
#[cfg(all(target_os = "macos", not(perl_library)))]
mod mac;
#[cfg(any(perl_library, all(target_os = "macos", test)))]
mod perl;
#[cfg(windows)]
mod windows;
// What perl and Windows decide, which is tested everywhere.
#[cfg(any(perl_library, windows, test))]
mod now_playing;

#[cfg(not(any(target_os = "macos", windows)))]
pub use elsewhere::{PAUSES, Paused, pause, play_again};
#[cfg(all(target_os = "macos", not(perl_library)))]
pub use mac::{PAUSES, Paused, pause, play_again};
#[cfg(windows)]
pub use windows::{PAUSES, Paused, pause, play_again};
