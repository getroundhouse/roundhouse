use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use super::arriving::Load;
use super::going::Navigation;
use crate::contexts::PageState;

/// How long a page that has loaded is given for its network to go quiet, as one that draws its content with scripts
/// after it loads does. A page that keeps polling never does.
const SETTLING: Duration = Duration::from_secs(3);
/// How long a page that changed in place goes with no request beginning or ending before its network counts as quiet,
/// as long as Chrome's `networkAlmostIdle` waits. A page that changes in place says no lifecycle event, so this is
/// counted from `Network`'s events instead. *Unconfirmed.*
const QUIET_FOR: Duration = Duration::from_millis(500);

/// Where a tab's page was in its loads, the tabs it opened and its requests, so a wait can tell a new one.
#[derive(Clone, Copy)]
pub(super) struct Mark {
    pub(super) document: u64,
    loads: u64,
    pub(super) opened: u64,
    pub(super) network: u64,
}

impl Mark {
    pub(super) fn of(state: &PageState) -> Self {
        Self { document: state.document, loads: state.loads, opened: state.opened, network: state.network }
    }

    pub(super) fn loading_began(self, state: &PageState) -> bool {
        state.document != self.document || state.loads != self.loads
    }
}

/// Wait for all requests to end and the page to stay quiet for [`QUIET_FOR`]. Chrome can report a fetch after
/// a same-document load stops, so count from then even if the action itself took longer than the quiet interval.
pub(super) async fn network_quiet(
    page: &mut watch::Receiver<PageState>,
    mut seen: Mark,
    mut since: Instant,
    read_by: Instant,
) {
    let until = (Instant::now() + SETTLING).min(read_by);
    loop {
        let check_at = {
            let state = page.borrow_and_update();
            if state.dialog.is_some() {
                return;
            }
            if seen.loading_began(&state) || state.network != seen.network {
                (seen, since) = (Mark::of(&state), Instant::now());
            }
            if state.requests.is_empty() { (since + QUIET_FOR).min(until) } else { until }
        };
        if Instant::now() >= check_at {
            return;
        }
        let Ok(Ok(())) = tokio::time::timeout_at(check_at, page.changed()).await else { return };
    }
}

/// Whether a page began loading after `at` and finished by `until`, and then waits for its network to go quiet, for a
/// while. A load that stops on the same document, as going to a fragment of the page or a link answered with 204
/// does, ends the wait. A dialog ends both waits, since it holds the page.
pub(super) async fn loaded(
    page: &mut watch::Receiver<PageState>,
    at: Mark,
    navigation: Navigation,
    until: Instant,
) -> Load {
    let done = |state: &PageState| {
        let stopped_in_place =
            navigation == Navigation::MayStayInPlace && state.loads != at.loads && !state.going_through_history;
        state.dialog.is_some() || (!state.loading && (state.document != at.document || stopped_in_place))
    };
    if !waited(page, until, done).await {
        return if navigation == Navigation::NewDocument || page.borrow().document != at.document {
            Load::StillLoading
        } else {
            Load::SamePage
        };
    }
    if page.borrow().document == at.document {
        return Load::SamePage;
    }
    let quiet = |state: &PageState| state.dialog.is_some() || state.quiet;
    waited(page, (Instant::now() + SETTLING).min(until), quiet).await;
    Load::NewPage
}

/// Whether the page's state came to hold `holds` by `until`.
pub(super) async fn waited(
    page: &mut watch::Receiver<PageState>,
    until: Instant,
    holds: impl FnMut(&PageState) -> bool,
) -> bool {
    matches!(tokio::time::timeout_at(until, page.wait_for(holds)).await, Ok(Ok(_)))
}

#[cfg(test)]
mod tests {
    use std::pin::pin;
    use std::task::{Context, Waker};

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_loaded_document_with_a_busy_network_waits_until_the_read_cutoff() {
        let at = Mark::of(&PageState::default());
        let (_keep, mut page) = watch::channel(PageState { document: 1, quiet: false, ..PageState::default() });
        let read_by = Instant::now() + Duration::from_secs(2);

        let load = loaded(&mut page, at, Navigation::NewDocument, read_by);
        assert_eq!(waits_until(load, read_by).await, Load::NewPage);
    }

    #[tokio::test(start_paused = true)]
    async fn a_click_with_an_open_request_waits_until_the_read_cutoff() {
        let at = Mark::of(&PageState::default());
        let mut state = PageState { network: 1, ..PageState::default() };
        state.requests.insert("click".to_owned());
        let (_keep, mut page) = watch::channel(state);
        // An open request keeps the page busy even past the quiet interval.
        for budget in [Duration::from_millis(500), Duration::from_secs(1)] {
            let clicked = Instant::now();
            let read_by = clicked + budget;
            waits_until(network_quiet(&mut page, at, clicked, read_by), read_by).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_navigation_in_place_waits_for_a_request_reported_after_the_load_stops() {
        let at = Mark::of(&PageState::default());
        let started = Instant::now();
        tokio::time::advance(QUIET_FOR).await;
        let (events, mut page) = watch::channel(PageState { loads: 1, ..PageState::default() });
        let read_by = Instant::now() + SETTLING;

        let mut quiet = pin!(network_quiet(&mut page, at, started, read_by));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(quiet.as_mut().poll(&mut cx).is_pending());
        events.send_modify(|state| {
            state.requests.insert("results".to_owned());
            state.network += 1;
        });
        tokio::time::advance(QUIET_FOR).await;
        assert!(quiet.as_mut().poll(&mut cx).is_pending());
        events.send_modify(|state| {
            state.requests.clear();
            state.network += 1;
        });

        waits_until(quiet, Instant::now() + QUIET_FOR).await;
    }

    async fn waits_until<T>(waiting: impl Future<Output = T>, cutoff: Instant) -> T {
        let mut waiting = pin!(waiting);
        let mut cx = Context::from_waker(Waker::noop());
        assert!(waiting.as_mut().poll(&mut cx).is_pending());
        tokio::time::advance((cutoff - Instant::now()).checked_sub(Duration::from_millis(1)).unwrap()).await;
        assert!(waiting.as_mut().poll(&mut cx).is_pending());

        let result = waiting.await;
        assert_eq!(Instant::now(), cutoff);
        result
    }
}
