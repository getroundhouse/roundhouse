use anyhow::Context as _;
use certificate_function::Settings;

release_guard::forbid_testing_in_release!();

fn main() -> anyhow::Result<()> {
    let set = |name: &str| std::env::var(name).with_context(|| format!("reading {name}"));
    certificate_function::run(Settings {
        domain: set("DOMAIN")?,
        gateway: set("GATEWAY")?,
        zone: set("ZONE")?,
        table: set("TABLE")?,
        acme_account: set("ACME_ACCOUNT")?,
    })
}
