use std::path::Path;
use std::time::{Duration, Instant};

use process::testing::WholeEnvironment;
#[cfg(unix)]
use protocol::computer::MAX_OUTPUT_BYTES;
use protocol::computer::{ClientCommand, ClientTarget, CommandContext, CommandResult, CommandSpec, End, Refusal};
use protocol::model::{DeviceId, RunId};
#[cfg(unix)]
use rrpc_jobs::Cancellation;
use rrpc_jobs::Job;

use super::Commands;

const ENOUGH: Duration = Duration::from_secs(30);

fn commands(home: &Path) -> Commands {
    commands_in(home, Path::new("/bin/sh"))
}

fn commands_in(home: &Path, shell: &Path) -> Commands {
    Commands::new(WholeEnvironment::for_a_test(home).given().with("SHELL", shell), home.to_path_buf())
}

fn context() -> CommandContext {
    let target = ClientTarget { device: DeviceId::from("a-device"), access: "access".into() };
    CommandContext { target, chat: "s".into(), run: RunId::new(1) }
}

fn job(n: u8) -> Job<ClientCommand> {
    Job::from_id([n; 16])
}

async fn spec(commands: &Commands, command: &str) -> CommandSpec {
    CommandSpec { command: command.to_owned(), cwd: commands.resolve_folder(None).await.unwrap() }
}

async fn start(commands: &Commands, n: u8, command: &str) -> Result<(), Refusal> {
    let prepared = commands.prepare(&context(), job(n), spec(commands, command).await).await.unwrap()?;
    if let Some(prepared) = prepared {
        commands.launch(prepared, Instant::now() + waiting::LIMIT).unwrap();
    }
    commands.reply(job(n)).await.map(drop).unwrap();
    Ok(())
}

async fn ran(commands: &Commands, n: u8, command: &str) -> CommandResult {
    start(commands, n, command).await.unwrap();
    commands.jobs().result(job(n), ENOUGH).await.unwrap().expect("the command to end")
}

#[tokio::test]
async fn a_folder_is_found_from_the_home_folder_and_has_to_exist() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join("tides")).unwrap();
    std::fs::write(home.path().join("file"), "").unwrap();
    let commands = commands(home.path());
    let real = dunce::canonicalize(home.path()).unwrap();
    let tides = real.join("tides").to_str().unwrap().into();

    let home = commands.resolve_folder(None).await.unwrap();

    assert_eq!(Path::new(home.as_str()), real);
    assert_eq!(commands.resolve_folder(Some("~")).await, Ok(home));
    assert_eq!(commands.resolve_folder(Some("~/tides")).await.as_ref(), Ok(&tides));
    assert_eq!(commands.resolve_folder(Some("tides")).await, Ok(tides));
    assert_eq!(commands.resolve_folder(Some("file")).await, Err(Refusal::UnknownFolder));
    assert_eq!(commands.resolve_folder(Some("missing")).await, Err(Refusal::UnknownFolder));
}

#[tokio::test]
async fn a_command_keeps_quoted_spaces_and_its_exit_code() {
    let home = tempfile::tempdir().unwrap();
    let result = ran(&commands(home.path()), 1, "echo 'two  spaces'; exit 3").await;
    let stdout = std::str::from_utf8(result.stdout.as_slice()).unwrap();

    assert_eq!(result.end, End::Exit(3));
    assert_eq!(stdout.trim_end(), "two  spaces");
}

#[cfg(unix)]
#[tokio::test]
async fn a_commands_exit_and_both_its_streams_come_back() {
    let home = tempfile::tempdir().unwrap();
    let commands = commands(home.path());

    let result = ran(&commands, 1, "pwd; echo wrong >&2; exit 3").await;

    let here = format!("{}\n", dunce::canonicalize(home.path()).unwrap().display());
    assert_eq!(result.end, End::Exit(3));
    assert_eq!((result.stdout.as_slice(), result.stderr.as_slice()), (here.as_bytes(), &b"wrong\n"[..]));
    assert!(!result.truncated);
}

/// `sh` can't read `<(…)`, as fish can't read a `for` loop.
#[cfg(unix)]
#[tokio::test]
async fn a_login_shell_that_isnt_bash_or_zsh_hands_the_command_to_bash_with_its_environment() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join(".profile"), "export TIDE='from  profile'\n").unwrap();
    let commands = commands_in(home.path(), process::testing::login_shell());

    let result = ran(&commands, 1, "cat <(echo \"$TIDE\"); exit 3").await;

    assert_eq!((result.end, result.stdout.as_slice()), (End::Exit(3), &b"from  profile\n"[..]));
}

