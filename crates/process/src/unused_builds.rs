use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How long a build is kept after it last changed, even with nothing marking it as run from, since a placed build is
/// unmarked until the hub it starts marks it, and one run by a process that couldn't mark it stays unmarked. Placing a
/// build and starting from it take seconds.
const KEEP_FOR: Duration = Duration::from_hours(24);

/// Making a temporary file or folder takes well under a second.
pub const ABANDONED_AFTER: Duration = Duration::from_mins(10);

pub struct Builds<'a> {
    pub dir: &'a Path,
    pub is_build: fn(&str) -> bool,
    /// Each as a path from a build's directory. One inside a folder there, as a Mac's bundle keeps its program, goes
    /// with the whole folder. The one processes run from comes first, since a build goes only once none is run from,
    /// and the rest stay once one is.
    pub programs: &'a [PathBuf],
    pub temporary_prefix: &'a str,
}

impl Builds<'_> {
    /// Removes each build no process runs from, older than [`KEEP_FOR`] and not in `keep`, and every abandoned
    /// temporary file or folder.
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
        if self.programs.iter().all(|program| self.gone_unless_used(dir, program, now)) {
            // Only if it's empty, so not while a program is on its way in.
            let _ = std::fs::remove_dir(dir);
        }
    }

    fn remove_abandoned(&self, dir: &Path, now: SystemTime) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.filter_map(Result::ok) {
            let temporary = entry.file_name().to_str().is_some_and(|name| name.starts_with(self.temporary_prefix));
            if temporary && !changed_within(&entry.path(), ABANDONED_AFTER, now) {
                let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
                let _ = if folder { std::fs::remove_dir_all(entry.path()) } else { std::fs::remove_file(entry.path()) };
            }
        }
    }

    /// Whether nothing is left at `program`, a path from `dir`. It's removed while claimed, so nothing starting from it
    /// can mark it first.
    fn gone_unless_used(&self, dir: &Path, program: &Path, now: SystemTime) -> bool {
        let file = dir.join(program);
        match crate::claim_unused(&file) {
            Ok(Some(_claimed)) => !changed_within(&file, KEEP_FOR, now) && self.remove(dir, program).is_ok(),
            Ok(None) => false,
            Err(e) => e.kind() == io::ErrorKind::NotFound,
        }
    }

    /// A folder that holds `program` is moved to a temporary name first, so whatever looks for the program finds all of
    /// the folder or none of it, and one whose removal is cut short goes as an abandoned one does.
    fn remove(&self, dir: &Path, program: &Path) -> io::Result<()> {
        let mut parts = program.components();
        let (Some(folder), Some(_)) = (parts.next(), parts.next()) else {
            return std::fs::remove_file(dir.join(program));
        };
        let aside = dir.join(format!("{}{}.removing", self.temporary_prefix, std::process::id()));
        std::fs::rename(dir.join(folder), &aside)?;
        std::fs::remove_dir_all(aside)
    }
}

/// `true` also when the time it changed can't be read, or is after `now`.
fn changed_within(path: &Path, span: Duration, now: SystemTime) -> bool {
    let Ok(changed) = std::fs::metadata(path).and_then(|file| file.modified()) else { return true };
    !now.duration_since(changed).is_ok_and(|since| since >= span)
}
