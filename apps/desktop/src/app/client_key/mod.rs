//! The desktop app's own secret key, one identity for every hub, kept only in the system's credential store, as
//! `device_key` keeps it. The app connects to no hub, this computer's included, while the store can't give it, and asks
//! the store again on the next try.

mod gpuis;
mod started;
#[cfg(test)]
mod tests;

pub(crate) use started::start;
