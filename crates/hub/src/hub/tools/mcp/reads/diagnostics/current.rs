use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use diagnostics::History;
use protocol::event::diagnostic::LoginSource;
use protocol::model::{AccountSource, AgentSignIn, RunId, Session, Workspace, WorkspaceId};
use serde_json::{Value, json};

use super::super::calls::problem;
use super::super::input::{Input, invalid};
use super::super::pages;
use super::super::values::time;
use super::{Chat, Connection, Detail, Section, Selection, Snapshot, Worker};
use crate::hub::tools::mcp::Caller;
use crate::session::LiveSession;
use crate::store::metrics::{Latest, Target};
use crate::worker_link::WorkerLink;

pub(in crate::hub::tools::mcp::reads) async fn current(caller: &Caller<'_>, input: &Input<'_>) -> Result<Value, Value> {
    let hub = caller.hub;
    let selection = selection(input)?;
    let cursor = input.field::<Value>("cursor")?;
    let (session, id) = target(caller, input).await?;
    if let Some(keys) = &selection.sections
        && (keys.is_empty() || selection.requested(session.is_none()).count() != keys.len())
    {
        return Err(invalid("sections"));
    }
    let workspace = hub.target_workspace(&id).await.map_err(|e| problem("workspace", &e))?;
    let evidence = history(caller, session.as_ref(), &selection).await?;
    let now = hub.running_worker(&id);
    let live = session.as_ref().and_then(|s| hub.sessions.lock().live.get(&s.id).cloned());
    let state = live.as_ref().and_then(|s| s.said_of_its_servers(hub, now.as_ref()?));
    let process = match (&live, &now, &state) {
        (Some(s), Some(link), Some((run, _)))
            if cursor.is_none() && selection.requested(false).any(|k| k == Section::Run) =>
        {
            latest(caller, &workspace, s, link, *run).await
        }
        _ => None,
    };
    let run = state.as_ref().map(|(r, _)| *r).or_else(|| {
        if now.is_some() {
            return None;
        }
        session.as_ref()?.agent_capabilities.as_ref().map(|claims| claims.run)
    });
    let chat = session.as_ref().map(|s| Chat {
        session: s,
        history: &evidence,
        process,
        run,
        selected_login: selected(hub, s),
        servers: state.as_ref().and_then(|(_, servers)| servers.as_deref()),
    });
    let worker = worker_status(caller, &id, now.as_deref());
    let snapshot = Snapshot { build: hub.build(), workspace: &workspace, worker, chat, read_at_ms: hub.now_ms() };
    servers(super::snapshot::snapshot(&snapshot, &selection, time), cursor, &selection, run)
}

async fn latest(
    caller: &Caller<'_>,
    workspace: &Workspace,
    session: &LiveSession,
    link: &WorkerLink,
    run: RunId,
) -> Option<Latest> {
    let hub = caller.hub;
    let target = Target {
        worker: link.metric_source()?,
        instance: workspace.instance_id.clone(),
        workspace: workspace.id.clone(),
        run,
    };
    let point = hub.metrics.latest(target).await?;
    // A replacement can start while the database is reading.
    (hub.running_worker(&workspace.id)?.id == link.id && session.runs_on(link.id, run)).then_some(point)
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

async fn history(caller: &Caller<'_>, session: Option<&Session>, selection: &Selection) -> Result<History, Value> {
    let Some(s) = session else { return Ok(History::default()) };
    if !selection.reads_history() {
        return Ok(History::default());
    }
    let (id, end) = (s.id.clone(), s.last_seq);
    caller.hub.blocking(move |store| store.diagnostics(&id, end, None)).await.map_err(|e| problem("chat", &e))
}

async fn target(caller: &Caller<'_>, input: &Input<'_>) -> Result<(Option<Session>, WorkspaceId), Value> {
    let hub = caller.hub;
    Ok(match input.workspace_link("workspace")? {
        Some(_) if input.chat_link()?.is_some() => return Err(invalid("workspace")),
        Some(id) => (None, id),
        None => {
            let session = hub.target_chat(input.chat(&caller.session.id)?).await.map_err(|e| problem("chat", &e))?;
            let id = session.workspace_id.clone();
            (Some(session), id)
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
        protocol: now.and_then(WorkerLink::version),
    }
}

fn selected(hub: &crate::hub::Hub, session: &Session) -> Option<LoginSource> {
    match session.account_source {
        Some(AccountSource::Ambient) => Some(LoginSource::Machine),
        Some(AccountSource::Hub) => {
            let description = hub.agent(session.agent).ok()?;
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
        let selection = Selection { sections: Some(vec![Section::Tools]), detail: Detail::Full };
        let list = (1..=800).map(|i| json!({"server":i,"state":"connected","tools":3})).collect::<Vec<_>>();
        let mut body = json!({"workspace_link":"roundhouse://workspace/w","chat":"roundhouse://chat/c","through_seq":3,
            "read_at":"1970-01-01T00:00:00.000Z","tools":{"state":"current","servers":list}});
        let mut page = servers(body.clone(), None, &selection, run).unwrap();
        let link = page["cursor"].clone();
        assert!(link.is_object());
        let mut seen = Vec::new();
        loop {
            assert!(page.to_string().len() <= TARGET_ANSWER_BYTES);
            seen.extend_from_slice(page["tools"]["servers"].as_array().unwrap());
            let Some(next) = page.get("cursor") else { break };
            body["through_seq"] = json!(3 + seen.len());
            page = servers(body.clone(), Some(next.clone()), &selection, run).unwrap();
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
