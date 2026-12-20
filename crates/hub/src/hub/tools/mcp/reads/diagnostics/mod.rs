//! Build both agent reads from the hub's authorized records and the shared diagnostic history.

mod current;
mod page;
mod sections;
mod snapshot;
mod summary;
#[cfg(test)]
mod tests;
mod timeline;
mod window;

pub(super) use current::current;
pub(super) use sections::Section;
use sections::{Detail, Selection};
use summary::{Chat, Connection, Snapshot, Worker};
pub(super) use timeline::events;
pub(super) use window::Window;
