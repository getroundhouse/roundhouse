//! A stand-in for GitHub on 127.0.0.1, serving its API, device flow and git at one address. It answers as the test
//! says, and keeps what it was asked.
#![expect(clippy::unwrap_used, reason = "only tests use it, so failing loudly is what it should do")]

mod answer;
pub use answer::Answer;
pub use waiting::Gate;
mod apps;
pub use apps::Installed;
mod made_up_key;
mod pull_requests;
pub(crate) use made_up_key::MADE_UP_APP_KEY;
pub use pull_requests::{PullRequestState, PullRequests};
mod references;
pub use references::References;
mod repositories;
pub use repositories::Repositories;
mod script;
mod stacks_and_checks;
pub use script::Script;
mod serving;
pub use serving::StandIn;
