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

/// Octocrab's default connector reads the system's certificates even for the stand-in's plain HTTP. A busy Mac
/// can fail that read before the stand-in gets a single request.
pub(crate) fn client(api: &str) -> Option<octocrab::Octocrab> {
    use hyper_util::client::legacy::Client;
    use hyper_util::rt::TokioExecutor;
    use octocrab::service::middleware::base_uri::BaseUriLayer;
    use octocrab::{AuthState, OctocrabBuilder};

    let base = api.parse::<http::Uri>().ok()?;
    if base.scheme_str() != Some("http") || base.host() != Some("127.0.0.1") {
        return None;
    }
    let http = Client::builder(TokioExecutor::new()).build_http();
    let Ok(client) = OctocrabBuilder::new_empty()
        .with_service(http)
        .with_layer(&BaseUriLayer::new(base))
        .with_auth(AuthState::None)
        .build();
    Some(client)
}
