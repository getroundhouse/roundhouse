//! Declarative [`World`] builder and [`TestHub`] harness seeding a real in-memory `hub::Hub` with stand-in workers
//! and an in-memory client pipe.

mod attachments;
mod chats;
mod seed;
mod types;
mod wire_setup;
mod workers;

pub use seed::TestHub;
pub use types::{
    BUILD, BUILD_NUMBER, GithubSays, HOUR_MS, HubBuild, NOW_MS, PairingWorld, RepositoriesSaid, ToolServerSaveWorld,
    World,
};
