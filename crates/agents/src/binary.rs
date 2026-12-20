use std::path::PathBuf;

use crate::BinaryLookup;

/// `PATH` first, then the places the installers use. A hub started from Finder may have neither
/// `~/.local/bin` nor Homebrew on its `PATH`, and it may not be able to read the login shell's.
pub(crate) fn resolve_binary(name: &str, extra: &[&str], lookup: &BinaryLookup) -> Option<PathBuf> {
    if let Some(path) = &lookup.explicit {
        return Some(path.clone());
    }
    // On Windows that's the program its installer puts in place, and not the script npm installs.
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let on_path = lookup.path.iter().flat_map(std::env::split_paths).map(|dir| dir.join(&file));
    let installed = lookup.home.iter().flat_map(|home| {
        std::iter::once(".local/bin").chain(extra.iter().copied()).map(|dir| home.join(dir).join(&file))
    });
    let system = ["/opt/homebrew/bin", "/usr/local/bin"].map(|dir| PathBuf::from(dir).join(&file));
    on_path.chain(installed).chain(system).find(|path| process::is_executable(path))
}
