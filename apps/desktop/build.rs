use std::env;
use std::error::Error;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/AppIcon.ico");
    windows_resources::embed(&windows_resources::DESKTOP, Some(&icon), |name| env::var(name).ok())?;
    Ok(())
}
