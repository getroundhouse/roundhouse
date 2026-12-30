use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use diagnostics::History;
use hub_telemetry::Target;
use protocol::event::diagnostic::LoginSource;
use protocol::model::{AccountSource, AgentSignIn, ChatId, RunId, Workspace, WorkspaceId};
use protocol::worker::WORKER_PROTOCOL_VERSION;
use serde_json::{Value, json};

use super::super::calls::problem;
use super::super::input::{Input, invalid};
use super::super::pages;
use super::super::values::time;
use super::summary::Processes;
use super::{Chat, Connection, Detail, Section, Selection, Snapshot, Worker};
use crate::hub::tools::mcp::Caller;
use crate::hub::{ChatKey, ChatToolServers, Hub};
use crate::store::DiagnosticChat;
use crate::worker_link::WorkerLink;

pub(in crate::hub::tools::mcp::reads) async fn current(caller: &Caller<'_>, input: &Input<'_>) -> Result<Value, Value> {
    let hub = caller.hub;
    let selection = selection(input)?;
    let cursor = input.field::<Value>("cursor")?;
    let (chat, id) = target(caller, input).await?;
    if let Some(keys) = &selection.sections
        && (keys.is_empty() || selection.requested(chat.is_none()).count() != keys.len())
    {
        return Err(invalid("sections"));
    }
    let workspace = hub.target_workspace(&id).await.map_err(|e| problem("workspace", &e))?;
    let evidence =
        if cursor.is_none() { history(caller, chat.as_ref(), &selection).await? } else { History::default() };
    let now = hub.running_worker(&id);
    let connected = chat.as_ref().filter(|s| {
        let chat = hub.schedulers.observe_work(&s.id);
        now.is_some() && chat.is_some_and(|chat| chat.borrow().fresh)
    });
    let active = connected.and_then(running);
    let reported = if let Some((s, run)) = chat.as_ref().zip(active) {
        let of = ChatKey { workspace_id: s.workspace_id.clone(), chat_id: s.id.clone() };
        let servers = hub.observation_value::<ChatToolServers>(&of);
        // They're forgotten as another run starts, so they're this run's if it's still the chat's after.
        if still_runs(hub, &s.id, run).await { servers } else { None }
    } else {
        None
    };
    let processes = if cursor.is_none() {
        let agent = chat.as_ref().map(|s| &s.id).zip(active);
        latest(hub, &workspace, now.as_deref(), agent, &selection).await
    } else {
        Processes::default()
    };
    let run = active.or_else(|| {
        if now.is_some() {
            return None;
        }
        running(chat.as_ref()?)
    });
    let chat = chat.as_ref().map(|s| Chat {
        record: s,
        history: &evidence,
        run,
        selected_login: selected(hub, s),
        servers: reported.as_deref(),
    });
    let worker = worker_status(caller, &id, now.as_deref());
    let snapshot =
        Snapshot { build: hub.build(), workspace: &workspace, worker, chat, processes, read_at_ms: hub.now_ms() };
    servers(super::snapshot::snapshot(&snapshot, &selection, time), cursor, &selection, run)
}

async fn latest(
    hub: &Hub,
    workspace: &Workspace,
    link: Option<&WorkerLink>,
    agent: Option<(&ChatId, RunId)>,
    selection: &Selection,
) -> Processes {
    let requested = |section| selection.requested(false).any(|s| s == section);
    let from_worker = async |run| {
        let target = Target {
            worker: link?.key().to_owned(),
            instance: workspace.instance_id.clone(),
            workspace: workspace.id.clone(),
            run,
        };
        hub.telemetry.latest(target).await
    };
    let (hub_process, worker, agent_process) = tokio::join!(
        async { if requested(Section::Hub) { hub.telemetry.latest_hub().await } else { None } },
        async { if requested(Section::Worker) { from_worker(None).await } else { None } },
        async { if requested(Section::Run) { from_worker(Some(agent?.1)).await } else { None } },
    );
    // A replacement can start while the database is reading.
    let mut processes = Processes { hub: hub_process, ..Processes::default() };
    if let Some(link) = link
        && (worker.is_some() || agent_process.is_some())
        && hub.running_worker(&workspace.id).is_some_and(|now| now.id() == link.id())
    {
        processes.worker = worker;
        if let Some((chat, run)) = agent
            && still_runs(hub, chat, run).await
        {
            processes.agent = agent_process;
        }
    }
    processes
}

