use std::time::Duration;

use crate::ProcessRecord;

/// The PID of the test that a hub or worker stops with.
pub const ENV_TEST_PROCESS: &str = "ROUNDHOUSE_TEST_PROCESS";

/// The test a hub or a worker was started for, which it stops with once that has gone. Each runs apart from the test,
/// so nothing else ends it when the test is killed or times out: a hub outlives its clients on purpose, and a worker
/// waits ten minutes for a next hub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestProcess(ProcessRecord);

/// A look only reads one process's start time.
const LOOK_EVERY: Duration = Duration::from_millis(100);

impl TestProcess {
    /// Read as the hub or worker starts, while its test is running, so a PID used again later isn't taken for it.
    #[expect(clippy::expect_used, reason = "only a test sets it, to a PID, so one that isn't is a mistake in the test")]
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let pid = var(ENV_TEST_PROCESS)?.parse().expect("a test process's PID");
        Some(Self(ProcessRecord { pid, started: crate::start_time(pid).unwrap_or_default() }))
    }

    /// With `None`, never returns.
    #[expect(clippy::disallowed_methods, reason = "the pace a test's hub or worker looks whether its test has gone")]
    pub async fn until_gone(test: Option<Self>) {
        let Some(test) = test else { return std::future::pending().await };
        while test.0.is_running() {
            tokio::time::sleep(LOOK_EVERY).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(pid: u32) -> Option<TestProcess> {
        TestProcess::from_env(|asked| (asked == ENV_TEST_PROCESS).then(|| pid.to_string()))
    }

    #[test]
    fn the_test_process_given_is_taken_as_it_is_now() {
        let this = std::process::id();

        let test = given(this).unwrap();

        assert_eq!(test, TestProcess(ProcessRecord { pid: this, started: crate::start_time(this).unwrap() }));
        assert_eq!(TestProcess::from_env(|_| None), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_test_process_that_has_gone_is_found_gone_and_one_running_isnt() {
        let gone = TestProcess(ProcessRecord { pid: std::process::id(), started: "long ago".to_string() });
        tokio::time::timeout(LOOK_EVERY, TestProcess::until_gone(Some(gone))).await.expect("it has gone");

        let running = given(std::process::id()).unwrap();
        let looked = tokio::time::timeout(LOOK_EVERY * 10, TestProcess::until_gone(Some(running))).await;
        assert!(looked.is_err(), "it's this process, which is running");
        let none = tokio::time::timeout(LOOK_EVERY * 10, TestProcess::until_gone(None)).await;
        assert!(none.is_err(), "there's none to go");
    }

    /// Unix only, since Windows has no `true` to run.
    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn a_test_process_gone_before_it_was_read_is_gone_at_once() {
        let mut exited = std::process::Command::new("true").spawn().unwrap();
        let pid = exited.id();
        exited.wait().unwrap();

        let test = given(pid).unwrap();

        tokio::time::timeout(LOOK_EVERY, TestProcess::until_gone(Some(test))).await.expect("it had gone");
    }
}
