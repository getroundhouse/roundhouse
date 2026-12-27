//! Only the person at this computer can let a hub ask to run commands here.

mod hosts;
mod settings;

pub use hosts::start;
pub(crate) use hosts::{allow, host, this_computers_name};
pub(crate) use settings::AllowedHubs;