fn running(chat: &DiagnosticChat) -> Option<RunId> {
    chat.activity.execution.as_ref()?.run.as_ref().filter(|run| run.capabilities.is_some()).map(|run| run.id)
}

async fn still_runs(hub: &Hub, chat: &ChatId, run: RunId) -> bool {
    let id = chat.clone();
    hub.blocking(move |store| store.recorded_execution(&id))
        .await
        .is_ok_and(|now| now.and_then(|e| e.run).is_some_and(|r| r.id == run && r.capabilities.is_some()))
}

fn selection(input: &Input<'_>) -> Result<Selection, Value> {
    let sections = input
        .field::<Vec<&str>>("sections")?
        .map(|keys| {
            keys.into_iter()
                .map(|key| Section::ALL.iter().copied().find(|s| s.key() == key).ok_or_else(|| invalid("sections")))
                .collect::<Result<_, _>>()
        })
        .transpose()?;
    let detail = match input.field::<&str>("detail")? {
        None | Some("summary") => Detail::Summary,
        Some("full") => Detail::Full,
        Some(_) => return Err(invalid("detail")),
    };
    Ok(Selection { sections, detail })
}

async fn history(caller: &Caller<'_>, chat: Option<&DiagnosticChat>, selection: &Selection) -> Result<History, Value> {
    let Some(s) = chat else { return Ok(History::default()) };
    if !selection.reads_history() {
        return Ok(History::default());
    }
    let (id, end) = (s.id.clone(), s.last_seq);
    caller.hub.blocking(move |store| store.diagnostics(&id, end, None)).await.map_err(|e| problem("chat", &e))
}

async fn target(caller: &Caller<'_>, input: &Input<'_>) -> Result<(Option<DiagnosticChat>, WorkspaceId), Value> {
    let hub = caller.hub;
    Ok(match input.workspace_link("workspace")? {
        Some(_) if input.chat_link()?.is_some() => return Err(invalid("workspace")),
        Some(id) => (None, id),
        None => {
            let id = input.chat(&caller.chat.chat_id)?;
            let chat = hub.blocking(move |store| store.diagnostic_chat(id)).await.map_err(|e| problem("chat", &e))?;
            let id = chat.workspace_id.clone();
            (Some(chat), id)
        }
    })
}

fn worker_status(caller: &Caller<'_>, id: &WorkspaceId, now: Option<&WorkerLink>) -> Worker {
    let hub = caller.hub;
    Worker {
        connection: if now.is_some() {
            Connection::Connected
        } else if hub.disconnected.contains(id) {
            Connection::Reconnecting
        } else {
            Connection::Disconnected
        },
        build_matches: now.and_then(WorkerLink::said_build).map(|b| b == hub.build().version()),
        protocol: now.map(|_| WORKER_PROTOCOL_VERSION),
    }
}

fn selected(hub: &Hub, chat: &DiagnosticChat) -> Option<LoginSource> {
    match chat.account_source {
        Some(AccountSource::Ambient) => Some(LoginSource::Machine),
        Some(AccountSource::Hub) => {
            let description = hub.agent(chat.activity.agent).ok()?;
            match description.sign_in {
                Some(AgentSignIn::ChatGpt) => Some(LoginSource::HubChatgpt),
                None if description.login.is_some() => Some(LoginSource::HubToken),
                Some(AgentSignIn::Unknown) | None => None,
            }
        }
        Some(AccountSource::Unknown) | None => None,
    }
}

