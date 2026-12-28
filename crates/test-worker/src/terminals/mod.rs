mod running;
mod shows;

#[cfg(feature = "terminals")]
mod ghostty;
#[cfg(not(feature = "terminals"))]
mod stub;

#[cfg(feature = "terminals")]
pub(crate) use ghostty::{Screen, Terminal};
pub(crate) use running::TerminalsState;
pub use shows::TerminalShows;
#[cfg(not(feature = "terminals"))]
pub(crate) use stub::{Screen, Terminal};
