use diagnostics::export::{coverage, event};
use protocol::capability::setup::ServerState;
use protocol::event::diagnostic::LoginSource;
use protocol::link::Link;
use serde_json::{Value, json};

use super::{Chat, Connection, Detail, Section, Selection, Snapshot};

pub(super) fn snapshot(snapshot: &Snapshot<'_>, selection: &Selection, time: impl Fn(i64) -> String) -> Value {
    let mut answer = json!({
        "workspace_link":Link::Workspace(snapshot.workspace.id.clone()).to_string(),
        "read_at":time(snapshot.read_at_ms),
    });
    if let Some(chat) = &snapshot.chat {
        answer["chat"] = json!(Link::Chat(chat.record.id.clone()).to_string());
        answer["through_seq"] = json!(chat.record.last_seq);
    }
    for requested in selection.requested(snapshot.chat.is_none()) {
        answer[requested.key()] = section(snapshot, requested, selection.detail, &time);
    }
    omit_missing(&mut answer);
    answer
}

fn section(snapshot: &Snapshot<'_>, section: Section, detail: Detail, time: &impl Fn(i64) -> String) -> Value {
    let reading = |point| process(point, snapshot.read_at_ms, time);
    match section {
        Section::Hub => json!({
            "state":"current","release":snapshot.build.version(),"build":snapshot.build.number(),
            "process":reading(snapshot.processes.hub.as_ref()),
        }),
        Section::Workspace => json!({
            "state":"current","local":snapshot.workspace.provider.is_local(),"lifecycle":snapshot.workspace.status,
            "setup":snapshot.workspace.setup,
        }),
        Section::Worker => json!({
            "state":"current","connection":connection(snapshot.worker.connection),"build_matches":snapshot.worker.build_matches,
            "protocol":snapshot.worker.protocol,"process":reading(snapshot.processes.worker.as_ref()),
        }),
        Section::Resources => not_reported(),
        Section::Run => for_chat(snapshot, |chat| run(chat, &reading(snapshot.processes.agent.as_ref()), time)),
        Section::Delivery => for_chat(snapshot, |chat| delivery(chat, time)),
        Section::Titles => for_chat(snapshot, |chat| {
            let title = chat.history.chat_title();
            let workspace = chat.history.workspace_title();
            if title.is_none() && workspace.is_none() {
                return not_reported();
            }
            json!({
                "state":"recorded",
                "chat":title.map(|entry|event(entry, time)),
                "workspace":workspace.map(|entry|event(entry, time)),
            })
        }),
        Section::Model => for_chat(snapshot, |chat| model(chat, time)),
        Section::Login => for_chat(snapshot, |chat| login(chat, snapshot.read_at_ms, time)),
        Section::Tools => for_chat(snapshot, |chat| tools(chat, detail)),
        Section::Failure => for_chat(snapshot, |chat| failure(chat, time)),
    }
}

fn for_chat(snapshot: &Snapshot<'_>, read: impl FnOnce(&Chat<'_>) -> Value) -> Value {
    snapshot.chat.as_ref().map_or_else(not_reported, read)
}

fn connection(value: Connection) -> &'static str {
    match value {
        Connection::Connected => "connected",
        Connection::Reconnecting => "reconnecting",
        Connection::Disconnected => "disconnected",
    }
}

fn not_reported() -> Value {
    json!({"state":"unknown","reason":"not_reported"})
}

fn omit_missing(value: &mut Value) {
    if let Some(map) = value.as_object_mut() {
        map.retain(|_, v| !v.is_null());
        for child in map.values_mut() {
            omit_missing(child);
        }
    }
}

fn run(chat: &Chat<'_>, process: &Value, time: &impl Fn(i64) -> String) -> Value {
    let started = chat.started();
    json!({
        "state":"current","agent":chat.record.activity.agent,"id":chat.run.map(|run| format!("r{run}")),
        "turn":chat.record.activity.phase,"turn_started_at":chat.record.activity.started.map(time),
        "process":process,"start_seq":started.map(|e|e.seq),"started_at":started.map(|e|time(e.at_ms)),
        "previous":chat.history.exited().map(|e|event(e, time)),
    })
}

