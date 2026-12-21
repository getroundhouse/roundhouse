use std::sync::Arc;

use browser::{Browser, Contexts};
use parking_lot::Mutex;
use tokio::sync::{Notify, oneshot};
use tokio::time::Instant;
use tracing::{info, warn};

use super::sessions::State;
use super::table::Closed;

/// Keeps the browser until it exits, it's asked to stop, or no session is open, closing each session that's unused
/// meanwhile, and then stops it, which removes its profile.
pub(super) async fn keep(
    mut browser: Browser,
    state: Arc<Mutex<State>>,
    contexts: Contexts,
    mut asked_to_stop: oneshot::Receiver<()>,
    nudge: Arc<Notify>,
) {
    loop {
        let due = due(&state);
        State::note_keeper_checked(&mut state.lock());
        tokio::select! {
            () = browser.exited() => {
                warn!(name: "browser.exited", "The browser exited, so its sessions have gone, and it starts again as one is asked for");
                let mut state = state.lock();
                if state.running.take().is_some() {
                    state.table.close_all(Closed::BrowserExited);
                }
                break;
            }
            // Its sender has gone, as it's dropped to stop the browser.
            _ = &mut asked_to_stop => break,
            () = nudge.notified() => {}
            () = until(due) => {
                let unused = state.lock().table.close_unused(Instant::now());
                for context in &unused {
                    // One the browser doesn't close stays in it, unused, until the browser stops.
                    let _ = contexts.close(context).await;
                }
                if none_open(&state) {
                    info!(name: "browser.unused", "No browser session is open, so the browser stops");
                    break;
                }
            }
        }
    }
    browser.stop().await;
}

/// When the keeper next has something to do by itself: at once, with no session open or opening, or as the next is
/// due to close as unused.
fn due(state: &Mutex<State>) -> Option<Instant> {
    let state = state.lock();
    if state.table.is_empty() && state.opening.is_none() { Some(Instant::now()) } else { state.table.next_unused_at() }
}

/// Whether the browser stops for having no session open or opening, which takes it out of the state, so the next
/// session starts another.
fn none_open(state: &Mutex<State>) -> bool {
    let mut state = state.lock();
    let none = state.table.is_empty() && state.opening.is_none();
    if none {
        state.running = None;
    }
    none
}

#[expect(clippy::disallowed_methods, reason = "when the next session is due to close as unused")]
async fn until(due: Option<Instant>) {
    match due {
        Some(due) => tokio::time::sleep_until(due).await,
        None => std::future::pending().await,
    }
}
