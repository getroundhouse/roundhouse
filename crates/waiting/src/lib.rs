//! Wait for a condition with [`thread::wait`] or [`task::wait`], a fallible check with [`thread::wait_ok`] or
//! [`task::wait_ok`], or a signal with [`task::for_signal`].
//! For a blocking receiver, use `rx.recv_timeout(waiting::LIMIT).expect("the worker to reply")`.

#![warn(clippy::wildcard_enum_match_arm)]

mod gate;
pub use gate::Gate;
mod pace;
pub use pace::LIMIT;
pub mod task;
pub mod thread;
