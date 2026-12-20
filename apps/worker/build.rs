use std::env;
use std::error::Error;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    // Use the same icon as the hub.
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("../desktop/icons/AppIcon.ico");
    windows_resources::embed(&windows_resources::WORKER, Some(&icon), |name| env::var(name).ok())?;
    // The Swift runtime's path, which the worker needs on a Mac for Cua Driver, as `crates/computer-helper/build.rs`
    // says.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo::rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
        // Velopack signs the desktop recursively. Embed the worker's identifier so codesign keeps it across builds.
        let plist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/package/Worker.Info.plist");
        println!("cargo::rerun-if-changed={}", plist.display());
        println!("cargo::rustc-link-arg-bin=roundhouse-worker=-Wl,-sectcreate,__TEXT,__info_plist,{}", plist.display());
    }
    Ok(())
}
