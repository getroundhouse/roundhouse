use std::path::Path;
#[cfg(unix)]
use std::time::Duration;
use std::time::Instant;

use process::testing::WholeEnvironment;
use protocol::client::v7::HubToClient;
#[cfg(unix)]
use protocol::computer::End;
use protocol::computer::services::CommandExecutor as _;
use protocol::computer::{ClientTarget, CommandContext, CommandSpec, Refusal};
use protocol::model::{DeviceId, RunId};
use rrpc::Context;
use rrpc_jobs::Job;

use super::Host;
use super::answering::Answering;
use crate::Commands;

#[cfg(unix)]
const ENOUGH: Duration = Duration::from_secs(30);

fn host(home: &Path) -> Host {
    let machine = WholeEnvironment::for_a_test(home).given().with("SHELL", "/bin/sh");
    Host::new(Commands::new(machine, home.to_path_buf()))
}

fn answering(host: &Host) -> Answering {
    Answering::new(host.clone(), "this".into())
}

fn cx(method: &str) -> Context {
    let method = HubToClient::spec().method(method).unwrap();
    Context::incoming(method, Instant::now() + waiting::LIMIT, None, false).unwrap()
}

fn target(device: &str, access: &str) -> ClientTarget {
    ClientTarget { device: DeviceId::from(device), access: access.into() }
}

async fn folder(host: &Host, target: ClientTarget) -> Result<(), Refusal> {
    let answer = answering(host).resolve_folder(cx("CommandExecutor.resolve_folder"), target, None).await.unwrap();
    answer.into_reply().unwrap().map(drop)
}

async fn command(host: &Host, n: u8, target: ClientTarget, command: &str, cwd: &str) -> Result<(), Refusal> {
    let context = CommandContext { target, chat: "s".into(), run: RunId::new(1) };
    let spec = CommandSpec { command: command.to_owned(), cwd: cwd.into() };
    let answer =
        answering(host).start(cx("CommandExecutor.start"), context, Job::from_id([n; 16]), spec).await.unwrap();
    answer.into_reply().unwrap().map(drop)
}

#[tokio::test]
async fn a_hub_can_do_nothing_until_the_person_here_allows_it() {
    let home = tempfile::tempdir().unwrap();
    let host = host(home.path());
    let now = target("this", "now");

    let before = (host.offer(), folder(&host, now.clone()).await);
    host.allow(Some("now".into()));
    let after = folder(&host, now).await;

    assert_eq!(before, (None, Err(Refusal::AccessOff)));
    assert_eq!(after, Ok(()));
    assert_eq!(host.offer().unwrap().access, "now".into());
}

#[tokio::test]
async fn a_request_for_another_computer_or_an_earlier_access_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let host = host(home.path());
    host.allow(Some("before".into()));
    host.allow(None);
    host.allow(Some("now".into()));
    let cwd = home.path().to_str().unwrap();

    let changed = [target("this", "before"), target("another", "now")];
    for target in changed {
        assert_eq!(folder(&host, target.clone()).await, Err(Refusal::TargetChanged));
        assert_eq!(command(&host, 1, target, "touch ran", cwd).await, Err(Refusal::TargetChanged));
    }
    assert!(!home.path().join("ran").exists());
}

/// The access goes between the last check of the request and the start of its command.
#[tokio::test]
async fn a_command_thats_ready_never_starts_once_its_access_is_gone() {
    let home = tempfile::tempdir().unwrap();
    let host = host(home.path());
    let commands = &host.0.commands;
    let cwd = commands.resolve_folder(None).await.unwrap();
    let spec = CommandSpec { command: "touch ran".to_owned(), cwd };
    let before = target("this", "before");
    let context = CommandContext { target: before.clone(), chat: "s".into(), run: RunId::new(1) };
    host.allow(Some("before".into()));
    let ready =
        async |n| commands.prepare(&context, Job::from_id([n; 16]), spec.clone()).await.unwrap().unwrap().unwrap();
    let (first, second) = (ready(1).await, ready(2).await);
    let until = Instant::now() + waiting::LIMIT;

    host.allow(None);
    let off = answering(&host).launch(&before, first, until).unwrap();
    host.allow(Some("now".into()));
    let anew = answering(&host).launch(&before, second, until).unwrap();

    assert_eq!((off, anew), (Err(Refusal::AccessOff), Err(Refusal::TargetChanged)));
    assert_eq!(commands.jobs().under_way(), 0);
    assert!(!home.path().join("ran").exists());
}

