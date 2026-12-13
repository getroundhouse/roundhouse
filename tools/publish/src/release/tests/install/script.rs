//! `site/hub/install.sh`, the script that installs a hub, which downloads what a release published here. Its tests
//! run it against the bench's bucket, so it can't come to read a feed differently from how `merge` writes one.

use std::fs;
use std::path::Path;

fn in_repo(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The script as it's published.
pub(super) fn script() -> String {
    in_repo("site/hub/install.sh")
}

/// Where releases are published, as `url`, or the key their feed is signed with, as `key`, as `crates/update-feed`
/// holds each and builds it into every app and hub.
pub(super) fn published(name: &str) -> String {
    in_repo(&format!("crates/update-feed/update-feed.{name}")).trim().to_owned()
}

#[test]
fn the_script_s_key_and_address_are_the_ones_apps_and_hubs_are_built_with() {
    let script = script();

    for (name, held) in [("releases", published("url")), ("key", published("key"))] {
        assert!(script.lines().any(|line| line == format!("{name}={held}")), "{name}");
    }
}
