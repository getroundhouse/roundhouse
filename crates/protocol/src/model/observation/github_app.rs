use serde::{Deserialize, Serialize};

use crate::model::{GithubAppSlug, GithubUser};

/// As `GET /app` answers the app, asking with its key.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GithubAppSaid {
    /// Installed from `https://github.com/apps/{slug}`, and its bot is named for it.
    pub slug: GithubAppSlug,
    pub name: String,
    pub owner: GithubUser,
}
