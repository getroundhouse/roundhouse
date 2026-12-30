use std::borrow::Cow;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::super::{GithubAppSlug, GithubUsername};

/// What a push from a repository's workspaces would meet, by GitHub's answer to what `git push` asks before it sends
/// anything. `username` is as GitHub knows it, such as `ada-roundhouse[bot]`, not the `x-access-token` git gives.
/// `installation` is where the app is installed, since what to do is done there, and `None` for a token or a sign-in.
/// *Unconfirmed:* `installation`, and none on `Pushes`, of which a workspace says nothing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Reach {
    /// A branch's own rules, such as protection, are met only by the push itself, so it can still be refused.
    Pushes { repository: GithubRepositoryName, username: GithubUsername },
    /// `reason` is GitHub's own words, as `git` prints them after `remote:`.
    Refused {
        repository: GithubRepositoryName,
        username: GithubUsername,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        installation: Option<InstalledApp>,
    },
    /// It isn't there, or it's private and not theirs.
    NotFound {
        repository: GithubRepositoryName,
        username: GithubUsername,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        installation: Option<InstalledApp>,
    },
    TokenRefused {
        repository: GithubRepositoryName,
        username: GithubUsername,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        installation: Option<InstalledApp>,
    },
    /// GitHub couldn't be asked, or didn't say, as `why` says.
    CouldntTell { repository: GithubRepositoryName, why: String },
    /// It isn't checked, since the default's login can't be used now, so a push fails saying `reason`.
    Blocked { repository: GithubRepositoryName, reason: String },
    /// `origin` is elsewhere, or there's none, or GitHub hasn't said which repository it is.
    NotOnGithub,
    #[serde(other)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InstalledApp {
    /// Installed from `https://github.com/apps/{slug}`.
    #[n(1)]
    pub slug: GithubAppSlug,
    #[n(2)]
    pub on: GithubUsername,
}

impl Reach {
    pub fn repository(&self) -> Option<&GithubRepositoryName> {
        match self {
            Reach::Pushes { repository, .. }
            | Reach::Refused { repository, .. }
            | Reach::NotFound { repository, .. }
            | Reach::TokenRefused { repository, .. }
            | Reach::CouldntTell { repository, .. }
            | Reach::Blocked { repository, .. } => Some(repository),
            Reach::NotOnGithub | Reach::Unknown => None,
        }
    }

    pub fn answered_for(&self) -> Option<(&GithubRepositoryName, &GithubUsername)> {
        match self {
            Reach::Pushes { repository, username }
            | Reach::Refused { repository, username, .. }
            | Reach::NotFound { repository, username, .. }
            | Reach::TokenRefused { repository, username, .. } => Some((repository, username)),
            Reach::CouldntTell { .. } | Reach::Blocked { .. } | Reach::NotOnGithub | Reach::Unknown => None,
        }
    }
}

/// `owner/name`, as in GitHub's address, such as `cli/cli`. It's checked so it can go in an address as it is.
#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(try_from = "String", into = "String")]
pub struct GithubRepositoryName(#[cbor(decode_with = "validated")] Cow<'static, str>);

fn validated<C>(
    decoder: &mut rrpc::minicbor::Decoder<'_>,
    _: &mut C,
) -> Result<Cow<'static, str>, rrpc::minicbor::decode::Error> {
    GithubRepositoryName::try_from(decoder.str()?.to_owned())
        .map(|value| value.0)
        .map_err(rrpc::minicbor::decode::Error::message)
}

#[derive(thiserror::Error, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GithubRepositoryNameError {
    #[error("a repository on GitHub is its owner and its name, with one `/` between")]
    NotOwnerAndName,
    #[error("a repository on GitHub's owner and name are letters, digits, `-`, `_` and `.`, and neither is only dots")]
    NotGithubs,
}

/// Only store and fetch public pictures. A managed account can have a signed URL that would expose its token.
pub fn public_github_picture(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://avatars.githubusercontent.com/") else { return false };
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    if path.is_empty() || !path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_-".contains(&b)) {
        return false;
    }
    query.is_empty()
        || query.split('&').all(|pair| match pair.split_once('=') {
            Some(("v" | "s", n)) => !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()),
            // GitHub includes this hash on some public profile pictures.
            Some(("u", hash)) => hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            _ => false,
        })
}

impl GithubRepositoryName {
    pub const fn named(name: &'static str) -> Self {
        assert!(check(name).is_ok(), "that names no repository on GitHub");
        Self(Cow::Borrowed(name))
    }

    pub fn new(owner: &str, name: &str) -> Result<Self, GithubRepositoryNameError> {
        Self::try_from(format!("{owner}/{name}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn owner(&self) -> &str {
        self.0.split_once('/').map_or(&self.0, |(owner, _)| owner)
    }
}

impl TryFrom<String> for GithubRepositoryName {
    type Error = GithubRepositoryNameError;

    fn try_from(written: String) -> Result<Self, Self::Error> {
        check(&written)?;
        Ok(Self(Cow::Owned(written)))
    }
}

impl From<GithubRepositoryName> for String {
    fn from(name: GithubRepositoryName) -> String {
        name.0.into_owned()
    }
}

impl fmt::Display for GithubRepositoryName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `const`, so [`GithubRepositoryName::named`] can check a constant as it compiles, which is why it goes byte by byte.
const fn check(written: &str) -> Result<(), GithubRepositoryNameError> {
    let bytes = written.as_bytes();
    let (mut at, mut slashes, mut part_starts, mut only_dots) = (0, 0, 0, true);
    while at <= bytes.len() {
        if at == bytes.len() || bytes[at] == b'/' {
            if at == part_starts {
                return Err(GithubRepositoryNameError::NotOwnerAndName);
            }
            // `.` and `..` are no names, and would move an address up its path.
            if only_dots {
                return Err(GithubRepositoryNameError::NotGithubs);
            }
            if at < bytes.len() {
                slashes += 1;
            }
            part_starts = at + 1;
            only_dots = true;
        } else if bytes[at].is_ascii_alphanumeric() || matches!(bytes[at], b'-' | b'_' | b'.') {
            only_dots = only_dots && bytes[at] == b'.';
        } else {
            return Err(GithubRepositoryNameError::NotGithubs);
        }
        at += 1;
    }
    if slashes == 1 { Ok(()) } else { Err(GithubRepositoryNameError::NotOwnerAndName) }
}