fn process(point: Option<&hub_telemetry::Latest>, now: i64, time: &impl Fn(i64) -> String) -> Value {
    // Allow three one-second collections. Queue time is monotonic even if
    // the clocks disagree, so old buffered data can never look current.
    const FRESH_MS: i64 = 3_000;
    let Some(point) = point else { return not_reported() };
    let elapsed = now.saturating_sub(point.received_ms);
    let age = point.age_ms.saturating_add(elapsed);
    let state = if elapsed < 0 {
        "uncertain"
    } else if age > FRESH_MS {
        "stale"
    } else if !(0..=FRESH_MS).contains(&now.saturating_sub(point.observed_ms)) {
        "uncertain"
    } else {
        "current"
    };
    let dropped = point.dropped.map(|loss| {
        json!({
            "expired":loss.expired, "evicted":loss.evicted, "rejected":loss.rejected, "bytes":loss.bytes,
            "oldest_age_at_send_ms":loss.oldest_age_ms, "newest_age_at_send_ms":loss.newest_age_ms,
        })
    });
    json!({
        "state":state, "pid":point.pid, "cli":point.cli, "resident_bytes":point.resident_bytes,
        "cpu_percent":point.cpu_percent, "cpu_user_seconds":point.cpu_user_seconds,
        "cpu_system_seconds":point.cpu_system_seconds,
        "observed_at":time(point.observed_ms), "received_at":time(point.received_ms),
        "queued_ms":point.age_ms, "missed_batches":point.missed_batches, "dropped":dropped,
    })
}

fn delivery(chat: &Chat<'_>, time: &impl Fn(i64) -> String) -> Value {
    json!({
        "state":"current","queued":chat.record.activity.queued,"queue_held":chat.record.activity.held(),
        "approvals":chat.record.activity.approvals.len(),"background":chat.record.activity.background().len(),
        "last":chat.history.delivery().map(|e|event(e, time)),
    })
}

fn model(chat: &Chat<'_>, time: &impl Fn(i64) -> String) -> Value {
    let requested = chat.model();
    let effort = chat.effort();
    let last = chat.last_turn();
    json!({
        "state":"current","requested":requested,"effort":effort,"mode":chat.record.mode,
        "last_turn":last.map(|e|event(e, time)),
    })
}

fn login(chat: &Chat<'_>, now: i64, time: &impl Fn(i64) -> String) -> Value {
    let Some(run) = chat.run else {
        return chat.selected_login.map_or_else(
            || json!({"state":"unknown","reason":"no_active_run"}),
            |source| json!({"state":"current","selected_source":source.key()}),
        );
    };
    let Some(login) = chat.history.login(run).filter(|login| login.as_of_ms.is_some()) else {
        return json!({"state":"unknown","reason":"not_reported","selected_source":chat.selected_login.map(LoginSource::key)});
    };
    let supply = login.last_supplied.map(|access| {
        json!({
            "seq":access.seq,"supply":access.supply,"expires_at":access.expires_at_ms.map(time),
            "remaining_ms":access.expires_at_ms.and_then(|at|at.checked_sub(now)),
        })
    });
    json!({
        "state":"as_of","as_of":login.as_of_ms.map(time),"run":format!("r{run}"),
        "source":login.launch.map(|l|l.source.key()),"selected_source":chat.selected_login.map(LoginSource::key),
        "refresh_interval_ms":login.launch.and_then(|l|l.refresh_interval_ms),"last_supplied":supply,
        "helper":{"calls":login.helper_calls(),"seq":login.last_helper,"last_sent_supply":login.last_sent.map(|s|s.supply),
                  "last_sent_expires_at":login.last_sent.and_then(|s|s.expires_at_ms).map(time)},
        "replacement_requests":login.replacement_requests(),"pending":login.pending(),"coverage":coverage(login.coverage, time),
    })
}

