use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

use super::ids::TargetId;
use crate::client::Event;

/// What a tab's events have said of the page it shows, as they arrive, once `Page` is enabled as the tab attaches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PageState {
    /// Documents the tab's main frame has shown so far, counting one it went back to, so a change of it is a new page.
    pub(crate) document: u64,
    /// The main frame has started loading and hasn't stopped.
    pub(crate) loading: bool,
    /// Times the main frame has started loading, so one that starts and stops between two looks, as going to a
    /// fragment of the page or a link answered with 204 does within milliseconds, is still seen.
    pub(crate) loads: u64,
    /// The main frame is going back or forward to another document. Chrome restores one it kept in its back/forward
    /// cache by stopping loading before it says the frame navigated, so a load that stops meanwhile isn't over.
    pub(crate) going_through_history: bool,
    /// The main frame's document has had at most two requests open for half a second, which Chrome calls
    /// `networkAlmostIdle`.
    pub(crate) quiet: bool,
    pub(crate) dialog: Option<Dialog>,
    /// Tabs the page has opened so far, each counted once it's listed beside this one.
    pub(crate) opened: u64,
    /// The requests of the tab's page and its frames from its site that have begun and not ended, by Chrome's ID for
    /// each, since following them last began, as it does for each tool that moves the page.
    pub(crate) requests: BTreeSet<String>,
    /// Times a request has begun or ended, so a page whose network goes quiet can be told from one still fetching.
    pub(crate) network: u64,
}

/// An `alert`, `confirm`, `prompt` or `beforeunload` dialog, which holds its page until it's answered, so nothing
/// that runs in the page answers meanwhile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub kind: DialogKind,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DialogKind {
    Alert,
    Confirm,
    Prompt,
    #[serde(rename = "beforeunload")]
    BeforeUnload,
}

/// Whether the event changes what's known of the page, which is then changed. `main` is the tab's main frame, whose
/// ID is the tab's.
pub(super) fn heard(state: &mut PageState, main: &TargetId, event: &Event) -> bool {
    let of_main = |params: &Value| params["frameId"].as_str() == Some(main.0.as_str());
    let params = &event.params;
    match event.method.as_str() {
        "Page.frameNavigated" if params["frame"]["parentId"].is_null() => {
            state.document += 1;
            // A page Chrome kept and shows again says no `networkAlmostIdle`, and is as quiet as it was kept.
            (state.quiet, state.going_through_history) = (params["type"] == "BackForwardCacheRestore", false);
        }
        "Page.frameStartedNavigating" if of_main(params) => {
            state.going_through_history = params["navigationType"] == "historyDifferentDocument";
        }
        "Page.frameStartedLoading" if of_main(params) => {
            (state.loading, state.quiet) = (true, false);
            state.loads += 1;
        }
        "Page.frameStoppedLoading" if of_main(params) => state.loading = false,
        "Page.lifecycleEvent" if of_main(params) => match params["name"].as_str() {
            Some("init") => state.quiet = false,
            Some("networkAlmostIdle") => state.quiet = true,
            _ => return false,
        },
        "Page.javascriptDialogOpening" => {
            let Ok(kind) = serde_json::from_value(params["type"].clone()) else { return false };
            let message = params["message"].as_str().unwrap_or_default().to_string();
            state.dialog = Some(Dialog { kind, message });
        }
        "Page.javascriptDialogClosed" => state.dialog = None,
        "Network.requestWillBeSent" => {
            let Some(id) = params["requestId"].as_str() else { return false };
            state.requests.insert(id.to_string());
            state.network += 1;
        }
        // One begun before it was followed isn't counted, since it says nothing of what was done since.
        "Network.loadingFinished" | "Network.loadingFailed" => {
            if !params["requestId"].as_str().is_some_and(|id| state.requests.remove(id)) {
                return false;
            }
            state.network += 1;
        }
        _ => return false,
    }
    true
}
