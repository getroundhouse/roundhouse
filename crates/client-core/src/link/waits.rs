use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waits {
    /// Doubled after each failure in a row after the first, up to `longest`.
    first: Duration,
    longest: Duration,
    catch_up: Duration,
}

impl Waits {
    /// A phone loses its connection whenever it sleeps or changes networks, so the first try again is quick, and a hub
    /// on a sleeping Mac shouldn't be tried every second all night. Ten seconds to catch up is long enough for a slow
    /// hub, such as one that's just started.
    pub const EVERY_CLIENT: Waits =
        Waits { first: Duration::from_secs(1), longest: Duration::from_secs(30), catch_up: Duration::from_secs(10) };

    /// Waits from `first` up to `longest`, for a test that would otherwise sit through the usual ones. The limit for
    /// catching up stays, since only a test of that limit changes it.
    #[cfg(any(test, feature = "testing"))]
    pub const fn retrying(first: Duration, longest: Duration) -> Waits {
        Waits { first, longest, catch_up: Waits::EVERY_CLIENT.catch_up }
    }

    #[cfg(test)]
    pub(super) const fn catching_up_within(self, catch_up: Duration) -> Waits {
        Waits { catch_up, ..self }
    }

    /// How long to wait before a try that comes after `failures` in a row.
    pub(super) fn before_try(self, failures: u32) -> Duration {
        self.first.saturating_mul(2u32.saturating_pow(failures)).min(self.longest)
    }

    pub(super) fn catch_up(self) -> Duration {
        self.catch_up
    }
}
