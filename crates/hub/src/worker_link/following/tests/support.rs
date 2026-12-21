use tokio::sync::watch;

/// Returns a stand-in's sets once they're as `done` says, which comes before the clock moves, since nothing else is
/// waited for, and otherwise fails once [`waiting::LIMIT`] elapses.
pub(super) async fn until<T: Clone>(sets: &mut watch::Receiver<Vec<T>>, done: impl FnMut(&Vec<T>) -> bool) -> Vec<T> {
    waiting::task::for_signal("the stand-in wasn't set what was waited for", sets.wait_for(done)).await.unwrap().clone()
}

pub(super) async fn until_set<T: Clone>(sets: &mut watch::Receiver<Vec<T>>, count: usize) -> Vec<T> {
    until(sets, |sets| sets.len() >= count).await
}
