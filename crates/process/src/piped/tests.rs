use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};

use super::*;
use crate::testing::install_program;
use crate::{Environment, Signal, signal_group};

const STAND_IN: &str = env!("CARGO_BIN_FILE_CHROME_STANDIN_chrome_standin");

/// A copy in a folder of the test's, since the stand-in writes what it was asked beside itself.
fn stand_in(dir: &Path) -> PathBuf {
    let path = dir.join(format!("chrome{}", std::env::consts::EXE_SUFFIX));
    install_program(Path::new(STAND_IN), &path).unwrap();
    path
}

fn told(numbers: PipeNumbers) -> Vec<OsString> {
    vec![format!("--remote-debugging-io-pipes={},{}", numbers.reads, numbers.writes).into()]
}

#[test]
fn a_program_reads_what_is_written_to_its_pipe_and_writes_to_the_other() {
    let dir = tempfile::tempdir().unwrap();

    let (program, pipes) = start_piped(&stand_in(dir.path()), told, &Environment::NONE, None).unwrap();
    let Pipes { mut to_program, from_program } = pipes;
    to_program.write_all(b"{\"id\":7,\"method\":\"Browser.getVersion\"}\0").unwrap();
    let mut reply = Vec::new();
    BufReader::new(from_program).read_until(0, &mut reply).unwrap();
    drop(to_program);

    let reply: serde_json::Value = serde_json::from_slice(&reply[..reply.len() - 1]).unwrap();
    assert_eq!(reply["id"], 7);
    assert_eq!(reply["result"]["product"], "Chrome/158.0.8127.107");
    assert!(program.wait().unwrap().success(), "it ends once its pipe does");
}

/// A later value replaces an earlier one, as one does a value this process has for the same name.
#[test]
fn a_program_sees_what_is_added_to_its_environment_with_the_last_value_for_a_name() {
    let dir = tempfile::tempdir().unwrap();
    let name = "BREAKPAD_DUMP_LOCATION";
    let environment = Environment::NONE.with(name, "first").with(name, "last");

    let (program, pipes) = start_piped(&stand_in(dir.path()), told, &environment, None).unwrap();
    drop(pipes);
    program.wait().unwrap();

    let record = std::fs::read_to_string(dir.path().join("standin-record.jsonl")).unwrap();
    let started: serde_json::Value = serde_json::from_str(record.lines().next().unwrap()).unwrap();
    assert_eq!(started["dumps"], "last");
}

#[test]
fn a_program_with_pipes_leads_its_group_so_stopping_the_group_ends_it() {
    let dir = tempfile::tempdir().unwrap();
    let (program, _pipes) = start_piped(&stand_in(dir.path()), told, &Environment::NONE, None).unwrap();

    signal_group(program.id(), Signal::Kill);

    assert!(!program.wait().unwrap().success());
}

#[test]
fn a_file_that_isnt_a_program_fails_to_start() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(format!("chrome{}", std::env::consts::EXE_SUFFIX));
    crate::testing::write_program(&path, "not a program").unwrap();

    let started = start_piped(&path, told, &Environment::NONE, None);

    assert!(started.is_err());
}