fn servers(mut body: Value, cursor: Option<Value>, selection: &Selection, run: Option<RunId>) -> Result<Value, Value> {
    let changed = || json!({"code":"snapshot_changed","message":"Read again without cursor."});
    if !body["tools"]["servers"].is_array() {
        return cursor.map_or(Ok(body), |_| Err(changed()));
    }
    let Value::Array(servers) = body["tools"]["servers"].take() else { return Err(changed()) };
    let mut hash = DefaultHasher::new();
    // Reading the next page can itself add a tool call to the transcript.
    (&body["chat"], run, &servers, format!("{selection:?}")).hash(&mut hash);
    let reading = hash.finish().to_string();
    let start = if let Some(cursor) = cursor {
        if cursor["reading"] != reading {
            return Err(changed());
        }
        cursor["start"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|i| *i > 0 && *i < servers.len())
            .ok_or_else(|| invalid("cursor"))?
    } else {
        0
    };
    if start > 0 {
        body = json!({"chat":body["chat"],"workspace_link":body["workspace_link"],"through_seq":body["through_seq"],"read_at":body["read_at"],"tools":body["tools"]});
    }
    let total = servers.len();
    let groups = servers.into_iter().enumerate().skip(start).map(|(i, s)| {
        let next = (i + 1 < total).then(|| json!({"cursor":{"reading":reading,"start":i+1}}));
        ([s], next)
    });
    Ok(pages::page(body, |v| &mut v["tools"]["servers"], groups))
}

#[cfg(test)]
mod tests {
    use protocol::worker::reads::TARGET_ANSWER_BYTES;

    use super::*;

    #[test]
    fn continuation_pages_have_every_server_once_and_reject_a_changed_reading() {
        let run = Some(RunId::new(2));
        let selection = Selection { sections: None, detail: Detail::Full };
        let list = (1..=800).map(|i| json!({"server":i,"state":"connected","tools":3})).collect::<Vec<_>>();
        let mut body = json!({"workspace_link":"roundhouse://workspace/w","chat":"roundhouse://chat/c","through_seq":3,
            "read_at":"1970-01-01T00:00:00.000Z","tools":{"state":"current","servers":list},
            "hub":{"process":{"cpu_percent":2.5}},"worker":{"process":{"resident_bytes":42}},
            "run":{"process":{"cpu_percent":0.0}}});
        let mut page = servers(body.clone(), None, &selection, run).unwrap();
        assert_eq!(page["hub"]["process"]["cpu_percent"], json!(2.5));
        let link = page["cursor"].clone();
        assert!(link.is_object());
        let mut seen = Vec::new();
        loop {
            assert!(page.to_string().len() <= TARGET_ANSWER_BYTES);
            seen.extend_from_slice(page["tools"]["servers"].as_array().unwrap());
            let Some(next) = page.get("cursor") else { break };
            body["through_seq"] = json!(3 + seen.len());
            body["hub"]["process"]["cpu_percent"] = json!(0.0);
            body["worker"]["process"]["resident_bytes"] = json!(seen.len());
            body["run"]["process"] = json!({"state":"unknown"});
            page = servers(body.clone(), Some(next.clone()), &selection, run).unwrap();
            assert!(["hub", "worker", "run"].iter().all(|section| page.get(*section).is_none()));
        }
        assert_eq!(seen, list);
        let rejected = |body, selection: &Selection, run| {
            assert_eq!(servers(body, Some(link.clone()), selection, run).unwrap_err()["code"], "snapshot_changed");
        };
        rejected(body.clone(), &selection, Some(RunId::new(3)));
        rejected(body.clone(), &Selection::default(), run);
        let mut other = body.clone();
        other["chat"] = json!("roundhouse://chat/other");
        rejected(other, &selection, run);
        body["tools"]["servers"][0]["state"] = json!("failed");
        rejected(body, &selection, run);
    }
}
