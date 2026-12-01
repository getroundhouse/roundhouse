use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How long a build is kept after it last changed, even with nothing marking it as run from, since a placed build is
/// unmarked until the hub it starts marks it, and one run by a process that couldn't mark it stays unmarked. Placing a
/// build and starting from it take seconds.
const KEEP_FOR: Duration = Duration::from_hours(24);

/// Making a temporary file takes well under a second.
pub const ABANDONED_AFTER: Duration = Duration::from_mins(10);

pub struct Builds<'a> {
    pub dir: &'a Path,
    pub is_build: fn(&str) -> bool,
    /// The one processes run from comes first, since a build goes only once none is run from, and the rest stay once
    /// one is.
    pub programs: &'a [String],
    pub temporary_prefix: &'a str,
}

impl Builds<'_> {
    /// Removes each build no process runs from, older than [`KEEP_FOR`] and not in `keep`, and every abandoned
    /// temporary file.
    pub fn remove_unused(&self, keep: &[PathBuf]) {
        let now = SystemTime::now();
        for dir in self.build_dirs() {
            self.remove_abandoned(&dir, now);
            if !keep.contains(&dir) {
                self.remove_if_unused(&dir, now);
            }
        }
    }

    fn build_dirs(&self) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(self.dir) else { return Vec::new() };
        entries
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let named = entry.file_name().to_str().is_some_and(self.is_build);
                (named && entry.file_type().ok()?.is_dir()).then(|| entry.path())
            })
            .collect()
    }

    fn remove_if_unused(&self, dir: &Path, now: SystemTime) {
        if self.programs.iter().all(|program| gone_unless_used(&dir.join(program), now)) {
            // Only if it's empty, so not while a program is on its way in.
            let _ = std::fs::remove_dir(dir);
        }
    }

    fn remove_abandoned(&self, dir: &Path, now: SystemTime) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for path in entries.filter_map(|entry| Some(entry.ok()?.path())) {
            let name = path.file_name().and_then(|name| name.to_str());
            let temporary = name.is_some_and(|name| name.starts_with(self.temporary_prefix));
            if temporary && !changed_within(&path, ABANDONED_AFTER, now) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// Whether nothing is left at `program`. It's removed while claimed, so nothing starting from it can mark it first.
fn gone_unless_used(program: &Path, now: SystemTime) -> bool {
    match crate::claim_unused(program) {
        Ok(Some(_claimed)) => !changed_within(program, KEEP_FOR, now) && std::fs::remove_file(program).is_ok(),
        Ok(None) => false,
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    }
}

/// `true` also when the time it changed can't be read, or is after `now`.
fn changed_within(path: &Path, span: Duration, now: SystemTime) -> bool {
    let Ok(changed) = std::fs::metadata(path).and_then(|file| file.modified()) else { return true };
    !now.duration_since(changed).is_ok_and(|since| since >= span)
}
