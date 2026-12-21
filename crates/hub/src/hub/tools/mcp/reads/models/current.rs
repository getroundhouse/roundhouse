//! Read the same catalogs as the picker, without refreshing a login or starting a worker.
//! A preview belongs to a new chat at the destination, even in an existing workspace.
use std::sync::Arc;
use std::time::{Duration, Instant};

use protocol::client::agent_catalog::{Catalog, Resolved};
use protocol::model::{AgentKind, ProjectId, ProviderName};
use protocol::model_scale::ModelPreferences;
use protocol::prompt::ModelSelection;
use protocol::worker::reads::TARGET_ANSWER_BYTES;
use serde_json::{Value, json};

use super::super::calls::{problem, unsupported};
use super::super::input::{Input, invalid};
use super::super::values::{optional, size};
use crate::hub::ready::ReadyWorkspace;
use crate::hub::tools::mcp::{Caller, selection};
use crate::store::Scan;

pub(in crate::hub::tools::mcp::reads) async fn read(
    caller: &Caller<'_>,
    input: &Input<'_>,
    project: Option<ProjectId>,
    scale: bool,
) -> Result<Value, Value> {
    let after = match input.field::<usize>("after")? {
        Some(0) => return Err(invalid("after")),
        value => value.unwrap_or_default(),
    };
    let filter = input.field::<AgentKind>("agent")?;
    if filter == Some(AgentKind::Unknown) {
        return Err(invalid("agent"));
    }
    let provider = destination(caller, input, project).await?;
    let deadline = Arc::new(Instant::now() + Duration::from_secs(5));
    let (catalog, _) = caller.hub.model_choices(Scan::new(&deadline)).await.map_err(|e| problem("catalog", &e))?;
    let prefs = catalog.preferences.as_ref().ok_or_else(unsupported)?;
    let models = Models { catalog: &catalog, provider: &provider, prefs };
    if scale { models.scale(after) } else { models.catalog(filter, after) }
}

async fn destination(
    caller: &Caller<'_>,
    input: &Input<'_>,
    project: Option<ProjectId>,
) -> Result<ProviderName, Value> {
    let hub = caller.hub;
    let workspace_error = |e| problem("workspace", &e);
    if let Some(id) = input.workspace_link("workspace")? {
        input.only(&["workspace", "agent", "after"])?;
        let target = hub.target_workspace(&id).await.map_err(workspace_error)?;
        return Ok(ReadyWorkspace::new(target).map_err(workspace_error)?.into_workspace().provider);
    }
    let provider = input.field::<ProviderName>("provider")?;
    let id = match project {
        Some(id) => id,
        None => hub.workspace(&caller.session.workspace_id).await.map_err(workspace_error)?.project_id,
    };
    let project = hub.blocking(move |store| store.get_project(&id)).await.map_err(|e| problem("project", &e))?;
    hub.providers()
        .for_project(&project, provider.as_ref())
        .map(|(name, _)| name.clone())
        .map_err(|e| json!({"code":"invalid_input","field":"provider","message":e.message}))
}

pub(super) struct Models<'a> {
    pub(super) catalog: &'a Catalog,
    pub(super) provider: &'a ProviderName,
    pub(super) prefs: &'a ModelPreferences,
}

impl Models<'_> {
    fn scale(&self, after: usize) -> Result<Value, Value> {
        let levels = &self.prefs.levels;
        let default_index = levels.iter().position(|l| l.id == self.prefs.start_level_id).ok_or_else(unsupported)?;
        let mut body = json!({"default_level":default_index + 1,"levels":[]});
        let mut bytes = size(&body);
        let mut offset = 0;
        let mut rows = Vec::new();
        for (level_index, level) in levels.iter().enumerate() {
            let visible: Vec<_> =
                level.choices.iter().filter(|c| self.catalog.is_agent_available(c.agent, self.provider)).collect();
            if visible.is_empty() {
                continue;
            }
            if offset + visible.len() <= after {
                offset += visible.len();
                continue;
            }
            let resolved = self.catalog.resolve_level(level.id, self.provider, None, |_| true);
            let mut row = json!({"level": level_index + 1, "resolved":resolved.as_ref().map(selected), "choices":[]});
            bytes += size(&row);
            let mut choices = Vec::new();
            let skip = after.saturating_sub(offset);
            offset += skip;
            for choice in &visible[skip..] {
                let pick =
                    if let Resolved::Ready { models, .. } = self.catalog.for_new_chat(choice.agent, self.provider) {
                        self.prefs.select(choice, models)
                    } else {
                        None
                    };
                let mut entry = pick.as_ref().map_or_else(
                    || optional(json!({"agent":choice.agent,"model":choice.model,"effort":choice.effort.as_str()})),
                    selected,
                );
                entry["available"] = json!(pick.is_some());
                bytes += size(&entry) + 1;
                if bytes > TARGET_ANSWER_BYTES && offset > after {
                    body["after"] = json!(offset);
                    break;
                }
                choices.push(entry);
                offset += 1;
            }
            if !choices.is_empty() {
                row["choices"] = Value::Array(choices);
                rows.push(row);
            }
            if body.get("after").is_some() {
                break;
            }
        }
        if after > 0 && rows.is_empty() {
            return Err(invalid("after"));
        }
        body["levels"] = Value::Array(rows);
        Ok(body)
    }
}

fn selected(s: &ModelSelection) -> Value {
    let effort = s.effort.as_str();
    let speed = s.speed.id().unwrap_or("standard");
    optional(json!({"agent":s.agent,"model":s.model, "effort":effort,"speed":speed,
        "selection_id":selection::id(s.agent, &s.model, effort, speed)}))
}
