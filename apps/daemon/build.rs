use std::env;
use std::error::Error;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    // The app's icon, as the hub's bundle has on a Mac.
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("../desktop/icons/AppIcon.ico");
    windows_resources::embed(&windows_resources::HUB, Some(&icon), |name| env::var(name).ok())?;
    // The Swift runtime's path, which the daemon needs on a Mac for Cua Driver, as `crates/computer-helper/build.rs`
    // says.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo::rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    }
    Ok(())
}
