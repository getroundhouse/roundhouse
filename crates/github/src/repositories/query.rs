use protocol::model::{GithubRepositoryId, GithubRepositoryName};

use crate::pull_requests::named;

/// Each is one object of four fields, so a query costs a point.
pub(super) const ASKS_A_QUERY: usize = 100;

const READ: &str = "id nameWithOwner url sshUrl";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RepositoryAsk {
    Named(GithubRepositoryName),
    /// Whatever it's called now.
    Id(GithubRepositoryId),
}

pub(super) fn query(asks: &[RepositoryAsk]) -> String {
    let asked: Vec<String> = asks
        .iter()
        .enumerate()
        .map(|(at, ask)| match ask {
            RepositoryAsk::Named(repository) => {
                format!("{}: repository({}) {{ {READ} }}", alias(at), named(repository))
            }
            RepositoryAsk::Id(id) => {
                let id = serde_json::Value::String(id.as_str().to_owned());
                format!("{}: node(id:{id}) {{ ... on Repository {{ {READ} }} }}", alias(at))
            }
        })
        .collect();
    format!("query {{ {} rateLimit {{ limit remaining resetAt }} }}", asked.join(" "))
}

pub(super) fn alias(at: usize) -> String {
    format!("g{at}")
}