/// Hold the only blocking thread so neither folder checks nor process startup can proceed. The RPC thread
/// can still serve a separate request, and turning access off catches both stages of startup.
#[cfg(unix)]
#[test]
fn a_stall_during_startup_keeps_the_switch_responsive_and_neither_command_runs_afterwards() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().max_blocking_threads(1).build().unwrap();
    runtime.block_on(async {
        let home = tempfile::tempdir().unwrap();
        let host = host(home.path());
        let commands = &host.0.commands;
        host.allow(Some("now".into()));
        let now = target("this", "now");
        let context = CommandContext { target: now.clone(), chat: "s".into(), run: RunId::new(1) };
        let cwd = commands.resolve_folder(None).await.unwrap();
        let spec = CommandSpec { command: "touch first".into(), cwd: cwd.clone() };
        let job = Job::from_id([1; 16]);
        let ready = commands.prepare(&context, job, spec).await.unwrap().unwrap().unwrap();
        let (release, held) = std::sync::mpsc::channel();
        let blocked = tokio::task::spawn_blocking(move || held.recv_timeout(waiting::LIMIT).unwrap());

        answering(&host).launch(&now, ready, Instant::now() + waiting::LIMIT).unwrap().unwrap();
        let mut second = std::pin::pin!(command(&host, 2, now.clone(), "touch second", cwd.as_str()));
        let mut read = std::pin::pin!(folder(&host, now.clone()));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(second.as_mut().poll(&mut cx).is_pending());
        assert!(read.as_mut().poll(&mut cx).is_pending());
        assert_eq!(commands.jobs().under_way(), 1);
        assert_eq!(folder(&host, target("other", "now")).await, Err(Refusal::TargetChanged));
        host.allow(None);
        assert_eq!(folder(&host, now).await, Err(Refusal::AccessOff));
        release.send(()).unwrap();
        blocked.await.unwrap();

        assert_eq!(second.await, Err(Refusal::AccessOff));
        assert_eq!(read.await, Err(Refusal::AccessOff));
        let result = commands.jobs().result(job, ENOUGH).await.unwrap().unwrap();
        assert_eq!(result.end, End::Signalled);
        assert!(!home.path().join("first").exists() && !home.path().join("second").exists());
    });
}

/// What answered the hub goes with its connection, and what it started doesn't.
#[cfg(unix)]
#[tokio::test]
async fn a_running_command_ends_by_itself_after_a_disconnect() {
    let home = tempfile::tempdir().unwrap();
    let host = host(home.path());
    host.allow(Some("now".into()));
    let cwd = dunce::canonicalize(home.path()).unwrap();
    let waits = "until [ -e go ]; do sleep 0.05; done; echo finished";

    command(&host, 1, target("this", "now"), waits, cwd.to_str().unwrap()).await.unwrap();
    std::fs::write(home.path().join("go"), "").unwrap();
    let result = host.0.commands.jobs().result(Job::from_id([1; 16]), ENOUGH).await.unwrap().unwrap();

    assert_eq!((result.end, result.stdout.as_slice()), (End::Exit(0), &b"finished\n"[..]));
}

#[cfg(unix)]
#[tokio::test]
async fn taking_access_away_stops_a_running_command() {
    let home = tempfile::tempdir().unwrap();
    let host = host(home.path());
    let now = target("this", "now");
    host.allow(Some("now".into()));
    let cwd = dunce::canonicalize(home.path()).unwrap();
    command(&host, 1, now, "sleep 600", cwd.to_str().unwrap()).await.unwrap();
    host.allow(None);
    host.allow(Some("now".into()));
    let result = host.0.commands.jobs().result(Job::from_id([1; 16]), ENOUGH).await.unwrap().unwrap();

    assert_eq!(result.end, End::Signalled);
}
