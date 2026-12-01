//! What the dialog's list shows: the repositories read so far for what's searched, or why there are none.

use protocol::client::github_repositories::GithubRepositorySeen;

/// What the list of repositories shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Listed {
    /// The hub has no GitHub account connected, so there's nothing to list, and nothing is asked.
    NoAccount,
    /// The first page for what's searched is on its way, with nothing read before it to show meanwhile.
    Reading,
    /// What's been read for what's searched, a page at a time, which is empty when nothing matches.
    Read {
        repositories: Vec<GithubRepositorySeen>,
        /// Where the next page starts, to ask for as the list is scrolled to its end, or `None` once it's all read.
        after: Option<String>,
        /// Whether the next page is on its way.
        reading_more: bool,
    },
    /// The hub couldn't list them, in words for a person, such as when GitHub can't be read.
    Failed(String),
}

impl Listed {
    /// The repositories listed now, which are none unless they've been read.
    pub fn repositories(&self) -> &[GithubRepositorySeen] {
        match self {
            Listed::Read { repositories, .. } => repositories,
            Listed::NoAccount | Listed::Reading | Listed::Failed(_) => &[],
        }
    }

    /// Whether the hub has more to list after what's read, which a view shows it's reading as it's scrolled to.
    pub fn has_more(&self) -> bool {
        matches!(self, Listed::Read { after: Some(_), .. })
    }
}
