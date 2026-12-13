use protocol::link::Link;
use protocol::model::{MergeState, PrState, Review, SetupStatus, WorkspaceStatus};
use protocol::worker::reads::{CachedPullRequest, ChecksRead, WorkspaceRead, WorkspacesListed};
use serde_json::{Value, json};

use super::chats;
use super::values::{optional, setup, starter, time};

pub(super) fn list(page: &WorkspacesListed) -> Value {
    let header = json!({"total":page.total,"matched":page.matched});
    let groups = page.workspaces.iter().enumerate().map(|(i, w)| {
        let entry = workspace(w, false);
        let left = page.remaining + (page.workspaces.len() - i - 1);
        let next = (left > 0).then(|| json!({"before":entry["workspace"],"remaining":left}));
        ([entry], next)
    });
    super::pages::page(header, |body| &mut body["workspaces"], groups)
}

pub(super) fn workspace(w: &WorkspaceRead, detail: bool) -> Value {
    let follows: Vec<_> = w.followed_by_you.iter().map(|id| Link::Follow(id.clone()).to_string()).collect();
    let mut result = optional(json!({
        "workspace":Link::Workspace(w.workspace.clone()).to_string(),"name":w.name,"title":w.title,
        "branch":w.branch,"base":w.base,"repository":w.repository,"started_by":starter(&w.started_by),
        "archived_at":w.archived_at_ms.map(time),"followed_by_you":follows,
    }));
    if w.state != WorkspaceStatus::Ready {
        result["state"] = json!(w.state);
    }
    if !matches!(w.setup, SetupStatus::Succeeded | SetupStatus::NotStarted) {
        result["setup"] = setup(w.setup);
    }
    if detail || w.state != WorkspaceStatus::Archived {
        result["chats"] = Value::Array(w.chats.iter().map(chats::summary).collect());
    }
    result["pull_request"] = pull_request(&w.pull_request);
    result
}

fn checks(c: &ChecksRead) -> Value {
    optional(
        json!({"revision":c.revision,"observed_at":time(c.observed_at_ms),"requirements_known":c.requirements_known,
        "passed":c.passed,"pending":c.pending,"unknown":c.unknown,"failed":c.failed}),
    )
}

fn pull_request(cached: &CachedPullRequest) -> Value {
    let pr = match cached {
        CachedPullRequest::Absent => return Value::Null,
        CachedPullRequest::Unknown => return json!({"state":"unknown"}),
        CachedPullRequest::Found { summary } => summary,
    };
    let state = match pr.state {
        PrState::Open => "open",
        PrState::Closed => "closed",
        PrState::Merged => "merged",
        PrState::Unknown => "unknown",
    };
    let merge = match pr.merge_state {
        MergeState::Behind => "behind",
        MergeState::Blocked => "blocked",
        MergeState::Clean => "clean",
        MergeState::Dirty => "dirty",
        MergeState::Draft => "draft",
        MergeState::HasHooks => "has_hooks",
        MergeState::Unstable => "unstable",
        MergeState::Computing => "computing",
        MergeState::Unknown => "unknown",
    };
    let review = match pr.review {
        Review::Approved => "approved",
        Review::ChangesRequested => "changes_requested",
        Review::Required => "required",
        Review::NotRequired => "not_required",
        Review::Unknown => "unknown",
    };
    optional(json!({"number":pr.number,"state":state,"draft":pr.draft,"queued":pr.queued,"merge_state":merge,
        "review":review,"observed_at":time(pr.observed_at_ms),"checks":pr.checks.as_ref().map(checks)}))
}
