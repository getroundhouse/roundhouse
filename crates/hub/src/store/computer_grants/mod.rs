//! What people have let agents do on a computer without asking again. Each permission for a client also names the
//! access the client gave the hub, so one from before the client turned its access off counts for nothing.

mod rows;
#[cfg(test)]
mod tests;

pub(super) use rows::chat_closed_on;
