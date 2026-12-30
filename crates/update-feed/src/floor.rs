use protocol::versions::Versions;
use protocol::worker::{HUB_SPEAKS, RETIRES};
use serde::Serialize;

/// The oldest database a build migrates: the one `release` left once the first `migrations` of the hub's migrations
/// had run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Floor {
    pub release: &'static str,
    pub migrations: usize,
}

/// `None` while it updates from any release. It moves only at a break in the worker protocol.
pub const FLOOR: Option<Floor> = Some(Floor { release: "0.1.870", migrations: 72 });

/// What a build says of itself in the update feed. `roundhoused floors` prints it, and
/// `tools/publish` reads that.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Floors {
    /// Installed updaters select a release by this range, including any worker it explicitly retires.
    #[serde(flatten)]
    pub workers: Versions,
    #[serde(rename = "updatesFrom", skip_serializing_if = "Option::is_none")]
    pub release: Option<&'static str>,
}

pub const FLOORS: Floors = Floors {
    workers: updates_from_workers(HUB_SPEAKS, RETIRES),
    release: match FLOOR {
        Some(floor) => Some(floor.release),
        None => None,
    },
};

const fn updates_from_workers(speaks: Versions, retires: Option<u32>) -> Versions {
    let Some(previous) = retires else { return speaks };
    assert!(previous + 1 == speaks.oldest && speaks.oldest == speaks.newest);
    Versions { oldest: previous, ..speaks }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_retirement_extends_the_update_range_beyond_what_the_hub_speaks() {
        let one = Versions::only(8);
        let both = Versions { oldest: 7, newest: 8 };

        assert_eq!(updates_from_workers(one, None), one);
        assert_eq!(updates_from_workers(both, None), both);
        assert_eq!(updates_from_workers(one, Some(7)), both);
    }
}
