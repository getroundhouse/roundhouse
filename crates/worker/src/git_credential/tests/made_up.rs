use std::path::Path;

use protocol::model::GithubToken;
use protocol::worker::{GitCredential, GitIdentity};

use super::super::files::Files;

/// Whose helper has a space in its path.
pub(super) fn files(state: &Path) -> Files {
    Files::new(state, vec!["/opt/Round House/roundhoused".into(), "git-credential".into(), "--".into()])
}

pub(super) fn ada() -> GitCredential {
    GitCredential { username: "ada".into(), token: GithubToken::new("made-up"), identity: None }
}

pub(super) fn installation() -> GitCredential {
    GitCredential {
        username: "x-access-token".into(),
        token: GithubToken::new("made-up"),
        identity: Some(GitIdentity {
            name: "ada-roundhouse[bot]".to_string(),
            email: "41+ada-roundhouse[bot]@users.noreply.github.com".to_string(),
        }),
    }
}
