//! Seeding on [`Hub`] for in-memory tests, which writes what a test chooses and tells clients of it as the hub tells of
//! each change, and the hooks a test reads or drives the hub through. Rich fixture builders stay outside `hub`.

mod accounts;
mod chats;
mod hooks;
mod records;
mod tool_servers;
