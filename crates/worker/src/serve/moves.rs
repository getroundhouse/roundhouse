//! One move at a time for each worktree. A move goes on after the hub that asked has gone, so the next hub's question
//! waits for it and finds how it ended.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;

/// Keyed by path as the hub spells it, which is the one spelling it has.
#[derive(Default)]
pub(super) struct Moves(Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>);

impl Moves {
    pub(super) async fn alone(&self, path: &Path) -> Alone<'_> {
        let lock = self.0.lock().entry(path.to_path_buf()).or_default().clone();
        Alone { moves: self, path: path.to_path_buf(), held: lock.lock_owned().await }
    }
}

pub(super) struct Alone<'a> {
    moves: &'a Moves,
    path: PathBuf,
    held: tokio::sync::OwnedMutexGuard<()>,
}

impl Drop for Alone<'_> {
    fn drop(&mut self) {
        let mut moves = self.moves.0.lock();
        // Held only by the map and this, so nothing else waits for it.
        if Arc::strong_count(tokio::sync::OwnedMutexGuard::mutex(&self.held)) == 2 {
            moves.remove(&self.path);
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[tokio::test]
    async fn one_worktree_s_turn_holds_up_no_other() {
        let moves = Moves::default();

        let _held = moves.alone(Path::new("/c/a")).await;
        let _other = waiting::task::for_signal("another worktree waited", moves.alone(Path::new("/c/b"))).await;
    }

    /// The last to leave lets go of the path, so nothing is kept for a worktree nobody is moving.
    #[tokio::test]
    async fn each_waits_for_the_one_before_it_on_the_same_worktree() {
        let moves = Moves::default();
        let path = Path::new("/c/a");
        let first = moves.alone(path).await;
        let mut second = std::pin::pin!(moves.alone(path));
        let early = tokio::select! {
            biased;
            _ = &mut second => true,
            () = std::future::ready(()) => false,
        };
        assert!(!early, "the second didn't wait for the first");

        drop(first);
        let second = waiting::task::for_signal("second to acquire after first drops", second).await;
        let mut third = std::pin::pin!(moves.alone(path));
        let beside_the_second = tokio::select! {
            biased;
            _ = &mut third => true,
            () = std::future::ready(()) => false,
        };
        assert!(!beside_the_second, "the third didn't wait for the second");
        drop(second);
        drop(waiting::task::for_signal("third to acquire after second drops", third).await);

        assert!(moves.0.lock().is_empty(), "the path is let go of once nobody has it");
    }
}
