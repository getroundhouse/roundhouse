//! GPUI's Windows backend loads icon 1 from its own program and registers it on its one window class. MSVC's linker
//! and LLVM's take the `.res` this writes as it is, so building needs no resource compiler, on Windows or a Mac.

use anyhow::Context as _;
use std::fs;
use std::path::Path;

pub(crate) fn embed(ico: &Path, out_dir: &Path) -> anyhow::Result<()> {
    println!("cargo::rerun-if-changed={}", ico.display());
    let icon = fs::read(ico).with_context(|| format!("couldn't read {}", ico.display()))?;
    let compiled =
        windows_icon::from_ico(&icon).with_context(|| format!("couldn't make a .res from {}", ico.display()))?;
    let path = out_dir.join("app-icon.res");
    fs::write(&path, compiled).with_context(|| format!("couldn't write {}", path.display()))?;
    println!("cargo::rustc-link-arg-bin=roundhouse-desktop={}", path.display());
    Ok(())
}