#[cfg(unix)]
#[tokio::test]
async fn a_login_shell_of_bash_or_zsh_runs_the_command_itself() {
    let home = tempfile::tempdir().unwrap();
    for (n, name) in [(1, "bash"), (2, "zsh")] {
        let shell = home.path().join(name);
        process::testing::write_program(&shell, "#!/bin/sh\necho \"$@\"\n").unwrap();

        let result = ran(&commands_in(home.path(), &shell), n, "echo tide").await;

        assert_eq!((result.end, result.stdout.as_slice()), (End::Exit(0), &b"-l -c echo tide\n"[..]), "{name}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn only_the_end_of_a_long_output_is_kept() {
    let home = tempfile::tempdir().unwrap();

    let result = ran(&commands(home.path()), 1, "yes tide | head -c 300000; echo last").await;

    assert_eq!(result.end, End::Exit(0));
    assert_eq!(result.stdout.len(), MAX_OUTPUT_BYTES);
    assert!(result.stdout.as_slice().ends_with(b"last\n"));
    assert!(result.truncated);
}

#[cfg(unix)]
#[tokio::test]
async fn a_command_sent_again_runs_once_and_another_cant_take_its_id() {
    let home = tempfile::tempdir().unwrap();
    let commands = commands(home.path());

    let first = ran(&commands, 1, "echo ran >> log; wc -l < log").await;
    let again = ran(&commands, 1, "echo ran >> log; wc -l < log").await;
    let other = commands.prepare(&context(), job(1), spec(&commands, "echo other >> log").await).await;

    assert_eq!(again, first);
    assert!(matches!(other, Err(rrpc::Error::Conflict)));
    assert_eq!(std::fs::read_to_string(home.path().join("log")).unwrap(), "ran\n");
}

/// The marker's last line never comes, since the whole group goes with the shell.
#[cfg(unix)]
#[tokio::test]
async fn stopping_a_command_ends_what_it_started_and_keeps_its_output() {
    let home = tempfile::tempdir().unwrap();
    let commands = commands(home.path());
    start(&commands, 1, "echo begun; echo $$ > pid; sleep 600 & wait").await.unwrap();
    let pid = home.path().join("pid");
    waiting::task::wait("the command to begin", || std::fs::read_to_string(&pid).is_ok_and(|pid| pid.ends_with('\n')))
        .await;
    let leader: u32 = std::fs::read_to_string(&pid).unwrap().trim().parse().unwrap();

    let cancelled = commands.jobs().cancel(&job(1).run()).unwrap();
    let result = commands.jobs().result(job(1), ENOUGH).await.unwrap().unwrap();
    let after = commands.jobs().cancel(&job(1).run()).unwrap();

    assert_eq!((cancelled, after), (Cancellation::Requested, Cancellation::AlreadyFinished));
    assert_eq!((result.end, result.stdout.as_slice()), (End::Signalled, &b"begun\n"[..]));
    waiting::task::wait("everything it started to end", || !process::group_running(leader)).await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_command_past_its_limit_is_stopped() {
    let home = tempfile::tempdir().unwrap();
    let mut commands = commands(home.path());
    commands.limit = Duration::from_millis(50);

    let result = ran(&commands, 1, "sleep 600").await;

    assert_eq!(result.end, End::TimedOut);
}

#[tokio::test]
async fn a_folder_that_went_after_approval_needs_asking_about_again() {
    let home = tempfile::tempdir().unwrap();
    let commands = commands(home.path());
    std::fs::create_dir(home.path().join("gone")).unwrap();
    let gone =
        CommandSpec { command: "echo ran".to_owned(), cwd: commands.resolve_folder(Some("gone")).await.unwrap() };
    std::fs::remove_dir(home.path().join("gone")).unwrap();

    let refused = commands.prepare(&context(), job(1), gone).await.unwrap().map(drop);

    assert_eq!(refused, Err(Refusal::TargetChanged));
    assert_eq!(commands.jobs().under_way(), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn too_many_commands_at_once_are_refused() {
    let home = tempfile::tempdir().unwrap();
    let mut commands = commands(home.path());
    commands.room = std::sync::Arc::new(tokio::sync::Semaphore::new(1));
    start(&commands, 1, "sleep 600").await.unwrap();

    let refused = commands.resolve_folder(None).await;
    let cwd = dunce::canonicalize(home.path()).unwrap();
    let spec = CommandSpec { command: "true".into(), cwd: cwd.to_str().unwrap().into() };
    let another = commands.prepare(&context(), job(2), spec).await.unwrap().map(drop);
    commands.jobs().cancel_all();
    commands.jobs().result(job(1), ENOUGH).await.unwrap().unwrap();
    let next = start(&commands, 3, "true").await;

    assert_eq!((refused, another, next), (Err(Refusal::Busy), Err(Refusal::Busy), Ok(())));
}

#[cfg(unix)]
#[tokio::test]
async fn a_command_that_reads_its_input_finds_it_closed() {
    let home = tempfile::tempdir().unwrap();

    let result = ran(&commands(home.path()), 1, "cat; echo done").await;

    assert_eq!((result.end, result.stdout.as_slice()), (End::Exit(0), &b"done\n"[..]));
}
