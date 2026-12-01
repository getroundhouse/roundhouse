mod app_icon;

use std::env;
use std::error::Error;
use std::path::{Path, PathBuf};

const APP_ICON: &str = "icons/AppIcon.ico";

fn main() -> Result<(), Box<dyn Error>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    // Only for MSVC's ABI, since MSVC's linker and LLVM's take a `.res` as it is. A build for `windows-gnu` links with
    // GNU's ld, which isn't one of them, so it goes without the icon rather than risk a program that doesn't link.
    let windows = env::var("CARGO_CFG_TARGET_OS")? == "windows";
    if windows && env::var("CARGO_CFG_TARGET_ENV")? == "msvc" {
        app_icon::embed(&dir.join(APP_ICON), &out_dir)?;
    }
    Ok(())
}
