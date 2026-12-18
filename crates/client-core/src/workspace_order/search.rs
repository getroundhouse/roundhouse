use std::cmp::Reverse;

use protocol::model::{ArchiveFilter, Workspace};

use crate::records::Snapshot;

pub fn archived(w: &Workspace) -> bool {
    ArchiveFilter::Only.lists(w.status)
}

pub fn number(records: &Snapshot, w: &Workspace) -> Option<String> {
    use protocol::model::Observed;
    if let Some(link) = w.pull_request_linked() {
        return Some(format!("#{}", link.number));
    }
    match records.workspace_pull_request(&w.id) {
        Observed::Current { value } | Observed::AsOf { value, .. } => {
            value.map(|pr| format!("#{}", pr.own.pull_request.number.get()))
        }
        Observed::NotKnown | Observed::Unknown => None,
    }
}

/// Exact names, branches and PRs before substring matches within each archive state.
pub fn rank(w: &Workspace, pr: Option<&str>, query: &str) -> Option<(bool, bool, Reverse<i64>)> {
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
