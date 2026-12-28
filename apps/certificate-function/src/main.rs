release_guard::forbid_testing_in_release!();

fn main() -> anyhow::Result<()> {
    certificate_function::run()
}
