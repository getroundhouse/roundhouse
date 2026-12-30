use protocol::capability::Control;
use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::PlanContext;
use protocol::capability::settings::Settings;
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{ApprovalId, Seq};
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::handoff::script::heard;
use super::harness::Harness;
use super::script::{item, message, turn};
use crate::codex::claims::plan;
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

fn submission(id: &str, text: &str) -> Value {
    item("thread", id, json!({"type":"plan","id":"proposal","text":text}), true)
}

fn finished(at: usize, id: &str, output: &Value, status: &str) -> Value {
    json!({"on":"turn/start","at":at,"actions":[
        {"result":{"turn":{"id":id}}},turn("thread",id,"inProgress"),
        item("thread",id,json!({"type":"userMessage"}),true),output,turn("thread",id,status)
    ]})
}

async fn start(h: &mut Harness) -> std::sync::Arc<dyn AgentProcess> {
    let agent = h.started().await;
    agent.control(&Control::Change(Settings { mode: Some(plan()), ..Settings::default() })).await.unwrap();
    agent.prompt(Seq::FIRST, &Prompt::new("Plan")).await.unwrap();
    agent
}

async fn approval(h: &mut Harness, expected: &str) -> (ApprovalId, String) {
    loop {
        let AgentOutput::Event { body, .. } = h.next().await else { continue };
        assert!(!matches!(body, EventBody::TurnEnded { .. }), "turn ended before approval: {body:?}");
        if let EventBody::ApprovalRequested { approval_id, request, .. } = body {
            let Asks::Plan { plan, file: Some(file) } = request.asks else { panic!("expected a plan file") };
            assert_eq!(plan, expected);
            assert_eq!(std::fs::read_to_string(h.room.path().join(&file)).unwrap(), expected);
            return (approval_id, file);
        }
    }
}

#[tokio::test]
async fn a_revision_replaces_the_same_chats_plan_before_approval_and_implementation_names_it() {
    let original = "# Plan\n\n1. Build it.\n";
    let revised = "# Plan\n\n1. Build it.\n2. Test it.\n";
    let mut h = Harness::new(&json!([
        finished(1, "first", &submission("first", original), "completed"),
        finished(2, "second", &submission("second", revised), "completed"),
        finished(3, "implementation", &message("thread", "implementation", "Done"), "completed")
    ]));
    let agent = start(&mut h).await;
    assert_eq!(
        heard(&mut h.rx, "during asking, not ready").await,
        ["idle, ready", "begin working, ready", "1 accepted", "during working, not ready", "during asking, not ready"]
    );
    let (id, file) = approval(&mut h, original).await;
    assert_eq!(file, ".context/plans/codex-test.md");
    let revise = Decision::KeepPlanning { words: Some("Include tests".into()) };
    agent.control(&Control::Decide { approval: id, decision: revise }).await.unwrap();
    assert_eq!(
        heard(&mut h.rx, "during asking, not ready").await,
        ["during working, ready", "during working, not ready", "during asking, not ready"]
    );
    let (id, second) = approval(&mut h, revised).await;
    assert_eq!(file, second);
    let approve = Decision::ApprovePlan { context: PlanContext::Kept };
    agent.control(&Control::Decide { approval: id, decision: approve }).await.unwrap();
    let request = h.request("turn/start").await;
    assert_eq!(request["params"]["collaborationMode"]["mode"], "default");
    assert!(request["params"]["input"][0]["text"].as_str().unwrap().contains(&file));
    assert_eq!(
        heard(&mut h.rx, "idle, ready").await,
        ["during working, ready", "turn ended: Success on gpt-6-luna", "idle, ready"]
    );
    agent.stop().await;
}

#[tokio::test]
async fn cancelling_a_held_plan_or_refusing_its_continuation_ends_it_once_and_leaves_codex_ready() {
    for cancel in [true, false] {
        let mut h = Harness::new(&json!([
            finished(1, "plan", &submission("plan", "Build it"), "completed"),
            {"on":"turn/start","at":2,"actions":[{"error":{"code":-32600,"message":"busy"}}]}
        ]));
        let agent = start(&mut h).await;
        let (approval, _) = approval(&mut h, "Build it").await;

        if cancel {
            agent.cancel().await.unwrap();
            assert_eq!(end(&mut h).await, (TurnOutcome::Cancelled, None, vec![]));
        } else {
            let decision = Decision::ApprovePlan { context: PlanContext::Kept };
            assert!(agent.control(&Control::Decide { approval, decision }).await.is_err());
            assert_eq!(end(&mut h).await, (TurnOutcome::Error, None, vec!["busy".into()]));
        }

        assert!(!agent.is_gone());
        agent.stop().await;
        assert_eq!(heard(&mut h.rx, "exited").await, ["idle, ready", "exited"]);
    }
}

async fn end(h: &mut Harness) -> (TurnOutcome, Option<String>, Vec<String>) {
    loop {
        let AgentOutput::Event { body, .. } = h.next().await else { continue };
        assert!(!matches!(body, EventBody::ApprovalRequested { .. }), "unexpected approval: {body:?}");
        if let EventBody::TurnEnded { outcome, result, errors, .. } = body {
            return (outcome, result, errors);
        }
    }
}

#[tokio::test]
async fn an_ordinary_reply_in_plan_mode_stays_a_reply() {
    let text = "I asked which approach to use.";
    let mut h = Harness::new(&json!([finished(1, "a", &message("thread", "a", text), "completed")]));
    let agent = start(&mut h).await;
    assert_eq!(end(&mut h).await, (TurnOutcome::Success, Some(text.into()), vec![]));
    assert!(!h.room.path().join(".context/plans").exists());
    agent.stop().await;
}

#[tokio::test]
async fn an_empty_or_outdated_plan_cannot_open_an_approval() {
    for output in [submission("a", "  "), submission("previous", "Another turn")] {
        let mut h = Harness::new(&json!([finished(1, "a", &output, "completed")]));
        let agent = start(&mut h).await;
        assert_eq!(end(&mut h).await.0, TurnOutcome::Success);
        assert!(!h.room.path().join(".context/plans").exists());
        agent.stop().await;
    }
}

#[tokio::test]
async fn an_interrupted_turn_cannot_replace_an_earlier_plan() {
    let mut h = Harness::new(&json!([finished(1, "a", &submission("a", "Partial"), "interrupted")]));
    let dir = h.room.path().join(".context/plans");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("codex-test.md");
    std::fs::write(&file, "Previous").unwrap();
    let agent = start(&mut h).await;
    assert_eq!(end(&mut h).await.0, TurnOutcome::Cancelled);
    assert_eq!(std::fs::read_to_string(file).unwrap(), "Previous");
    agent.stop().await;
}

#[tokio::test]
async fn a_failed_save_ends_the_turn_without_offering_an_unsaved_plan() {
    let mut h = Harness::new(&json!([finished(1, "a", &submission("a", "Changes"), "completed")]));
    std::fs::create_dir(h.room.path().join(".context")).unwrap();
    std::fs::write(h.room.path().join(".context/plans"), "Keep this").unwrap();
    let agent = start(&mut h).await;
    let (outcome, _, errors) = end(&mut h).await;
    assert_eq!(outcome, TurnOutcome::Error);
    assert!(errors[0].contains(".context") && errors[0].contains("plans"), "{errors:?}");
    assert!(!agent.is_gone());
    assert_eq!(std::fs::read_to_string(h.room.path().join(".context/plans")).unwrap(), "Keep this");
    agent.stop().await;
}
