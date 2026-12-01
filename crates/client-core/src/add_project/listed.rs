use protocol::client::github_repositories::GithubRepositorySeen;

use super::Turn;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Listed {
    NoAccount,
    Reading,
    /// Empty when nothing matches. It's shown until the first page of a search typed since comes.
    Read {
        turn: Turn,
        repositories: Vec<GithubRepositorySeen>,
        /// `None` once it's all read.
        after: Option<String>,
        reading_more: bool,
        /// Why the next page couldn't be read, after which no more is asked for.
        more_failed: Option<String>,
    },
    Failed(String),
}

impl Listed {
    pub fn repositories(&self) -> &[GithubRepositorySeen] {
        match self {
            Listed::Read { repositories, .. } => repositories,
            Listed::NoAccount | Listed::Reading | Listed::Failed(_) => &[],
        }
    }

    pub fn has_more(&self) -> bool {
        matches!(self, Listed::Read { after: Some(_), .. })
    }
}
