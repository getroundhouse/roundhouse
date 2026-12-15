use protocol::link::Link;
use protocol::model::{SetupStatus, WorkspaceStatus};
use protocol::worker::reads::{CachedPullRequest, ChecksRead, WorkspaceRead, WorkspacesListed, setup};
use serde_json::{Value, json};

use super::chats;
use super::values::{optional, starter, time};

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
    let mut result = optional(json!({
        "workspace":Link::Workspace(w.workspace.clone()).to_string(),"name":w.name,"title":w.title,
        "branch":w.branch,"base":w.base,"repository":w.repository,"started_by":starter(&w.started_by),
        "archived_at":w.archived_at_ms.map(time),"followed_by_you":w.followed_by_you,
    }));
    if let Some(project) = &w.project {
        result["project_name"] = json!(project.name);
        result["project"] = json!(Link::Project(project.id.clone()).to_string());
    }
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
    let mut item =
        crate::hub::tools::mcp::pull_requests::summary(pr.state, pr.merge_state, pr.review, pr.queued, pr.draft);
    item["number"] = json!(pr.number);
    item["observed_at"] = json!(time(pr.observed_at_ms));
    if let Some(c) = &pr.checks {
        item["checks"] = checks(c);
    }
    item
}
