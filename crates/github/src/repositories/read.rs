use protocol::client::ApiError;
use protocol::model::{GithubRepositoryId, GithubRepositoryName, GithubRepositorySaid, GithubToken, RepoUrl};
use serde_json::Value;

use super::query::{ASKS_A_QUERY, RepositoryAsk, alias, query};
use crate::pull_requests::{Spent, failed, incomplete, string};
use crate::{Github, Leaving, RateLimit};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositoryFound {
    pub id: GithubRepositoryId,
    pub said: GithubRepositorySaid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RepositoryAnswer {
    Found(RepositoryFound),
    /// None the token can see. `said` is GitHub's own words, which the person is shown, such as
    /// `Could not resolve to a Repository with the name 'o/r'.`
    NotFound {
        said: String,
    },
}

#[derive(Debug)]
pub struct RepositoriesRead {
    /// In the order asked.
    pub answers: Vec<Result<RepositoryAnswer, ApiError>>,
    pub rate_limit: Option<RateLimit>,
    pub refused: bool,
}

impl Github {
    pub async fn read_repositories(
        &self,
        token: &GithubToken,
        asks: &[RepositoryAsk],
        leaving: Leaving,
    ) -> RepositoriesRead {
        let mut spent = Spent::new(leaving);
        let mut answers = Vec::with_capacity(asks.len());
        for batch in asks.chunks(ASKS_A_QUERY) {
            match self.spend(token, &query(batch), &mut spent).await {
                Ok(answer) => answers.extend(taken(&answer, batch.len())),
                Err(error) => answers.extend(batch.iter().map(|_| Err(error.clone()))),
            }
        }
        RepositoriesRead { answers, rate_limit: spent.rate_limit, refused: spent.refused }
    }
}

pub(super) fn taken(answer: &Value, asked: usize) -> Vec<Result<RepositoryAnswer, ApiError>> {
    let mut said: Vec<Option<Result<RepositoryAnswer, ApiError>>> = vec![None; asked];
    for error in answer["errors"].as_array().into_iter().flatten() {
        let path: Vec<&str> = error["path"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let Some(at) = (0..asked).find(|at| path.first() == Some(&alias(*at).as_str())) else {
            return vec![Err(failed(error)); asked];
        };
        let missing = path.len() == 1 && error["type"] == "NOT_FOUND";
        if missing {
            let words = error["message"].as_str().unwrap_or(NOTHING_MORE);
            said[at].get_or_insert(Ok(RepositoryAnswer::NotFound { said: words.to_owned() }));
        } else {
            said[at] = Some(Err(failed(error)));
        }
    }
    said.into_iter()
        .enumerate()
        .map(|(at, said)| said.unwrap_or_else(|| answered(&answer["data"][alias(at)])))
        .collect()
}

const NOTHING_MORE: &str = "GitHub said nothing more";

/// `node(id:)` answers an empty object for an ID that's something other than a repository.
fn answered(node: &Value) -> Result<RepositoryAnswer, ApiError> {
    if node.as_object().is_some_and(serde_json::Map::is_empty) {
        return Ok(RepositoryAnswer::NotFound { said: NOTHING_MORE.to_owned() });
    }
    found(node).map(RepositoryAnswer::Found)
}

pub(super) fn found(node: &Value) -> Result<RepositoryFound, ApiError> {
    if node.is_null() {
        return Err(incomplete());
    }
    let address = |key: &str| string(node, key).and_then(|url| RepoUrl::try_from(url).map_err(|_| incomplete()));
    let repository = GithubRepositoryName::try_from(string(node, "nameWithOwner")?).map_err(|_| incomplete())?;
    let said = GithubRepositorySaid { repository, https: address("url")?, ssh: address("sshUrl")? };
    Ok(RepositoryFound { id: string(node, "id")?.into(), said })
}
