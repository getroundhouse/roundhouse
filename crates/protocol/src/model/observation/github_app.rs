use serde::{Deserialize, Serialize};

use crate::model::{GithubAppSlug, GithubUser};

/// What GitHub says of an app, as `GET /app` answers when asked with the app's key.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GithubAppSaid {
    /// Installed from `https://github.com/apps/{slug}`, and its bot is named for it.
    pub slug: GithubAppSlug,
    pub name: String,
    pub owner: GithubUser,
}
