use std::cmp::Reverse;

use protocol::client::chat_lists::WorkspaceRow;
use protocol::model::ArchiveFilter;

pub fn archived(w: &WorkspaceRow) -> bool {
    ArchiveFilter::Only.lists(w.status)
}

pub fn number(w: &WorkspaceRow) -> Option<String> {
    if let Some(link) = w.pull_request_linked() {
        return Some(format!("#{}", link.number));
    }
    w.pull_request.map(|pr| format!("#{}", pr.number.get()))
}

/// Exact names, branches and PRs before substring matches within each archive state.
pub fn rank(w: &WorkspaceRow, pr: Option<&str>, query: &str) -> Option<(bool, bool, Reverse<i64>)> {
    let name = w.name.to_lowercase();
    let branch = w.branch.as_str().to_lowercase();
    let pr = pr.unwrap_or_default();
    let exact = name == query || branch == query || pr == query || pr.strip_prefix('#') == Some(query);
    (exact
        || name.contains(query)
        || branch.contains(query)
        || w.label().to_lowercase().contains(query)
        || pr.contains(query))
    .then(|| (archived(w), !exact, Reverse(w.last_active_at_ms())))
}
