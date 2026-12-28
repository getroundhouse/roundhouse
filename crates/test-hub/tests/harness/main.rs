//! Tests of [`test_hub`] itself: the real hub in memory, the pipe a client connects through, what the wire holds back
//! or hangs up on, the stand-in worker's files and terminals, scripted agents, and the stand-ins the hub is given.
#![cfg(test)]

mod account_choices;
mod client_feeds;
mod files_read_back;
mod following;
mod marks;
mod outline;
mod proposals;
mod replies_heard;
mod scripted_agent;
mod terminal_reads;
mod titles;
mod whole;
mod windows;
mod workspaces;
