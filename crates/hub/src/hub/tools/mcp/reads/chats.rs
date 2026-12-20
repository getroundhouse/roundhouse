use protocol::capability::approvals::Access;
use protocol::link::Link;
use protocol::worker::reads::{
    ApprovalRead, ChatRead, ChatStanding, ChatSummary, FailureKind, FailureRead, FollowRead, FollowTarget,
    MOST_FAILURE_CHARS, ProposalAt, QueuedRead, TARGET_ANSWER_BYTES,
};
use serde_json::{Value, json};

use super::values::{cap, optional, sender, shorten, size, starter, time};
use crate::hub::tools::mcp::proposals;

fn at(p: &ProposalAt) -> Value {
    json!({"proposal":Link::Proposal(p.proposal.clone()).to_string(),"revision":p.revision})
}

pub(super) fn summary(s: &ChatSummary) -> Value {
    let mut body = standing(&s.standing);
    if !s.waits.is_empty() {
        body["waiting_on"] = json!(s.waits);
    }
    if !s.pending.is_empty() {
        body["pending_proposals"] = Value::Array(s.pending.iter().map(at).collect());
    }
    body
}

fn standing(s: &ChatStanding) -> Value {
    let mut result = optional(json!({"chat":Link::Session(s.chat.clone()).to_string(),"title":s.title,
            "agent":s.agent.as_str(),"status":s.status,"closed_at":s.closed_at_ms.map(time),
            "queue_held":s.queue_held.then_some(true),"last_turn":s.cancelled.then_some("cancelled"),
    }));
    if !s.background.is_empty() {
        result["background"] = protocol::worker::reads::counts(&s.background);
    }
    if s.resumes_on_tasks_end {
        result["resumes_on"] = json!("tasks_end");
    }
    result
}

pub(super) fn chat(c: &ChatRead, can_answer: bool) -> Value {
    let mut body = standing(&c.standing);
    body["workspace"] = json!(Link::Workspace(c.workspace.clone()).to_string());
    body["started_by"] = json!(starter(&c.started_by));
    if let Some(f) = &c.failure {
        body["failure"] = failure(f);
    }
    if !c.waiting.is_empty() {
        body["waiting_on"] = Value::Array(c.waiting.iter().map(|a| approval(a, can_answer)).collect());
    }
    if !c.proposals.is_empty() {
        body["pending_proposals"] = Value::Array(c.proposals.iter().map(proposals::pending).collect());
    }
    if !c.queued.is_empty() {
        body["queued"] = Value::Array(c.queued.iter().map(queued).collect());
    }
    if !c.follows.is_empty() {
        body["follows"] = Value::Array(c.follows.iter().map(follow).collect());
    }
    fit(&mut body);
    body
}

fn fit(body: &mut Value) {
    if size(body) <= TARGET_ANSWER_BYTES {
        return;
    }
    if let Some(queued) = body.get_mut("queued").and_then(Value::as_array_mut) {
        for q in queued {
            cap(q, "text", 2000);
        }
    }
    let mut bytes = size(body);
    if let Some(proposals) = body.get_mut("pending_proposals").and_then(Value::as_array_mut) {
        let mut largest: Vec<_> = proposals.iter_mut().map(|p| (size(p), p)).collect();
        largest.sort_by_key(|(len, _)| std::cmp::Reverse(*len));
        for (len, p) in largest {
            if bytes <= TARGET_ANSWER_BYTES {
                return;
            }
            *p = json!({"proposal":p["proposal"],"revision":p["revision"],"title":p["title"],"details_omitted":true});
            bytes = bytes - len + size(p);
        }
    }
    if let Some(waits) = body.get_mut("waiting_on").and_then(Value::as_array_mut) {
        for a in waits {
            if bytes <= TARGET_ANSWER_BYTES {
                return;
            }
            if let Some(text) = a.get("plan") {
                let old = size(a);
                let budget = TARGET_ANSWER_BYTES.saturating_sub(bytes - size(text) + 2);
                shorten(a, "plan", budget, false);
                bytes = bytes - old + size(a);
            }
        }
    }
}

fn queued(q: &QueuedRead) -> Value {
    if let Some(mut event) = protocol::worker::reads::follow_prompt(&q.from) {
        event["queued_prompt_id"] = json!(q.id);
        return event;
    }
    let mut item = json!({"queued_prompt_id":q.id,"from":sender(&q.from)});
    if let protocol::prompt::PromptFrom::QuestionReply { question_id, .. } = &q.from {
        item["question_id"] = json!(question_id);
    }
    if q.compaction {
        item["kind"] = json!("compaction");
    } else {
        item["text"] = json!(q.text);
        if !q.files.is_empty() {
            item["files"] = json!(q.files);
        }
    }
    item
}

fn follow(f: &FollowRead) -> Value {
    let mut item = match &f.target {
        FollowTarget::PullRequests { numbers, until, deadline_ms } => optional(
            json!({"kind":"pull_requests","pull_requests":numbers,"until":until,"deadline":deadline_ms.map(time)}),
        ),
        FollowTarget::Start { workspace } => {
            json!({"kind":"start","workspace":Link::Workspace(workspace.clone()).to_string()})
        }
        FollowTarget::Chat { session } => json!({"kind":"chat","chat":Link::Session(session.clone()).to_string()}),
        FollowTarget::Unknown => json!({"kind":"unknown"}),
    };
    item["follow_id"] = json!(f.follow);
    item
}

fn failure(f: &FailureRead) -> Value {
    let mut item = optional(json!({"kind":f.kind,"message":f.message,"exit_code":f.exit_code,"signal":f.signal,
        "resumes_on":f.interrupted.then_some("next_prompt"),"prompt_dropped":(f.kind==FailureKind::NoAccount).then_some(true)}));
    cap(&mut item, "message", MOST_FAILURE_CHARS);
    item
}

fn approval(a: &ApprovalRead, can_answer: bool) -> Value {
    match a {
        ApprovalRead::ChatQuestions { id, questions } => {
            json!({"kind":"questions","question_id":id,"questions":questions, "can_answer":can_answer})
        }
        ApprovalRead::Questions { id, questions } => {
            json!({"kind":"questions","question_id":id,"questions":questions})
        }
        ApprovalRead::Access { access } => {
            let mut read = Vec::new();
            let mut write = Vec::new();
            for item in access {
                match item {
                    Access::Read { path } => read.push(path),
                    Access::Write { path } => write.push(path),
                    Access::Network | Access::Unknown => {}
                }
            }
            optional(json!({"kind":"access","requires_person":true,"read":read,"write":write,
                "network":access.contains(&Access::Network).then_some(true),"unknown":access.contains(&Access::Unknown).then_some(true)}))
        }
        ApprovalRead::Plan { .. }
        | ApprovalRead::Call { .. }
        | ApprovalRead::Network { .. }
        | ApprovalRead::Server { .. } => {
            let mut entry = optional(json!(a));
            entry["requires_person"] = json!(true);
            entry
        }
        ApprovalRead::Unknown => json!({"kind":"unknown"}),
    }
}
