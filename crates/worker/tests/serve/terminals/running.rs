use std::path::Path;
use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::model::GithubToken;
use protocol::terminal::{Numbering, RowNumber, TerminalExit, TerminalRowsReply, TerminalSize, TerminalUpdate};
use protocol::worker::{
    GitCredential, GitCredentialSet, GithubCredential, RunningTerminalsReply, TerminalFit, TerminalRows, TerminalStop,
    WorkerOutcome, WorkerRequest, WorkerResponse,
};

use super::hub::{Hub, OPENED_AT_MS, SIZE, WAIT, input, process_records_dir, refused};

fn fit(size: TerminalSize) -> WorkerRequest {
    WorkerRequest::TerminalFit(TerminalFit { terminal: "t".into(), size, numbering: Numbering::new(0), keep: vec![] })
}

/// `git` and `gh` typed in a terminal use the account its hub set, as its agents do, and a token the shell would
/// have had doesn't reach them.
#[tokio::test]
async fn a_terminal_is_given_the_git_credential_its_hub_set() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start(dir.path()).await;
    let ada = GitCredential { username: "ada".into(), token: GithubToken::new("made-up"), identity: None };
    let set = GitCredentialSet { credential: GithubCredential::Account(ada) };
    assert_eq!(hub.call(WorkerRequest::GitCredentialSet(set)).await, WorkerOutcome::Response(WorkerResponse::Ok));
    hub.open("t", dir.path()).await;

    hub.type_in("t", r#"echo "given ${GIT_CONFIG_COUNT:-none} ${GH_CONFIG_DIR:+dir} ${GH_TOKEN:-none}""#).await;

    hub.until_shown("given 2 dir none").await;
    hub.finish().await;
}

/// The hub's environment reaches it too, but for terminal apps' variables, starting it again starts nothing more, and
/// it's listed with when the hub opened it.
#[tokio::test]
async fn a_terminal_runs_a_shell_in_the_worktree_that_does_what_is_typed() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start(dir.path()).await;

    hub.open("t", dir.path()).await;
    hub.open("t", dir.path()).await;
    hub.type_in("t", r#"echo "$((6*7)) $TERM $PORT ${TMUX-none} ${GHOSTTY_RESOURCES_DIR-none} $(pwd -P)""#).await;

    let worktree = dir.path().canonicalize().unwrap();
    hub.until_shown(&format!("42 xterm-256color 55000 none none {}", worktree.display())).await;
    assert_eq!(hub.listed().await, [("t".into(), OPENED_AT_MS)]);
    hub.finish().await;
}

