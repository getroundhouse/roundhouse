use std::fmt;

use serde::{Deserialize, Serialize};

/// Its JSON, `{"oldest":3,"newest":4}`, is how the update feed says which worker versions a release's hub speaks, as
/// `tools/publish` writes it.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Versions {
    #[n(1)]
    pub oldest: u32,
    #[n(2)]
    pub newest: u32,
}

impl Versions {
    pub const fn only(version: u32) -> Self {
        Self { oldest: version, newest: version }
    }

    /// `oldest` is `None` in a hello from before hellos named a range, which speaks only `newest`.
    pub fn from_hello(newest: u32, oldest: Option<u32>) -> Self {
        Self { oldest: oldest.unwrap_or(newest), newest }
    }

    pub const fn speaks(self, version: u32) -> bool {
        self.oldest <= version && version <= self.newest
    }

    /// The newest version both speak, which a hello's reply names as the one chosen. `None` when they share none.
    pub fn newest_shared(self, other: Self) -> Option<u32> {
        let shared = self.newest.min(other.newest);
        (shared >= self.oldest.max(other.oldest)).then_some(shared)
    }
}

impl fmt::Display for Versions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.oldest == self.newest {
            write!(f, "protocol {}", self.newest)
        } else {
            write!(f, "protocols {} to {}", self.oldest, self.newest)
        }
    }
}
