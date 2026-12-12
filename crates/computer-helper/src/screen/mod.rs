//! Where a chat's windows are. On a Mac, a display the helper makes, which it moves each one onto. Elsewhere, the
//! person's desktop, wherever the app puts them.

#[cfg(not(target_os = "macos"))]
mod desktop;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(not(target_os = "macos"))]
pub(super) use desktop::Screen;
#[cfg(target_os = "macos")]
pub(super) use macos::Screen;