#[tokio::test]
async fn an_agent_and_a_terminal_get_the_same_real_temporary_directory() {
    use super::super::{agent_start, cli, config};

    let root = tempfile::tempdir().unwrap();
    let worktree = root.path().join("project");
    std::fs::create_dir(&worktree).unwrap();
    process::testing::git(&worktree, &["init", "-q", "-b", "main"]);
    let agent = cli(root.path(), r#"printf %s "$TMPDIR" > agent; exec sleep 100"#);
    let mut hub = Hub::configured(config(root.path(), Some(agent))).await;
    let start = hub.call(WorkerRequest::AgentStart(agent_start("s", &worktree, None))).await;
    assert!(matches!(start, WorkerOutcome::Response(WorkerResponse::AgentStarted(_))), "{start:?}");

    let directory = std::fs::read_link(worktree.join(".context/tmp")).unwrap();
    assert!(directory.is_absolute() && !directory.starts_with(&worktree));
    waiting::task::until(WAIT, "the agent to record its temporary directory", || {
        std::fs::read_to_string(worktree.join("agent")).is_ok_and(|path| Path::new(&path) == directory)
    })
    .await;

    hub.open("t", &worktree).await;
    hub.type_in("t", r#"test "$TMPDIR" = "$(cat agent)" && echo sh'ared'"#).await;

    hub.until_shown("shared").await;
    hub.finish().await;
}

/// An ask in another numbering is sent none, and told which it is.
#[tokio::test]
async fn rows_of_history_are_sent_by_number() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start(dir.path()).await;
    hub.open("t", dir.path()).await;
    hub.type_in("t", "stty -echo; seq -f 'li''ne %g' 1 60; printf 'do''ne'; sleep 60").await;
    hub.until_shown("done").await;
    let rows = |numbering| {
        let ask = TerminalRows { terminal: "t".into(), numbering, from: RowNumber::new(0), count: 200 };
        WorkerRequest::TerminalRows(ask)
    };

    let WorkerOutcome::Response(WorkerResponse::TerminalRows(told)) = hub.call(rows(Numbering::new(u64::MAX))).await
    else {
        panic!("the worker didn't answer an ask for rows");
    };
    let WorkerOutcome::Response(WorkerResponse::TerminalRows(sent)) = hub.call(rows(told.numbering)).await else {
        panic!("the worker didn't answer an ask for rows");
    };

    assert!(told.rows.is_empty(), "{told:?}");
    let TerminalRowsReply { numbering, first, top, from, rows } = sent;
    assert_eq!((numbering, from), (told.numbering, first));
    assert_eq!(u64::try_from(rows.len()).unwrap(), top.get() - first.get());
    // From the last `line `, since what the shell echoed of the command can share the first line's row. The command
    // splits the word, so its echo isn't taken for a line.
    let lines: Vec<String> = rows
        .iter()
        .map(|row| row.spans.iter().map(|span| span.text.as_str()).collect::<String>())
        .filter_map(|text| text.rfind("line ").map(|at| text[at..].to_owned()))
        .collect();
    let written: Vec<String> = (1..=lines.len()).map(|n| format!("line {n}")).collect();
    assert_eq!(lines, written);
    assert!(lines.len() > 30, "{lines:?}");
    hub.finish().await;
}

#[tokio::test]
async fn a_new_size_reaches_the_program_the_workers_copy_and_the_hub() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start(dir.path()).await;
    hub.open("t", dir.path()).await;
    let size = TerminalSize { cols: 120, rows: 40 };

    let resized = hub.call(fit(size)).await;
    hub.until_pictures(|pictures| pictures.iter().any(|(picture, _)| picture.size == size && picture.whole)).await;
    hub.type_in("t", "stty size").await;
    // The answer is `ESC[40;120R`, read as it comes, with the escape made printable.
    hub.type_in(
        "t",
        r"stty -echo -icanon; printf '\033[999;999H\033[6n'; dd bs=1 count=9 2>/dev/null | tr '\033' E; stty sane",
    )
    .await;

    assert!(matches!(resized, WorkerOutcome::Response(WorkerResponse::TerminalFit(_))), "{resized:?}");
    hub.until_shown("40 120").await;
    hub.until_shown("E[40;120R").await;
    hub.finish().await;
}

/// More than any screen shows would only cost the worker memory.
#[tokio::test]
async fn a_size_with_no_cells_or_too_many_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start(dir.path()).await;
    let none = TerminalSize { cols: 0, rows: 24 };
    let too_many = TerminalSize { cols: TerminalSize::MOST.cols + 1, rows: 24 };

    let started = hub.start_terminal("t", dir.path(), none).await;
    let listed = hub.listed().await;
    hub.open("t", dir.path()).await;
    let resized = hub.call(fit(too_many)).await;
    hub.type_in("t", "stty size").await;

    assert!(refused(&started, ErrorCode::InvalidRequest), "{started:?}");
    assert_eq!(listed, []);
    assert!(refused(&resized, ErrorCode::InvalidRequest), "{resized:?}");
    hub.until_shown(&format!("{} {}", SIZE.rows, SIZE.cols)).await;
    hub.finish().await;
}

/// Its ID names the files its processes are recorded in, so one naming a file elsewhere, or one a disk that ignores
/// case would take for another's, is refused.
#[tokio::test]
async fn a_terminal_whose_id_cant_name_a_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start(dir.path()).await;

    let started = [hub.start_terminal("../t", dir.path(), SIZE).await, hub.start_terminal("T", dir.path(), SIZE).await];

    for started in &started {
        assert!(refused(started, ErrorCode::InvalidRequest), "{started:?}");
    }
    assert_eq!(hub.listed().await, []);
    hub.finish().await;
}

