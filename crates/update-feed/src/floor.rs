use protocol::versions::Versions;
use protocol::worker::HUB_SPEAKS;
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

/// What a build says of itself in the update feed. `roundhoused worker-versions` prints it, and
/// `tools/package/publish.py` reads that.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Floors {
    #[serde(flatten)]
    pub workers: Versions,
    #[serde(rename = "updatesFrom", skip_serializing_if = "Option::is_none")]
    pub release: Option<&'static str>,
}

pub const FLOORS: Floors = Floors {
    workers: HUB_SPEAKS,
    release: match FLOOR {
        Some(floor) => Some(floor.release),
        None => None,
    },
};
