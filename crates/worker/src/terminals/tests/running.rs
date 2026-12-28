use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::terminal::{RowNumber, TerminalExit, TerminalRowsReply, Typed};
use protocol::worker::terminals::{TerminalChange, TerminalRows};
use waiting::task::for_signal;

use super::harness::{SIZE, Worker, listed, refused};
use crate::Timers;

/// The hub's environment reaches it too, but for terminal apps' variables, starting it again starts nothing more, and
/// it's listed with when the hub opened it.
#[tokio::test]
async fn a_terminal_runs_a_shell_in_the_worktree_that_does_what_is_typed() {
    let worker = Worker::new();

    worker.open("t").await;
    let mut shown = worker.open("t").await;
    worker.type_in("t", r#"echo "$((6*7)) $TERM $PORT ${TMUX-none} ${GHOSTTY_RESOURCES_DIR-none} $(pwd -P)""#);

    let worktree = worker.dir().canonicalize().unwrap();
    shown.until(&format!("42 xterm-256color 55000 none none {}", worktree.display())).await;
    assert_eq!(worker.listed().running, [listed("t")]);
    worker.finish().await;
}

/// An ask in another numbering is sent none, and told which it is.
#[tokio::test]
async fn rows_of_history_are_sent_by_number() {
    let worker = Worker::new();
    let mut shown = worker.open("t").await;
    worker.type_in("t", "stty -echo; seq -f 'li''ne %g' 1 60; printf 'do''ne'; sleep 60");
    shown.until("done").await;

    let now = worker.numbering("t").await;
    let asked = TerminalRows { terminal: "t".into(), numbering: now, from: RowNumber::new(0), count: 200 };
    let TerminalRowsReply { numbering, first, top, from, rows } = worker.terminals.rows(asked).await.unwrap();

    assert_eq!((numbering, from), (now, first));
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
    worker.finish().await;
}

/// Its ID names the files its processes are recorded in, so one naming a file elsewhere, or one a disk that ignores
/// case would take for another's, is refused.
#[tokio::test]
async fn a_terminal_whose_id_cant_name_a_file_is_refused() {
    let worker = Worker::new();

    for id in ["../t", "T"] {
        let started = worker.start(id, worker.dir(), SIZE).await;
        assert!(refused(&started, ErrorCode::InvalidRequest), "{started:?}");
    }

    assert_eq!(worker.listed().running, []);
}

/// Here, since its folder has gone.
#[tokio::test]
async fn a_terminal_that_cant_start_is_refused_and_the_next_still_starts() {
    let worker = Worker::new();

    let started = worker.start("t", &worker.dir().join("gone"), SIZE).await;
    let none = worker.listed().running;
    let mut shown = worker.open("u").await;
    worker.type_in("u", "echo $((6*7))");

    assert!(refused(&started, ErrorCode::NotFound), "{started:?}");
    assert_eq!(none, []);
    shown.until("42").await;
    worker.finish().await;
}

#[tokio::test]
async fn whoever_reads_the_list_is_told_of_each_start_and_end() {
    let worker = Worker::new();
    let mut followed = worker.listed();

    let mut shown = worker.open("t").await;
    worker.type_in("t", "exit 3");

    assert_eq!(followed.running, []);
    assert_eq!(followed.next().await, TerminalChange::Started(listed("t")));
    let exit = TerminalExit { code: Some(3) };
    assert_eq!(followed.next().await, TerminalChange::Ended { terminal: "t".into(), exit });
    shown.until_ended().await;
    assert_eq!(worker.listed().running, []);
    let typed = worker.typed("t", Typed::Text { text: "ls".into() });
    assert!(refused(&typed, ErrorCode::NotFound), "{typed:?}");
}

/// A stop grace short enough that a test of a shell that ignores hangups doesn't wait out a worker's usual one.
const SHORT_STOP_GRACE: Timers = Timers { terminal_stop_grace: Duration::from_millis(200), ..Timers::FOR_TESTS };

/// It ends even a job that ignores hangups, and while the shell runs its exit trap's `sleep` in front. Its end is told
/// only once both have gone.
#[tokio::test]
async fn stopping_a_terminal_ends_its_shell_and_the_job_it_runs() {
    let worker = Worker::with(SHORT_STOP_GRACE);
    let mut shown = worker.open("t").await;
    worker.type_in("t", r#"trap "sleep 60" EXIT; echo "shell $$""#);
    let shell = shown.until_pid("shell ").await;
    worker.type_in("t", r#"sh -c 'trap "" HUP; echo "job $$"; exec sleep 60'"#);
    let job = shown.until_pid("job ").await;
    let mut followed = worker.listed();

    worker.terminals.stop(&"t".into());
    worker.terminals.stop(&"t".into());

    followed.exit().await;
    gone(shell).await;
    gone(job).await;
    worker.terminals.stop(&"t".into());
}

/// Recording them lets the provider stop them if the worker is killed.
#[tokio::test]
async fn a_terminal_records_its_shell_and_the_job_in_front_while_they_run() {
    let worker = Worker::new();
    let mut shown = worker.open("t").await;
    worker.type_in("t", r#"echo "shell $$""#);
    let shell = shown.until_pid("shell ").await;
    until_recorded(&worker, "terminal-t.pid", Some(shell)).await;

    worker.type_in("t", r#"sh -c 'echo "job $$"; exec sleep 60'"#);
    let job = shown.until_pid("job ").await;
    until_recorded(&worker, "terminal-t.front.pid", Some(job)).await;
    // Control-C, which ends the job, so the shell is in front again.
    worker.typed("t", Typed::Text { text: "\x03".into() }).unwrap();
    until_recorded(&worker, "terminal-t.front.pid", None).await;
    for_signal("the terminal to end", worker.terminals.stop_all()).await.unwrap();

    let left: Vec<_> = std::fs::read_dir(worker.records()).unwrap().flatten().map(|entry| entry.file_name()).collect();
    assert!(left.is_empty(), "{left:?}");
}

/// A worker killed during the grace leaves the job recorded for the provider to stop. The grace here is long
/// enough to read the record in.
#[tokio::test]
async fn a_terminal_being_stopped_keeps_its_job_recorded_until_the_job_has_ended() {
    let worker = Worker::with(Timers { terminal_stop_grace: Duration::from_millis(500), ..Timers::FOR_TESTS });
    let mut shown = worker.open("t").await;
    let hupped = worker.dir().join("hupped");
    // It notes the hangup and runs on until killed. It waits on `sleep` with `wait`, which a hangup interrupts, since
    // `sh` holds a trap until the command it runs in front ends.
    let job =
        format!(r#"sh -c 'trap ": > {}" HUP; echo "job $$"; while :; do sleep 60 & wait $!; done'"#, hupped.display());
    worker.type_in("t", &job);
    let job = shown.until_pid("job ").await;
    until_recorded(&worker, "terminal-t.front.pid", Some(job)).await;
    let front = worker.records().join("terminal-t.front.pid");
    let mut followed = worker.listed();

    worker.terminals.stop(&"t".into());
    waiting::task::wait("the job to be hung up on", || hupped.exists()).await;
    let recorded = process::ProcessRecord::read(&front).map(|record| record.pid);
    followed.exit().await;

    assert_eq!(recorded, Some(job), "it was recorded as it was hung up on");
    assert_eq!(process::ProcessRecord::read(&front), None);
    gone(job).await;
}

#[tokio::test]
async fn a_worker_that_stops_ends_every_shell_and_starts_no_more() {
    let worker = Worker::with(SHORT_STOP_GRACE);
    let mut shown = worker.open("t").await;
    worker.open("u").await;
    // One that ignores hangups, so it has to be killed.
    worker.type_in("t", r#"trap "" HUP; echo "shell $$""#);
    let shell = shown.until_pid("shell ").await;

    let stopped = for_signal("every terminal to end", worker.terminals.stop_all()).await;
    let again = worker.terminals.stop_all().await;
    let started = worker.start("v", worker.dir(), SIZE).await;

    assert_eq!((stopped, again), (Ok(()), Ok(())));
    gone(shell).await;
    assert_eq!(worker.listed().running, []);
    assert!(refused(&started, ErrorCode::Worker), "{started:?}");
}

/// Waits until `name` records `pid`, or until no record is left if `None`.
async fn until_recorded(worker: &Worker, name: &str, pid: Option<u32>) {
    let path = worker.records().join(name);
    let recorded = || process::ProcessRecord::read(&path).map(|record| record.pid);
    waiting::task::wait_ok(|| match recorded() {
        found if found == pid => Ok(()),
        found => Err(format!("{name} records {found:?}, not {pid:?}")),
    })
    .await;
}

async fn gone(pid: u32) {
    if !waiting::task::up_to(waiting::LIMIT, || process::start_time(pid).is_none()).await {
        let mut ps = std::process::Command::new("ps");
        let ps = ps.args(["-o", "pid,ppid,pgid,stat,command", "-p"]).arg(pid.to_string()).output().unwrap();
        panic!("process {pid} is still running: {}", String::from_utf8_lossy(&ps.stdout))
    }
}
