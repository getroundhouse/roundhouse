//! Requests for approval, what they ask and what was decided. The log holds them for good, and clients of any version
//! send decisions, so each form is spelled out.

#![cfg(test)]

use protocol::capability::approvals::{AfterDenial, Asks, Covers, Decision, Kept, Remember, Request, Rule, RuleEffect};
use protocol::capability::asking::{Choose, PlanContext, Question, QuestionAnswer, QuestionOption, TypedAnswer};
use protocol::capability::calls::{Call, CallKind};
use protocol::event::{About, ChatEvent, EventBody};
use protocol::fixtures::typed_command;
use serde_json::{Value, json};

fn kept(body: Value) -> EventBody {
    let mut stored = json!({"session_id":"s","seq":1,"ts_ms":1,"place":1});
    stored["body"] = body;
    let event: ChatEvent = serde_json::from_value(stored.clone()).unwrap();
    assert_eq!(serde_json::to_value(&event).unwrap(), stored, "and it's written the way it's read");
    event.body
}

fn request(body: Value) -> (Request, Option<String>, Option<String>) {
    let EventBody::ApprovalRequested { request, about, asked_by, .. } = kept(body) else { panic!("a request") };
    (*request, about.tool_use_id().map(ToString::to_string), asked_by.map(|id| id.to_string()))
}

#[test]
fn a_request_to_make_a_call_keeps_its_form() {
    let body = json!({"type":"approval_requested","approval_id":"a",
        "request":{"asks":{"asks":"call","call":{"kind":"command","command":"rm -rf out","runs":"waits"}},
            "suggested":[{"covers":"calls","call":"command","matching":"rm:*","effect":"allow","kept":"worktree",
                "described":"Allow rm"}],
            "always":true,"why":"It can't be checked"},
        "tool_use_id":"toolu_2","asked_by":"toolu_1"});

    let (request, call, asked_by) = request(body);
    let rule = Rule {
        covers: Covers::Calls { call: CallKind::Command },
        matching: "rm:*".into(),
        effect: RuleEffect::Allow,
        kept: Kept::Worktree,
        described: Some("Allow rm".into()),
    };
    let asks = Asks::Call { call: Call::Command(typed_command("rm -rf out")) };
    let why = Some("It can't be checked".into());
    assert_eq!(request, Request { asks, suggested: vec![rule], always: true, why });
    assert_eq!((call.as_deref(), asked_by.as_deref()), (Some("toolu_2"), Some("toolu_1")));
}

#[test]
fn a_request_to_run_a_command_on_a_computer_names_the_command() {
    let body = json!({"type":"approval_requested","approval_id":"a","command_id":"c1",
        "request":{"asks":{"asks":"computer","request":{"hub":"Studio","asked":{"computer":"run",
            "on":{"id":"mini","name":"Mac mini"},"command":"make","cwd":"/Users/ada"}}}}});

    let EventBody::ApprovalRequested { about, .. } = kept(body) else { panic!("a request") };
    assert_eq!(about, About::Command("c1".into()));
}

#[test]
fn a_request_asking_questions_keeps_their_form() {
    let body = json!({"type":"approval_requested","approval_id":"a",
        "request":{"asks":{"asks":"questions","questions":[
            {"text":"Red or blue?","header":"Color","options":[{"label":"Red","description":"Warm","preview":"#f00"},
                {"label":"Blue"}],"choose":"several","typed":"no"},
            {"text":"Your token?","choose":"one","typed":"secret"}]}}});

    let red = QuestionOption {
        label: "Red".into(),
        description: Some("Warm".into()),
        recommended: false,
        preview: Some("#f00".into()),
    };
    let blue = QuestionOption { label: "Blue".into(), description: None, recommended: false, preview: None };
    let colors = Question {
        text: "Red or blue?".into(),
        header: Some("Color".into()),
        options: vec![red, blue],
        choose: Choose::Several,
        typed: TypedAnswer::No,
    };
    let token = Question {
        text: "Your token?".into(),
        header: None,
        options: vec![],
        choose: Choose::One,
        typed: TypedAnswer::Secret,
    };
    assert_eq!(request(body).0.asks, Asks::Questions { questions: vec![colors, token] });
}

#[test]
fn a_request_to_approve_a_plan_keeps_its_form() {
    let body = json!({"type":"approval_requested","approval_id":"a",
        "request":{"asks":{"asks":"plan","plan":"1. Read","file":"/plans/read.md"}}});

    assert_eq!(request(body).0.asks, Asks::Plan { plan: "1. Read".into(), file: Some("/plans/read.md".into()) });
}

/// A newer adapter's kind mustn't cost the event, which a client can only refuse.
#[test]
fn a_request_asking_what_this_build_doesnt_know_still_reads_and_one_that_asks_nothing_doesnt() {
    let newer = json!({"type":"approval_requested","approval_id":"a",
        "request":{"asks":{"asks":"a_choice_of_files","files":["a"]}}});
    let asking_nothing = json!({"type":"approval_requested","approval_id":"a","tool_use_id":"toolu_1"});

    let EventBody::ApprovalRequested { request, .. } = serde_json::from_value(newer).unwrap() else { panic!() };

    assert_eq!(request.asks, Asks::Unknown);
    assert!(serde_json::from_value::<EventBody>(asking_nothing).is_err());
}

