//! Ending a worker with the agents it started, each a real process leading a group. Each reads a pipe that only its
//! test holds, or waits in its test's folder, so none outlives a test that fails.

use std::io::PipeReader;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use process::ProcessRecord;
use protocol::model::InstanceId;

use super::LocalProvider;
use super::tests::{killed_if_left, provider, record_agent, record_worker, until_there};
use crate::Provider as _;

async fn an_instance(dir: &Path) -> (LocalProvider, InstanceId, PathBuf) {
    let (provider, id) = (provider(dir), InstanceId::from("i"));
    provider.create(&id, None, None).await.unwrap();
    let instance = provider.instance_dir(&id);
    (provider, id, instance)
}

/// `held` is its stderr, for what it starts to read, since a shell gives a background command no input.
fn group(script: &str, input: &PipeReader, output: impl Into<Stdio>, held: &PipeReader) -> Child {
    let (input, held) = (input.try_clone().unwrap(), held.try_clone().unwrap());
    let mut command = Command::new("sh");
    command.args(["-c", script]).process_group(0).stdin(input).stdout(output).stderr(held).spawn().unwrap()
}

fn record(instance: &Path, name: &str, agent: &Child) {
    record_agent(instance, name, agent.id(), &process::start_time(agent.id()).unwrap());
}

#[tokio::test]
async fn what_an_idle_agent_left_running_is_ended_with_its_worker() {
    for now in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (provider, id, instance) = an_instance(dir.path()).await;
        let (held, _until_the_test_ends) = std::io::pipe().unwrap();
        let (agents_input, workers_end) = std::io::pipe().unwrap();
        let mut worker = group("exec cat", &held, workers_end, &held);
        let left = dir.path().join("left");
        let leaves_a_command = format!("{{ : > '{}'; exec cat <&2; }} & exec cat", left.display());
        let mut agent = group(&leaves_a_command, &agents_input, Stdio::null(), &held);
        record_worker(&instance, &worker);
        record(&instance, "s.pid", &agent);
        until_there(&left, "the agent's command to run").await;

        // A process is listed until it's waited for, so the provider finds the worker gone only after the agent.
        let leader = agent.id();
        let reaped = std::thread::spawn(move || (agent.wait().unwrap(), worker.wait().unwrap()));
        let ended = if now { provider.kill_worker(&id).await } else { provider.end_worker(&id).await };
        let left_running = killed_if_left(leader);

        ended.unwrap();
        let (_, worker) = reaped.join().unwrap();
        assert_eq!(worker.signal(), Some(if now { libc::SIGKILL } else { libc::SIGTERM }));
        assert!(!left_running, "the agent's command outlived the worker, with now: {now}");
    }
}

/// The worker goes only once its agent has been asked to stop, and records another agent as it goes.
#[tokio::test]
async fn agents_are_asked_to_stop_with_their_worker_and_one_recorded_meanwhile_after_it() {
    const PATIENT: Duration = Duration::from_secs(600);
    let dir = tempfile::tempdir().unwrap();
    let (provider, id, instance) = an_instance(dir.path()).await;
    let (held, _until_the_test_ends) = std::io::pipe().unwrap();
    let at = |name: &str| dir.path().join(name).display().to_string();
    let (test, asked, late_record) = (dir.path().display(), at("asked"), at("late.pid"));
    let until_the_test_ends = format!("while [ -d {test} ]; do sleep 0.05; done");
    let agent = format!("trap ': > {asked}; exit' TERM; : > {}; {until_the_test_ends}", at("agent"));
    let worker = format!(
        "trap 'while [ -d {test} ] && [ ! -f {asked} ]; do sleep 0.05; done; mv {late_record} {}; exit' TERM; \
         : > {}; {until_the_test_ends}",
        instance.join("agents/late.pid").display(),
        at("worker"),
    );
    let [mut worker, mut agent, mut late] =
        [&worker, &agent, "exec cat"].map(|script| group(script, &held, Stdio::null(), &held));
    record_worker(&instance, &worker);
    record(&instance, "s.pid", &agent);
    ProcessRecord::write(Path::new(&late_record), late.id()).unwrap();
    for ready in ["agent", "worker"] {
        until_there(Path::new(&at(ready)), "a group to wait to be asked").await;
    }

    let leaders = [worker.id(), agent.id(), late.id()];
    let reaped = [
        std::thread::spawn(move || worker.wait().unwrap()),
        std::thread::spawn(move || agent.wait().unwrap()),
        std::thread::spawn(move || late.wait().unwrap()),
    ];
    let ending = tokio::spawn(async move { provider.end(&id, PATIENT).await });
    let ended = waiting::task::up_to(waiting::LIMIT, || ending.is_finished()).await;
    let left = leaders.map(killed_if_left);

    assert!(ended, "the agent was asked only once the worker had gone, or not at all");
    assert_eq!(left, [false; 3]);
    let [worker, agent, late] = reaped.map(|reaped| reaped.join().unwrap().signal());
    assert_eq!([worker, agent], [None, None], "each stopped by itself, once asked");
    assert_eq!(late, Some(libc::SIGTERM), "it was found once the worker had gone");
}

#[tokio::test]
async fn ending_the_worker_leaves_alone_what_a_record_doesnt_prove_is_its_agents() {
    let dir = tempfile::tempdir().unwrap();
    let (provider, id, instance) = an_instance(dir.path()).await;
    let (held, _until_the_test_ends) = std::io::pipe().unwrap();
    let [mut worker, mut reused, mut unproven] = [(); 3].map(|()| group("exec cat", &held, Stdio::null(), &held));
    record_worker(&instance, &worker);
    let records = [
        record_agent(&instance, "reused.pid", reused.id(), "Thu Jan  1 00:00:00 1970"),
        record_agent(&instance, "unproven.pid", unproven.id(), ""),
    ];
    let reaped = std::thread::spawn(move || worker.wait().unwrap());

    provider.end_worker(&id).await.unwrap();

    assert_eq!(reaped.join().unwrap().signal(), Some(libc::SIGTERM));
    for (other, record) in [&mut reused, &mut unproven].into_iter().zip(records) {
        assert!(other.try_wait().unwrap().is_none(), "{} was taken for an agent", record.display());
        assert!(!record.exists(), "the record still goes");
        other.kill().unwrap();
        other.wait().unwrap();
    }
}
