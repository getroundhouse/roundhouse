use std::fmt;

use serde::{Deserialize, Serialize};

/// Tells two users apart where their names can't, as when one renames itself and another takes the name.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct GithubUserId(u64);

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct GithubAppId(u64);

/// Installing the app again where it was removed is another installation.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct GithubInstallationId(u64);

macro_rules! numbers {
    ($($name:ident),+) => {$(
        impl $name {
            pub const fn new(id: u64) -> Self {
                Self(id)
            }

            pub const fn get(self) -> u64 {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    )+};
}
numbers!(GithubUserId, GithubAppId, GithubInstallationId);
