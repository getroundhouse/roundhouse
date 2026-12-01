//! Which background watchers a hub starts while it serves, gathered so a test's hub can leave unrelated watchers off
//! unless a test is about them. A hub runs with [`Watchers::ALL`], and only a test's daemon gives it another set.

#[cfg(any(test, feature = "testing"))]
use protocol::testing::ENV_TEST_HUB_WATCHERS;

/// Which background watchers a hub runs while it serves: its waits' deadlines, pull requests nobody asked for, each
/// repository's link to its repository on GitHub, whether the default GitHub account can push to each repository, its
/// GitHub logins, and its sign-ins to tool servers.
/// Event-driven work (such as deriving observations from GitHub reads) and the update feed (already gated by
/// `update_feed`) aren't listed here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "testing"), derive(serde::Serialize, serde::Deserialize))]
#[expect(clippy::struct_excessive_bools, reason = "six independent background watchers, each named for what it runs")]
pub struct Watchers {
    /// Expiring remote waits past their deadline, as `Hub::watch_wait_deadlines` says.
    pub wait_deadlines: bool,
    /// Reading workspaces' pull requests and followed references in turn, as `Hub::watch_pull_requests` says.
    pub pull_requests: bool,
    /// Looking for the links to GitHub the hub's repositories lack, and reading what GitHub says of each linked one, as
    /// the hub starts and every half hour, as `Hub::watch_repo_links` says. It looks as a worker reads an address, and
    /// as a GitHub account changes, whatever this says, since nothing of GitHub's works for a repository it hasn't
    /// linked.
    pub repo_links: bool,
    /// Checking whether the default GitHub account can push to each repository, as `Hub::watch_github_reach` says.
    pub github_reach: bool,
    /// Checking GitHub logins on startup and by the wall clock, as `Hub::watch_github_logins` says.
    pub github_logins: bool,
    /// Checking sign-ins to tool servers on startup and by the wall clock, as `Hub::watch_tool_sign_ins` says.
    pub tool_sign_ins: bool,
}

impl Watchers {
    /// What a hub runs with.
    pub const ALL: Self = Self {
        wait_deadlines: true,
        pull_requests: true,
        repo_links: true,
        github_reach: true,
        github_logins: true,
        tool_sign_ins: true,
    };
}

#[cfg(any(test, feature = "testing"))]
impl Watchers {
    /// None of the background watchers: what a test's hub runs with unless the test is about one of them, so unrelated
    /// startup checks and periodic pollers don't race the test.
    pub const NONE: Self = Self {
        wait_deadlines: false,
        pull_requests: false,
        repo_links: false,
        github_reach: false,
        github_logins: false,
        tool_sign_ins: false,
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

    /// The variable to give a hub, and its value, to have it run with these.
    #[must_use]
    #[expect(clippy::expect_used, reason = "nothing but booleans, which always serialize")]
    pub fn env(&self) -> (&'static str, String) {
        (ENV_TEST_HUB_WATCHERS, serde_json::to_string(self).expect("watchers serialize"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        #[test]
        fn a_hub_takes_the_watchers_a_test_gives_it(
            [wait_deadlines, pull_requests, repo_links, github_reach, github_logins, tool_sign_ins] in
                prop::array::uniform6(any::<bool>())
        ) {
            let given = Watchers { wait_deadlines, pull_requests, repo_links, github_reach, github_logins, tool_sign_ins };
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
