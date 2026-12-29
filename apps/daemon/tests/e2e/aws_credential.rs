use process::testing::WholeEnvironment;

/// The worker's own tests cover what it prints when there are some.
#[test]
fn the_command_awss_tools_run_says_why_there_are_no_credentials_and_prints_none() {
    let dir = tempfile::tempdir().unwrap();
    let mut command = WholeEnvironment::for_a_test(&dir.path().join("home"))
        .command(env!("CARGO_BIN_FILE_WORKER_BINARY_roundhouse-worker"));

    let ran = command.args(["aws-credential", "--"]).arg(dir.path().join("aws")).output().unwrap();

    let text = |bytes| String::from_utf8(bytes).unwrap();
    let gone = "Roundhouse’s worker isn’t answering, so there are no AWS credentials. Try again.\n";
    assert_eq!((ran.status.code(), text(ran.stdout), text(ran.stderr)), (Some(1), String::new(), gone.to_owned()));
}
