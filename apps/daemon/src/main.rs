use std::process::ExitCode;

release_guard::forbid_testing_in_release!(feature = "testing");

fn main() -> anyhow::Result<ExitCode> {
    daemon::run(daemon::Config::new(protocol::this_build!()))
}
