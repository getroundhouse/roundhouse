//! macOS's and Windows' watch, from the top of the worktree, since `FSEvents` watches a whole tree for about the same
//! at any size, and Windows watches a folder and all in it with one handle.

use std::path::PathBuf;
use std::sync::Arc;

use notify::{PathOp, RecommendedWatcher, RecursiveMode, Watcher as _};
use tracing::warn;

use super::heard::Heard;
use super::system::{TooMany, Watching, folders_in, os_watcher, unwatch};

/// Whether each top folder is watched on its own, which it is on Windows, since a build's burst into `target/` can fill
/// notify's buffer, and then the watch starts again. So `target/`, and a `node_modules/` at the top, aren't watched
/// there.
#[cfg_attr(
    target_os = "linux",
    expect(dead_code, reason = "Linux watches each folder, and builds this only for tests")
)]
pub(super) const WATCH_EACH_TOP_FOLDER: bool = cfg!(windows);

pub(super) struct FromTheTop {
    watcher: RecommendedWatcher,
    root: PathBuf,
    each_top_folder: bool,
}

impl FromTheTop {
    /// `None` if the OS won't watch the worktree.
    pub(super) fn start(heard: &Arc<Heard>, each_top_folder: bool) -> Option<Self> {
        match Self::watching(heard, each_top_folder) {
            Ok(watching) => Some(watching),
            Err(e) => {
                warn!(
                    name: "changes.watch_failed",
                    worktree = %heard.root.display(),
                    error = %e,
                    "The OS can't watch a worktree, so it's read on a timer"
                );
                None
            }
        }
    }

    fn watching(heard: &Arc<Heard>, each_top_folder: bool) -> notify::Result<Self> {
        let mut watcher = os_watcher(heard)?;
        let mut paths = Vec::new();
        if each_top_folder {
            paths.push(PathOp::watch_non_recursive(&heard.root));
            let ignored = heard.ignored.read();
            for folder in folders_in(&heard.root) {
                if folder.strip_prefix(&heard.root).is_ok_and(|from_top| !ignored.covers(from_top)) {
                    paths.push(PathOp::watch_recursive(folder));
                }
            }
        } else {
            paths.push(PathOp::watch_recursive(&heard.root));
        }
        if let Some(git_dir) = heard.git_dir.as_ref().filter(|git_dir| !git_dir.starts_with(&heard.root)) {
            paths.push(PathOp::watch_non_recursive(git_dir));
        }
        watcher.update_paths(paths)?;
        Ok(Self { watcher, root: heard.root.clone(), each_top_folder })
    }
}

impl Watching for FromTheTop {
    fn add(&mut self, folders: &[PathBuf]) -> Result<(), TooMany> {
        if !self.each_top_folder {
            return Ok(());
        }
        for folder in folders.iter().filter(|folder| folder.parent() == Some(self.root.as_path())) {
            // One gone again already is heard as it goes.
            let _ = self.watcher.watch(folder, RecursiveMode::Recursive);
        }
        Ok(())
    }

    fn forget(&mut self, folders: &[PathBuf]) {
        if self.each_top_folder {
            let top: Vec<PathBuf> =
                folders.iter().filter(|folder| folder.parent() == Some(self.root.as_path())).cloned().collect();
            unwatch(&mut self.watcher, &top);
        }
    }
}
