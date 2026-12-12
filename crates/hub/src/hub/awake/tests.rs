use std::path::Path;

use process::testing::is_running;

use super::*;

const TIMEOUT: Duration = Duration::from_secs(10);
const NEVER: Delays = Delays { linger: Duration::from_secs(3600), retry: Duration::from_secs(3600) };
const AT_ONCE: Delays = Delays { linger: Duration::ZERO, retry: Duration::ZERO };

fn stand_in(pid_file: &Path) -> Stimulant {
    let script = r#"echo $$ > "$0"; exec sleep 3600"#;
    let args = ["-c", script, &pid_file.display().to_string()].map(str::to_string).to_vec();
    Stimulant { program: PathBuf::from("/bin/sh"), args }
}

async fn wait_for<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    waiting::task::until_ok(TIMEOUT, || found().ok_or_else(|| format!("timed out waiting for {what}"))).await
}

struct Kept {
    awake: Arc<Awake>,
    at_work: Arc<AtomicBool>,
    pid_file: PathBuf,
    keeper: JoinHandle<()>,
    _dir: tempfile::TempDir,
}

impl Kept {
    fn start(delays: Delays) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let (awake, at_work) = (Arc::new(Awake::default()), Arc::new(AtomicBool::new(false)));
        let asked = at_work.clone();
        let keeper = tokio::spawn(hold_while(
            awake.clone(),
            move || std::future::ready(asked.load(Ordering::SeqCst)),
            stand_in(&pid_file),
            delays,
        ));
        Self { awake, at_work, pid_file, keeper, _dir: dir }
    }

    fn work(&self, going: bool) {
        self.at_work.store(going, Ordering::SeqCst);
        self.awake.work_changed();
    }

    async fn started_after(&self, before: Option<u32>) -> u32 {
        wait_for("it to start", || {
            let pid: u32 = std::fs::read_to_string(&self.pid_file).ok()?.trim().parse().ok()?;
            (Some(pid) != before && is_running(pid) && self.awake.holding()).then_some(pid)
        })
        .await
    }

    async fn stopped(&self, pid: u32) {
        wait_for("it to stop", || (!is_running(pid) && !self.awake.holding()).then_some(())).await;
    }
}

#[tokio::test]
async fn its_started_for_work_and_stopped_once_the_work_is_over() {
    let kept = Kept::start(AT_ONCE);
    assert!(!kept.awake.holding(), "nothing is at work yet");

    kept.work(true);
    let pid = kept.started_after(None).await;

    kept.work(false);
    kept.stopped(pid).await;
}

#[tokio::test]
async fn its_stopped_as_soon_as_its_not_wanted_and_started_again_once_it_is() {
    let kept = Kept::start(NEVER);
    kept.work(true);
    let pid = kept.started_after(None).await;

    kept.awake.want(false);
    kept.stopped(pid).await;

    kept.awake.want(true);
    kept.started_after(Some(pid)).await;
}

#[tokio::test]
async fn one_that_something_else_stops_is_started_again_without_anything_changing() {
    let kept = Kept::start(AT_ONCE);
    kept.work(true);
    let first = kept.started_after(None).await;

    std::process::Command::new("kill").args(["-9", &first.to_string()]).status().unwrap();

    kept.started_after(Some(first)).await;
    assert!(!is_running(first));
}

#[tokio::test]
async fn nothing_outlives_whatever_was_keeping_it() {
    let kept = Kept::start(NEVER);
    kept.work(true);
    let pid = kept.started_after(None).await;

    kept.keeper.abort();

    wait_for("it to stop", || (!is_running(pid)).then_some(())).await;
}

#[test]
fn only_a_mac_has_something_to_keep_it_awake_with() {
    let stimulant = Stimulant::for_this_machine();

    assert_eq!(stimulant.is_some(), cfg!(target_os = "macos"));
    if let Some(stimulant) = stimulant {
        assert_eq!(stimulant.program, Path::new("/usr/bin/caffeinate"));
        assert_eq!(stimulant.args, ["-i", "-w", &std::process::id().to_string()]);
    }
}

/// Whether the hub has said its work changed since this last asked, which wakes what keeps it awake to look again.
fn said_work_changed(hub: &crate::hub::Hub) -> bool {
    use std::future::Future as _;
    let notified = std::pin::pin!(hub.awake.changed.notified());
    notified.poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_ready()
}

/// Its news comes with no agent running, so a chat following pull requests through its queue is work, and starting
/// or ending one says so. One told by its task is the agent's, which is counted with the agent.
#[tokio::test]
async fn a_chat_following_through_its_queue_is_work_until_its_follow_ends() {
    use github::Unread;
    use protocol::client::{ApiError, ErrorCode};
    use protocol::model::{Follow, PullRequestNumber, ToldBy};
    let dir = tempfile::tempdir().unwrap();
    let hub = crate::hub::tests::hub_in(dir.path());
    hub.store.start_follow(&protocol::fixtures::pull_request_wait("a")).unwrap();
    let by_its_task = hub.at_work().await;
    let queued = Follow { told_by: ToldBy::Queue, call: None, ..protocol::fixtures::pull_request_wait("b") };
    said_work_changed(&hub);
    hub.start_follow_asked(queued, crate::store::Told::default(), None).await.unwrap();
    let through_the_queue = (said_work_changed(&hub), hub.at_work().await);

    let seven = PullRequestNumber::try_from(7).unwrap();
    let gone = Unread { error: ApiError::new(ErrorCode::NotFound, "gone"), about: Some(seven), affected: vec![seven] };
    hub.remote_follows_failed(&"w".into(), None, gone).await;

    let ended = (said_work_changed(&hub), hub.at_work().await);
    assert_eq!((by_its_task, through_the_queue, ended), (false, (true, true), (true, false)));
}