fn tools(chat: &Chat<'_>, detail: Detail) -> Value {
    if chat.run.is_none() {
        return json!({"state":"not_applicable","reason":"no_active_run"});
    }
    let Some(servers) = chat.servers else { return not_reported() };
    let count = |state| servers.iter().filter(|s| s.state == state).count();
    let mut tools = json!({
        "state":"current","total":servers.len(),"connected":count(ServerState::Connected),
        "failed":count(ServerState::Failed),"needs_sign_in":count(ServerState::NeedsSignIn),
        "waiting_to_reload":servers.iter().filter(|s|s.connects_again.is_some()).count(),
    });
    if detail == Detail::Full {
        tools["servers"] = Value::Array(
            servers
                .iter()
                .enumerate()
                .map(|(i, server)| {
                    let mut item = json!({"server":i+1,"state":server.state,"built_in":server.built_in,
                "tools":server.tools,"connects_again":server.connects_again});
                    omit_missing(&mut item);
                    item
                })
                .collect(),
        );
    }
    tools
}

fn failure(chat: &Chat<'_>, time: &impl Fn(i64) -> String) -> Value {
    let Some(failure) = chat.history.failure() else { return json!({"state":"current","last":"none_recorded"}) };
    let mut result = event(&failure.entry, time);
    result["state"] = json!("as_of");
    result["as_of"] = result["at"].take();
    result["previous_failure_seq"] = json!(failure.previous_failure_seq);
    result["next_success_seq"] = json!(failure.next_success_seq);
    result
}

#[cfg(test)]
mod tests {
    use hub_telemetry::Latest;

    use super::*;

    #[test]
    fn a_recent_receipt_alone_cannot_make_a_reading_current() {
        let mut sample = Latest {
            observed_ms: 10_000,
            received_ms: 10_500,
            age_ms: 500,
            missed_batches: 3,
            dropped: None,
            pid: 42,
            cli: Some(1),
            resident_bytes: Some(8_000),
            cpu_percent: Some(125.5),
            cpu_user_seconds: Some(1.25),
            cpu_system_seconds: Some(0.0),
        };
        let read = |point: Option<&Latest>, now| {
            let mut result = process(point, now, &|ms| ms.to_string());
            omit_missing(&mut result);
            result
        };
        assert_eq!(read(None, 10_500), json!({"state":"unknown","reason":"not_reported"}));
        let current = read(Some(&sample), 13_000);
        assert_eq!(current["state"], "current");
        assert_eq!(current["observed_at"], "10000");
        assert_eq!(current["received_at"], "10500");
        assert_eq!(current["missed_batches"], 3);
        assert_eq!(current["resident_bytes"], 8_000);
        assert_eq!(current["cpu_percent"], json!(125.5));
        assert_eq!(current["cpu_user_seconds"], json!(1.25));
        assert_eq!(current["cpu_system_seconds"], json!(0.0));
        sample.cli = None;
        sample.resident_bytes = None;
        sample.cpu_percent = None;
        let partial = read(Some(&sample), 13_000);
        assert!(partial.get("cli").is_none());
        assert!(partial.get("resident_bytes").is_none());
        assert!(partial.get("cpu_percent").is_none());
        assert_eq!(partial["cpu_user_seconds"], json!(1.25));
        assert_eq!(read(Some(&sample), 13_001)["state"], "stale");
        assert_eq!(read(Some(&sample), 10_499)["state"], "uncertain");
        sample.observed_ms = 20_000;
        assert_eq!(read(Some(&sample), 10_500)["state"], "uncertain");
        sample.age_ms = 9_000;
        assert_eq!(read(Some(&sample), 10_500)["state"], "stale");
    }
}
