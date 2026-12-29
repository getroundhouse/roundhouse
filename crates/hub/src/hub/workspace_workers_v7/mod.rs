//! A workspace's chats, worktree operations and terminals share one admitted worker connection.

mod acquiring;
mod chats;
#[cfg(test)]
mod command_tests;
#[cfg(test)]
mod final_events_tests;
#[cfg(test)]
mod leaving_tests;
#[cfg(test)]
mod stand_in;
mod start;
mod stopping;
#[cfg(test)]
mod stopping_tests;
#[cfg(test)]
mod stuck_start_tests;
#[cfg(test)]
mod tests;

pub(super) use start::Start;
