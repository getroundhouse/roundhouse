mod shows;

#[cfg(feature = "terminals")]
mod ghostty;
#[cfg(not(feature = "terminals"))]
mod stub;

#[cfg(feature = "terminals")]
pub(crate) use ghostty::TerminalsState;
pub use shows::TerminalShows;
#[cfg(not(feature = "terminals"))]
pub(crate) use stub::TerminalsState;
