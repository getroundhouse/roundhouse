//! Brings the build of Chrome for Testing that the real browser's test starts up to Google's Stable channel, and starts
//! it once, so a first start's asking for its user agent, and a Mac's first check of a new program, come before the
//! tests, whose time each is limited. CI runs it before them:
//!
//! ```sh
//! cargo run -p browser --example chrome_for_tests
//! ```
//!
//! When Google's listing can't be read, the build already there is started.

use std::error::Error;

use browser::testing::builds_for_tests;
use browser::{Browser, Builds};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let builds = builds_for_tests().ok_or("Chrome for Testing has no build for this machine")?;
    let updating = builds.clone();
    match tokio::task::spawn_blocking(move || updating.update()).await? {
        Ok(updated) => println!("{updated:?}"),
        Err(e) if has_a_build(&builds)? => {
            println!("Starting the build already here, since Stable's couldn't be read: {e}");
        }
        Err(e) => return Err(e.into()),
    }
    let dir = tempfile::tempdir()?;
    let (browser, _events) =
        Browser::start(&builds, &dir.path().join("profile"), &dir.path().join("browser.log")).await?;
    println!("Started Chrome {}", browser.version());
    browser.stop().await;
    Ok(())
}

fn has_a_build(builds: &Builds) -> Result<bool, std::io::Error> {
    Ok(!builds.installed()?.is_empty())
}
