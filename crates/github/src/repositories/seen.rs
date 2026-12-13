use protocol::client::ApiError;
use protocol::model::GithubToken;
use serde_json::Value;

use super::RepositoryFound;
use super::read::found;
use crate::pull_requests::{Spent, failed, incomplete, string};
use crate::{Github, Leaving};

/// The most GitHub gives a page.
pub(super) const A_PAGE: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenPage {
    pub repositories: Vec<Seen>,
    /// `None` on the last.
    pub next: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub found: RepositoryFound,
    pub private: bool,
    pub picture: Option<String>,
}

impl Github {
    /// The first page, or the one that starts `after`. The person waits on it, so it leaves nothing of GitHub's limit.
    pub async fn repositories_seen(&self, token: &GithubToken, after: Option<&str>) -> Result<SeenPage, ApiError> {
        let mut spent = Spent::new(Leaving::Nothing);
        let answer = self.spend(token, &query(after), &mut spent).await?;
        page(&answer)
    }
}

pub(super) fn query(after: Option<&str>) -> String {
    let after = after.map_or_else(String::new, |after| format!(",after:{}", Value::String(after.to_owned())));
    let affiliations = "[OWNER,COLLABORATOR,ORGANIZATION_MEMBER]";
    format!(
        "query {{ viewer {{ repositories(first:{A_PAGE}{after},affiliations:{affiliations},\
         ownerAffiliations:{affiliations},orderBy:{{field:NAME,direction:ASC}}) {{ \
         nodes {{ id nameWithOwner url sshUrl isPrivate owner {{ avatarUrl(size:64) }} }} pageInfo {{ hasNextPage endCursor }} }} }} \
         rateLimit {{ limit remaining resetAt }} }}"
    )
}

fn page(answer: &Value) -> Result<SeenPage, ApiError> {
    if let Some(error) = answer["errors"].as_array().and_then(|errors| errors.first()) {
        return Err(failed(error));
    }
    let connection = &answer["data"]["viewer"]["repositories"];
    let nodes = connection["nodes"].as_array().ok_or_else(incomplete)?;
    let repositories = nodes
        .iter()
        .map(|node| {
            let found = found(node)?;
            let picture = node["owner"]["avatarUrl"]
                .as_str()
                .filter(|url| protocol::model::public_github_picture(url))
                .map(str::to_owned);
            Ok(Seen { found, picture, private: node["isPrivate"].as_bool().ok_or_else(incomplete)? })
        })
        .collect::<Result<_, ApiError>>()?;
    let next = match connection["pageInfo"]["hasNextPage"].as_bool() {
        Some(true) => Some(string(&connection["pageInfo"], "endCursor")?),
        Some(false) => None,
        None => return Err(incomplete()),
    };
    Ok(SeenPage { repositories, next })
}
