use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use protocol::paths::Paths;

static NEXT_LINKING: AtomicU64 = AtomicU64::new(0);

/// Renamed over the fixed path, which Windows allows while a program runs from it, so the path always holds a whole
/// hub. Another client starting a hub at once can put its own build there after this one, and this one then starts
/// that hub, as when two clients race to start one anyway.
pub(in super::super) fn place(paths: &Paths, copy: &Path) -> io::Result<PathBuf> {
    let fixed = paths.fixed_hub();
    let linking = paths.linking_hub(NEXT_LINKING.fetch_add(1, Ordering::Relaxed));
    std::fs::hard_link(copy, &linking)
        .map_err(|e| io::Error::new(e.kind(), format!("linking {} to {}: {e}", copy.display(), linking.display())))?;
    std::fs::rename(&linking, &fixed).map_err(|e| {
        let _ = std::fs::remove_file(&linking);
        io::Error::new(e.kind(), format!("putting {} at {}: {e}", copy.display(), fixed.display()))
    })?;
    Ok(fixed)
}

/// One that another client is placing just then can go too, which only has that client start its hub from its build's
/// copy.
pub(in super::super) fn remove_leftovers(paths: &Paths) {
    let Ok(entries) = std::fs::read_dir(&paths.daemons_dir) else { return };
    let prefix = protocol::paths::linking_hub_prefix();
    for path in entries.filter_map(|entry| Some(entry.ok()?.path())) {
        let leftover = path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with(&prefix));
        // It's removed while it's claimed, so nothing starting from it can mark it first.
        if leftover && let Ok(Some(_claimed)) = process::claim_unused(&path) {
            let _ = std::fs::remove_file(&path);
        }
    }
}
