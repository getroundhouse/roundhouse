//! Where a chat's windows are. On a Mac, a display the helper makes, which it moves each one onto. On Windows, the
//! person's desktop, wherever the app puts them.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub(super) use macos::Screen;
#[cfg(target_os = "windows")]
pub(super) use windows::Screen;
