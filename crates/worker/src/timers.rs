use std::time::Duration;

#[cfg(any(test, feature = "testing"))]
use protocol::testing::ENV_TEST_WORKER_TIMERS;

/// A worker runs with [`Timers::DEFAULT`], and only a test's daemon gives it others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "testing"), derive(serde::Serialize, serde::Deserialize))]
pub struct Timers {
    /// How often the agent's CLI is asked to check on a wait.
    pub wait_poll: Duration,
    pub terminal_stop_grace: Duration,
    pub look_in_front_every: Duration,
    pub agent_drain: Duration,
    /// How long the connection to the hub may go silent before the worker takes the hub to be gone. A killed hub says
    /// nothing, so it's how a worker finds it gone, within the 5 s the next hub waits for the last one's workers. The
    /// connection takes the shorter of its two ends' limits, so it's also how the hub finds a killed worker gone.
    /// iroh's own 30 s is for a path across networks, which can go quiet and come back.
    pub hub_silent_within: Duration,
}

impl Timers {
    pub const DEFAULT: Self = Self {
        // The hub reads the pull request less often than this, so this only sets how soon the agent hears a wait
        // ended. *Unconfirmed*
        wait_poll: Duration::from_secs(5),
        // Long enough for a program that saves as it's hung up on, such as an editor writing its recovery file, and
        // short enough that closing a tab, or archiving a workspace, doesn't seem to hang.
        terminal_stop_grace: Duration::from_secs(2),
        // Asking is one system call, and the record is written only once another job is in front.
        look_in_front_every: Duration::from_secs(1),
        agent_drain: agents::DrainGrace::DEFAULT.0,
        hub_silent_within: Duration::from_secs(3),
    };
}

#[cfg(any(test, feature = "testing"))]
impl Timers {
    /// A wait is asked after every 250 ms, the most often the Claude CLI takes. The terminal stop grace stays at the
    /// default, since it's a limit that guards against a slow process, as on a busy runner.
    pub const FOR_TESTS: Self =
        Self { wait_poll: Duration::from_millis(250), look_in_front_every: Duration::from_millis(50), ..Self::DEFAULT };
    /// For a test that waits for a worker or a hub to find the other end of their connection killed, which each does
    /// only once the connection has been silent for [`Timers::hub_silent_within`]. At 3 s, a test that killed workers
    /// and hubs took past the 10 s a test may take on a busy runner. And a worker resumed after SIGSTOP can read what
    /// its hub sent while it was stopped. It then takes about three times as long as it was stopped to find that hub
    /// gone, past the 5 s the next hub waits for it. Its keep-alives still cross the limit three times.
    pub const QUICK_TO_FIND_ONE_GONE: Self = Self { hub_silent_within: Duration::from_secs(1), ..Self::FOR_TESTS };

    /// [`Timers::DEFAULT`] where the variable [`Timers::env`] names isn't set.
    ///
    /// # Panics
    ///
    /// On a value [`Timers::env`] didn't write, which only a mistake in a test gives it.
    #[expect(
        clippy::expect_used,
        reason = "only a test sets it, through `Timers::env`, so one that doesn't parse is a mistake in the test"
    )]
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Self {
        var(ENV_TEST_WORKER_TIMERS)
            .map_or(Self::DEFAULT, |given| serde_json::from_str(&given).expect("timers as `Timers::env` writes them"))
    }

    #[must_use]
    #[expect(clippy::expect_used, reason = "nothing but durations, which always serialize")]
    pub fn env(&self) -> (&'static str, String) {
        (ENV_TEST_WORKER_TIMERS, serde_json::to_string(self).expect("durations serialize"))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    use super::*;

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        #[test]
        fn a_worker_takes_the_timers_a_test_gives_it(
            (secs, nanos) in (any::<u64>(), 0..1_000_000_000u32),
            (grace_secs, grace_nanos) in (any::<u64>(), 0..1_000_000_000u32),
            (look_secs, look_nanos) in (any::<u64>(), 0..1_000_000_000u32),
            (drain_secs, drain_nanos) in (any::<u64>(), 0..1_000_000_000u32),
            (silent_secs, silent_nanos) in (any::<u64>(), 0..1_000_000_000u32),
        ) {
            let given = Timers {
                wait_poll: Duration::new(secs, nanos),
                terminal_stop_grace: Duration::new(grace_secs, grace_nanos),
                look_in_front_every: Duration::new(look_secs, look_nanos),
                agent_drain: Duration::new(drain_secs, drain_nanos),
                hub_silent_within: Duration::new(silent_secs, silent_nanos),
            };
            let (name, value) = given.env();

            let taken = Timers::from_env(|asked| (asked == name).then(|| value.clone()));

            prop_assert_eq!(taken, given);
        }
    }

    #[test]
    fn a_worker_given_none_runs_with_the_defaults() {
        assert_eq!(Timers::from_env(|_| None), Timers::DEFAULT);
    }
}
