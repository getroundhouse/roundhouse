use protocol::link::Link;
use protocol::model::ProjectId;
use serde_json::{Value, json};

use super::calls::problem;
use super::pages::page;
use crate::hub::tools::mcp::Caller;
use crate::store::Store;

pub(super) async fn list(caller: &Caller<'_>, after: Option<ProjectId>) -> Result<Value, Value> {
    let hub = caller.hub;
    let current = hub.workspace(&caller.session.workspace_id).await.map_err(|e| problem("workspace", &e))?.project_id;
    let projects = hub.blocking(Store::project_names).await.map_err(|e| problem("project", &e))?;
    let start = match after {
        None => 0,
        Some(id) => {
            projects.iter().position(|p| p.project.id == id).ok_or_else(|| {
                json!({
                    "code":"invalid_input","field":"after","message":"Use after from the previous page."
                })
            })? + 1
        }
    };
    let groups = projects.iter().enumerate().skip(start).map(|(i, p)| {
        let repositories: Vec<_> = p.repositories.iter().map(|(_, name)| name).collect();
        let project = Link::Project(p.project.id.clone()).to_string();
        let row = json!({
            "project":project, "name":p.project.name, "current":p.project.id == current,
            "repositories":repositories
        });
        let next = (i + 1 < projects.len()).then(|| json!({"after":project}));
        ([row], next)
    });
    Ok(page(json!({}), |v| &mut v["projects"], groups))
}