#[test]
fn every_decision_a_client_sends_keeps_its_form() {
    let decide = |decision: Value| {
        let read: Decision = serde_json::from_value(decision.clone()).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), decision);
        read
    };
    assert_eq!(
        decide(json!({"decision":"allow","remember":{"remember":"conversation"}})),
        Decision::Allow { remember: Remember::Conversation }
    );
    assert_eq!(
        decide(json!({"decision":"deny","words":"Not that","then":"stop"})),
        Decision::Deny { words: Some("Not that".into()), then: AfterDenial::Stop, keep: None }
    );
    let answers = vec![QuestionAnswer { picked: vec![0, 2], typed: Some("Teal".into()) }, QuestionAnswer::default()];
    assert_eq!(
        decide(json!({"decision":"answer","answers":[{"picked":[0,2],"typed":"Teal"},{}]})),
        Decision::Answer { answers }
    );
    assert_eq!(
        decide(json!({"decision":"keep_planning","words":"Smaller"})),
        Decision::KeepPlanning { words: Some("Smaller".into()) }
    );
    let approved = Decision::ApprovePlan { context: PlanContext::Kept };
    assert_eq!(decide(json!({"decision":"approve_plan","context":"kept"})), approved);
    // As a hub of a build that named the mode to go on in sends it to a worker of this one, after a rollback.
    let named = json!({"decision":"approve_plan","then":{"unasked":"everything","beyond":"refused"},"context":"kept"});
    assert_eq!(serde_json::from_value::<Decision>(named).unwrap(), approved, "the mode it named is left unread");
}

#[test]
fn a_request_closed_with_a_decision_keeps_its_form() {
    let resolved = |body| match kept(body) {
        EventBody::ApprovalResolved { decision, by_setting, .. } => (decision.map(|decision| *decision), by_setting),
        other => panic!("{other:?}"),
    };
    let answered = json!({"type":"approval_resolved","approval_id":"a",
        "decision":{"decision":"answer","answers":[{"picked":[1]},{"typed":"Because"},{}]}});
    let by_setting = json!({"type":"approval_resolved","approval_id":"a",
        "decision":{"decision":"allow","remember":{"remember":"once"}},"by_setting":true});

    let typed = QuestionAnswer { picked: Vec::new(), typed: Some("Because".into()) };
    let answers = vec![QuestionAnswer { picked: vec![1], typed: None }, typed, QuestionAnswer::default()];
    assert_eq!(resolved(answered), (Some(Decision::Answer { answers }), false));
    let allowed = Decision::Allow { remember: Remember::Once };
    assert_eq!(resolved(by_setting), (Some(allowed), true));
}

#[test]
fn a_request_closed_with_no_decision_keeps_its_form() {
    let body = kept(json!({"type":"approval_resolved","approval_id":"a"}));

    assert!(matches!(body, EventBody::ApprovalResolved { decision: None, by_setting: false, .. }), "{body:?}");
}

#[test]
fn a_form_keeps_the_choices_shown_and_the_wire_value_submitted() {
    let body = json!({"type":"approval_requested","approval_id":"a",
        "request":{"asks":{"asks":"server","server":"reports","message":"Export?",
            "wants":{"wants":"form","fields":[{"key":"format","title":"Format","required":"yes",
                "holds":{"holds":"selection","choose":"one","min_items":null,"max_items":null,
                    "options":[{"value":"pdf","label":"Print","selected":true}]}}]}}}});
    let (form, _, _) = request(body);
    let answer = kept(json!({"type":"approval_resolved","approval_id":"a",
        "decision":{"decision":"respond","answer":"accept","values":{"format":"pdf"}}}));
    let EventBody::ApprovalResolved { decision: Some(decision), .. } = answer else { panic!("missing answer") };
    assert!(decision.answers(&form));
}

#[test]
fn a_worker_with_an_older_hub_leaves_forms_off() {
    use protocol::model::CliSource;
    use protocol::worker::ToolsToken;
    use protocol::worker::preparation::LaunchInputs;

    #[rrpc::message]
    #[derive(Debug, PartialEq, Eq)]
    struct BeforeForms {
        #[n(1)]
        cwd: String,
        #[n(2)]
        env: Vec<(String, String)>,
        #[n(3)]
        cli_source: CliSource,
        #[n(5)]
        tools_token: ToolsToken,
        #[n(7)]
        browser: bool,
        #[n(8)]
        computer: bool,
        #[n(9)]
        codex_apps: bool,
    }
    let older = || BeforeForms {
        cwd: "/work".into(),
        env: vec![],
        cli_source: CliSource::Managed,
        tools_token: ToolsToken::new("test"),
        browser: false,
        computer: false,
        codex_apps: false,
    };
    let mut read: LaunchInputs = rrpc::decode(&rrpc::encode(older()).unwrap()).unwrap();
    assert_eq!(read.server_forms, None);
    read.server_forms = Some(true);
    assert_eq!(rrpc::decode(&rrpc::encode(read).unwrap()), Ok(older()));
}

#[test]
fn older_choices_without_labels_show_their_original_values() {
    use protocol::capability::asking::{Field, FieldKind};
    let field: Field = serde_json::from_value(json!({
        "key":"format","title":"Format","required":"yes",
        "holds":{"holds":"choice","options":["pdf","csv"],"choose":"one"}
    }))
    .unwrap();
    let FieldKind::Choice { options, .. } = &field.kind else { panic!("lost choices") };
    assert_eq!(options[0].label, "pdf");
    assert!(field.check(Some(&json!("csv"))).is_ok());
}
