mod dictating;
mod files;
mod finding;
mod local_failure;
mod opening;
mod paired_hub;
mod picture;
mod pointer;
mod proposals;
mod recording;
mod stopped_hub;
#[cfg(test)]
mod transcript;
mod voice;

pub(crate) use opening::THIS_MAC;
use opening::open;
#[cfg(test)]
pub(crate) use picture::take;
pub(crate) use picture::take_with_its_window;
pub use recording::{Done, Pointer, record};
#[cfg(test)]
pub(crate) use transcript::{FoundBothWays, copied_whole, found_both_ways};

mod driver;
use driver::{Driver, TIMEOUT, id_in, selected_pane};
pub(crate) use spec_screens::Picture;
