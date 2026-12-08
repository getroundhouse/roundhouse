use std::env;
use std::error::Error;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    // The app's icon, as the hub's bundle has on a Mac.
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("../desktop/icons/AppIcon.ico");
    windows_resources::embed(&windows_resources::HUB, Some(&icon), |name| env::var(name).ok())?;
    Ok(())
}
