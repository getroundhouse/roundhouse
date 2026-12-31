//! What a hub is doing before it can answer anything else.

use rrpc::Result;

/// A client that connects while the hub starts hears this until [`Startup::Ready`], and is refused every other call
/// with [`rrpc::Error::Unavailable`] until then.
#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Startup {
    #[n(1)]
    Starting,
    /// The hub is changing its database to suit this version, which can take minutes. The percentage never falls. It's
    /// 0 until a step finishes or can say how far it has got.
    #[n(2)]
    UpdatingDatabase {
        #[n(1)]
        percent: u8,
    },
    /// This connection can make every call.
    #[n(3)]
    Ready,
    /// The hub is about to exit. No records are lost, and the next start goes on from the last step of the update that
    /// finished.
    #[n(4)]
    Failed(#[n(1)] StartupFailure),
    /// A step from a newer hub, which is still starting.
    #[n(5)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupFailure {
    #[n(1)]
    DiskFull,
    /// The hub's records are from before the oldest version this one can update. Running `release` once first fixes it.
    #[n(2)]
    TooOld {
        #[n(1)]
        release: String,
    },
    /// A newer version has already updated the hub's records.
    #[n(3)]
    TooNew,
    /// What went wrong, for a person.
    #[n(4)]
    Other(#[n(1)] String),
    #[n(5)]
    Unknown,
}

impl rrpc::Apply<Self> for Startup {
    fn apply(&mut self, change: Self, _through: u64) -> Result<()> {
        *self = change;
        Ok(())
    }
}

#[rrpc::service]
pub trait HubStartup {
    /// Answered from the moment the hub listens. A hub that's already serving says it's ready.
    #[subscription]
    fn current() -> State<Startup, Startup>;
}