/// Here, since its folder has gone.
#[tokio::test]
async fn a_terminal_that_cant_start_is_refused_and_the_next_still_starts() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start(dir.path()).await;

    let started = hub.start_terminal("t", &dir.path().join("gone"), SIZE).await;
    let listed = hub.listed().await;
    hub.open("u", dir.path()).await;
    hub.type_in("u", "echo $((6*7))").await;

    assert!(refused(&started, ErrorCode::NotFound), "{started:?}");
    assert_eq!(listed, []);
    hub.until_shown("42").await;
    hub.finish().await;
}

#[tokio::test]
async fn a_shell_that_exits_ends_its_terminal_with_its_code() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start(dir.path()).await;
    hub.open("t", dir.path()).await;

    hub.type_in("t", "exit 3").await;

    hub.until_update(&TerminalUpdate::Exited(TerminalExit { code: Some(3) })).await;
    let running = hub.call(WorkerRequest::RunningTerminals).await;
    let none = RunningTerminalsReply { terminals: vec![] };
    assert_eq!(running, WorkerOutcome::Response(WorkerResponse::RunningTerminals(none)));
    hub.finish().await;
}

#[tokio::test]
async fn stopping_a_terminal_again_changes_nothing_and_it_shows_nothing_after() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start(dir.path()).await;
    hub.open("t", dir.path()).await;
    let stop = || WorkerRequest::TerminalStop(TerminalStop { terminal: "t".into() });

    let stopped = hub.call(stop()).await;
    let again = hub.call(stop()).await;
    let rows = TerminalRows { terminal: "t".into(), numbering: Numbering::new(0), from: RowNumber::new(0), count: 1 };
    let shown = hub.call(WorkerRequest::TerminalRows(rows)).await;

    assert_eq!(
        (stopped, again),
        (WorkerOutcome::Response(WorkerResponse::Ok), WorkerOutcome::Response(WorkerResponse::Ok))
    );
    assert!(refused(&shown, ErrorCode::NotFound), "{shown:?}");
    hub.finish().await;
}

/// A stop grace short enough that a test of a shell that ignores hangups doesn't wait out a worker's usual one.
const SHORT_STOP_GRACE: worker::Timers =
    worker::Timers { terminal_stop_grace: Duration::from_millis(200), ..worker::Timers::FOR_TESTS };

