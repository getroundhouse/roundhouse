//! What a Mac checks, the signature of a build Apple notarized, has no stand-in, so only that a Mac refuses a build
//! without one is tested.

use super::installer::{Installer, release};

#[test]
fn a_hub_that_isnt_signed_is_refused_and_nothing_of_it_runs() {
    let installer = Installer::new("macos-arm64");
    release(&installer.bench, "0.1.1");
    installer.machine("Darwin", "arm64");

    installer.assert_refused("isn't signed by Roundhouse's team and notarized by Apple");
}
