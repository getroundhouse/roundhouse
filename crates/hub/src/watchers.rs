//! Gathered so a test's hub can leave unrelated watchers off. A hub runs with [`Watchers::ALL`].

#[cfg(any(test, feature = "testing"))]
use protocol::testing::ENV_TEST_HUB_WATCHERS;

/// Event-driven work, such as deriving observations from GitHub reads, and the update feed, which `update_feed`
/// gates, aren't listed here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "testing"), derive(serde::Serialize, serde::Deserialize))]
#[expect(clippy::struct_excessive_bools, reason = "seven independent background watchers, each named for what it runs")]
pub struct Watchers {
    pub wait_deadlines: bool,
    pub pull_requests: bool,
    /// It looks as a worker reads an address, and as a GitHub account changes, whatever this says, since nothing of
    /// GitHub's works for a repository it hasn't linked.
    pub repo_links: bool,
    pub github_reach: bool,
    pub github_logins: bool,
    pub tool_sign_ins: bool,
    pub model_catalog: bool,
}

impl Watchers {
    pub const ALL: Self = Self {
        wait_deadlines: true,
        pull_requests: true,
        repo_links: true,
        github_reach: true,
        github_logins: true,
        tool_sign_ins: true,
        model_catalog: true,
    };
}

#[cfg(any(test, feature = "testing"))]
impl Watchers {
    /// Starts none, so unrelated startup checks and pollers don't race a test that isn't about them.
    pub const NONE: Self = Self {
        wait_deadlines: false,
        pull_requests: false,
        repo_links: false,
        github_reach: false,
        github_logins: false,
        tool_sign_ins: false,
        model_catalog: false,
    };

    /// What `var` gives for the variable [`Watchers::env`] names, as it wrote them, and otherwise [`Watchers::ALL`].
    ///
    /// # Panics
    ///
    /// On a value [`Watchers::env`] didn't write, which only a mistake in a test gives it.
    #[expect(
        clippy::expect_used,
        reason = "only a test sets it, through `Watchers::env`, so one that doesn't parse is a mistake in the test"
    )]
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Self {
        var(ENV_TEST_HUB_WATCHERS)
            .map_or(Self::ALL, |given| serde_json::from_str(&given).expect("watchers as `Watchers::env` writes them"))
    }

    #[must_use]
    #[expect(clippy::expect_used, reason = "nothing but booleans, which always serialize")]
    pub fn env(&self) -> (&'static str, String) {
        (ENV_TEST_HUB_WATCHERS, serde_json::to_string(self).expect("watchers serialize"))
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
        fn a_hub_takes_the_watchers_a_test_gives_it(
            [wait_deadlines, pull_requests, repo_links, github_reach, github_logins, tool_sign_ins, model_catalog] in
                prop::array::uniform7(any::<bool>())
        ) {
            let given = Watchers {
                wait_deadlines,
                pull_requests,
                repo_links,
                github_reach,
                github_logins,
                tool_sign_ins,
                model_catalog,
            };
            let (name, value) = given.env();

            let taken = Watchers::from_env(|asked| (asked == name).then(|| value.clone()));

            prop_assert_eq!(taken, given);
        }
    }

    #[test]
    fn a_hub_given_none_runs_with_all_watchers() {
        assert_eq!(Watchers::from_env(|_| None), Watchers::ALL);
    }
}
