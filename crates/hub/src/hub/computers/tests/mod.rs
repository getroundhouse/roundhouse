//! A desktop serving commands over an in-memory connection.

mod asking;
#[cfg(unix)]
mod commands;
mod desk;
mod working;

pub(in crate::hub) use desk::Desk;
use working::{Settled, Working, refused};