/// It ends even a job that ignores hangups, and while the shell runs its exit trap's `sleep` in front.
#[tokio::test]
async fn stopping_a_terminal_ends_its_shell_and_the_job_it_runs() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start_with(dir.path(), SHORT_STOP_GRACE).await;
    hub.open("t", dir.path()).await;
    hub.type_in("t", r#"trap "sleep 60" EXIT; echo "shell $$""#).await;
    let shell = hub.until_pid("shell ").await;
    hub.type_in("t", r#"sh -c 'trap "" HUP; echo "job $$"; exec sleep 60'"#).await;
    let job = hub.until_pid("job ").await;

    let stopped = hub.call(WorkerRequest::TerminalStop(TerminalStop { terminal: "t".into() })).await;

    assert_eq!(stopped, WorkerOutcome::Response(WorkerResponse::Ok));
    assert!(matches!(hub.updates.last(), Some(TerminalUpdate::Exited(_))), "{:?}", hub.updates);
    gone(shell).await;
    gone(job).await;
    hub.finish().await;
}

/// Recording them lets the provider stop them if the worker is killed.
#[tokio::test]
async fn a_terminal_records_its_shell_and_the_job_in_front_while_they_run() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start(dir.path()).await;
    hub.open("t", dir.path()).await;
    hub.type_in("t", r#"echo "shell $$""#).await;
    let shell = hub.until_pid("shell ").await;
    until_recorded(dir.path(), "terminal-t.pid", Some(shell)).await;

    hub.type_in("t", r#"sh -c 'echo "job $$"; exec sleep 60'"#).await;
    let job = hub.until_pid("job ").await;
    until_recorded(dir.path(), "terminal-t.front.pid", Some(job)).await;
    // Control-C, which ends the job, so the shell is in front again.
    hub.call(input("t", "\x03")).await;
    until_recorded(dir.path(), "terminal-t.front.pid", None).await;
    hub.finish().await;

    let left: Vec<_> =
        std::fs::read_dir(process_records_dir(dir.path())).unwrap().flatten().map(|entry| entry.file_name()).collect();
    assert!(left.is_empty(), "{left:?}");
}

/// A worker killed during the grace leaves the job recorded for the provider to stop. The grace here is long
/// enough to read the record in.
#[tokio::test]
async fn a_terminal_being_stopped_keeps_its_job_recorded_until_the_job_has_ended() {
    let dir = tempfile::tempdir().unwrap();
    let timers = worker::Timers { terminal_stop_grace: Duration::from_millis(500), ..worker::Timers::FOR_TESTS };
    let mut hub = Hub::start_with(dir.path(), timers).await;
    hub.open("t", dir.path()).await;
    let hupped = dir.path().join("hupped");
    // It notes the hangup and runs on until killed. It waits on `sleep` with `wait`, which a hangup interrupts, since
    // `sh` holds a trap until the command it runs in front ends.
    let job =
        format!(r#"sh -c 'trap ": > {}" HUP; echo "job $$"; while :; do sleep 60 & wait $!; done'"#, hupped.display());
    hub.type_in("t", &job).await;
    let job = hub.until_pid("job ").await;
    until_recorded(dir.path(), "terminal-t.front.pid", Some(job)).await;
    let front = process_records_dir(dir.path()).join("terminal-t.front.pid");
    let while_stopping = async {
        waiting::task::until(WAIT, "the job was never hung up on", || hupped.exists()).await;
        process::ProcessRecord::read(&front).map(|record| record.pid)
    };

    let stop = hub.call(WorkerRequest::TerminalStop(TerminalStop { terminal: "t".into() }));
    let (stopped, recorded) = tokio::join!(stop, while_stopping);

    assert_eq!(stopped, WorkerOutcome::Response(WorkerResponse::Ok));
    assert_eq!(recorded, Some(job), "it was recorded as it was hung up on");
    assert_eq!(process::ProcessRecord::read(&front), None);
    gone(job).await;
    hub.finish().await;
}

#[tokio::test]
async fn stopping_a_terminal_ends_a_shell_that_doesnt_end_when_its_hung_up_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start_with(dir.path(), SHORT_STOP_GRACE).await;
    hub.open("t", dir.path()).await;
    hub.type_in("t", r#"trap "" HUP; echo "shell $$""#).await;
    let shell = hub.until_pid("shell ").await;

    let stopped = hub.call(WorkerRequest::TerminalStop(TerminalStop { terminal: "t".into() })).await;

    assert_eq!(stopped, WorkerOutcome::Response(WorkerResponse::Ok));
    assert!(matches!(hub.updates.last(), Some(TerminalUpdate::Exited(_))), "{:?}", hub.updates);
    gone(shell).await;
    hub.finish().await;
}

#[tokio::test]
async fn a_worker_that_stops_ends_its_terminals() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start(dir.path()).await;
    hub.open("t", dir.path()).await;
    hub.type_in("t", r#"echo "shell $$""#).await;
    let shell = hub.until_pid("shell ").await;

    let updates = hub.finish().await;

    assert!(matches!(updates.last(), Some(TerminalUpdate::Exited(_))), "{updates:?}");
    gone(shell).await;
}

#[tokio::test]
async fn typing_into_a_terminal_that_isnt_running_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = Hub::start(dir.path()).await;

    let typed = hub.call(input("t", "ls")).await;

    assert!(refused(&typed, ErrorCode::NotFound), "{typed:?}");
    hub.finish().await;
}

/// Waits until `name` records `pid`, or until no record is left if `None`.
async fn until_recorded(dir: &Path, name: &str, pid: Option<u32>) {
    let path = process_records_dir(dir).join(name);
    let recorded = || process::ProcessRecord::read(&path).map(|record| record.pid);
    waiting::task::until_ok(WAIT, || match recorded() {
        found if found == pid => Ok(()),
        found => Err(format!("{name} records {found:?}, not {pid:?}")),
    })
    .await;
}

async fn gone(pid: u32) {
    if !waiting::task::up_to(WAIT, || process::start_time(pid).is_none()).await {
        let mut ps = std::process::Command::new("ps");
        let ps = ps.args(["-o", "pid,ppid,pgid,stat,command", "-p"]).arg(pid.to_string()).output().unwrap();
        panic!("process {pid} is still running: {}", String::from_utf8_lossy(&ps.stdout))
    }
}
