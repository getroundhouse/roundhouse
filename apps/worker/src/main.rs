use std::process::ExitCode;

release_guard::forbid_testing_in_release!();

fn main() -> anyhow::Result<ExitCode> {
    worker_app::run(worker_app::Config::new(protocol::this_build!()))
}
