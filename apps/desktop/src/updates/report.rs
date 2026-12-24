use std::time::{Duration, SystemTime};

use velopack::{UpdateInfo, UpdateManager};

use super::Problem;
use super::source::Keeping;

pub(super) type Found = Result<Option<Package>, Problem>;

pub(super) struct Package {
    pub(super) manager: UpdateManager,
    pub(super) info: Box<UpdateInfo>,
}

/// The source and the worker report in order, so a late percentage can't hide a refusal or the ready card.
pub(super) enum Report {
    /// No problem when this is a build Velopack didn't install.
    Unavailable(Option<Problem>),
    AheadOfStable,
    Download(Download),
    Finished {
        found: Found,
        out_of_reach: Duration,
        checked_at: SystemTime,
        keeping: Keeping,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Download {
    UnknownSize,
    Percent(u8),
    Verifying,
}

impl Download {
    pub(super) fn received(bytes: u64, size: u64) -> Self {
        // The fetcher stops at the signed size. Use a wider product so even the largest size fits.
        (u128::from(bytes) * 100)
            .checked_div(u128::from(size))
            .and_then(|percent| u8::try_from(percent).ok())
            .map_or(Self::UnknownSize, Self::Percent)
    }
}
