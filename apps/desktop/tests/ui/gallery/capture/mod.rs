#![cfg(test)]

mod dictating;
mod files;
mod finding;
mod opening;
mod paired_hub;
mod picture;
mod proposals;
mod recording;
mod scrollbar;
mod stopped_hub;
mod voice;

pub(crate) use finding::{FoundBothWays, copied_whole, found_both_ways};
pub(crate) use opening::THIS_MAC;
use opening::open;
pub(crate) use picture::{take, take_with_its_window};
pub(crate) use recording::{Done, Pointer, record};

mod driver;
use driver::{Driver, TIMEOUT, id_in, selected_pane};
pub(crate) use spec_screens::Picture;
