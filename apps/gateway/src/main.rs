use clap::Parser as _;

release_guard::forbid_testing_in_release!();

fn main() -> anyhow::Result<()> {
    gateway::run(gateway::Args::parse())
}
