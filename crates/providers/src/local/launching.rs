//! Who has a launcher: the start that ran it until it exits, and once that start is dropped, whatever next ends or
//! starts the instance's worker.

use std::collections::HashMap;
use std::io;
use std::process::ExitStatus;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::model::InstanceId;
use tokio::process::Child;

/// The launchers of dropped starts. Each was killed as its start was dropped, and can still launch a worker until it
/// has gone.
#[derive(Default)]
pub(super) struct Dropped(Mutex<HashMap<InstanceId, Vec<Child>>>);

/// Killed if it's dropped before it has exited, and then left in [`Dropped`].
pub(super) struct Launcher<'a> {
    child: Option<Child>,
    instance: &'a InstanceId,
    dropped: &'a Dropped,
}

impl Dropped {
    pub(super) fn launcher<'a>(&'a self, instance: &'a InstanceId, child: Child) -> Launcher<'a> {
        Launcher { child: Some(child), instance, dropped: self }
    }

    /// Returns once none of the instance's is left. Fails if one is still there `within` that of being waited for.
    pub(super) async fn gone(&self, instance: &InstanceId, within: Duration) -> io::Result<()> {
        while let Some(child) = self.take(instance) {
            tokio::time::timeout(within, self.launcher(instance, child).exited()).await??;
        }
        Ok(())
    }

    fn take(&self, instance: &InstanceId) -> Option<Child> {
        let mut left = self.0.lock();
        let child = left.get_mut(instance)?.pop();
        if child.is_none() {
            left.remove(instance);
        }
        child
    }
}

impl Launcher<'_> {
    pub(super) async fn exited(&mut self) -> io::Result<ExitStatus> {
        match &mut self.child {
            Some(child) => child.wait().await,
            None => Err(io::ErrorKind::NotFound.into()),
        }
    }
}

impl Drop for Launcher<'_> {
    fn drop(&mut self) {
        // One that has been waited for has no PID.
        let Some(mut child) = self.child.take().filter(|child| child.id().is_some()) else { return };
        let _ = child.start_kill();
        self.dropped.0.lock().entry(self.instance.clone()).or_default().push(child);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_launcher_that_hasnt_gone_in_time_is_still_waited_for_the_next_time() {
        let (dropped, instance) = (Dropped::default(), InstanceId::from("i"));
        let sleep = tokio::process::Command::new("sleep").arg("100").kill_on_drop(true).spawn().unwrap();
        let launcher = sleep.id().unwrap();
        // It has yet to be killed, so it can't have gone.
        dropped.0.lock().insert(instance.clone(), vec![sleep]);

        let late = dropped.gone(&instance, Duration::ZERO).await;

        assert_eq!(late.unwrap_err().kind(), io::ErrorKind::TimedOut);
        dropped.gone(&instance, waiting::LIMIT).await.unwrap();
        assert_eq!(process::start_time(launcher), None);
    }
}
