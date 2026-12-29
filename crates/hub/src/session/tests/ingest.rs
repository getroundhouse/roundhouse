use super::super::ingest::{from_worker, the_hub_allows};

#[test]
fn the_hub_allows_only_a_tools_use_asked_about_with_full_access_and_only_when_set_to() {
    use protocol::capability::approvals::{ApprovalMode, Asks, Request};
    use protocol::fixtures::{asking, full_access, plan, plan_mode, to_run};

    let asked = |asks: Asks, always: bool| Request { asks, suggested: Vec::new(), always, why: None };
    for agent in [protocol::model::AgentKind::Codex, protocol::model::AgentKind::Antigravity] {
        assert!(!the_hub_allows(agent, full_access(), &asked(to_run("ls"), true), true));
    }
    for always in [true, false] {
        assert!(
            the_hub_allows(protocol::model::AgentKind::Claude, full_access(), &asked(to_run("ls"), always), true),
            "a call, asked always or not"
        );
    }
    assert!(
        !the_hub_allows(protocol::model::AgentKind::Claude, full_access(), &asked(to_run("ls"), true), false),
        "only when set to"
    );
    for mode in [plan_mode(), ApprovalMode::UNKNOWN] {
        assert!(
            !the_hub_allows(protocol::model::AgentKind::Claude, mode, &asked(to_run("ls"), true), true),
            "{mode:?} asks the person"
        );
    }
    for asks in [asking(Vec::new()), plan("Do it"), Asks::Unknown] {
        assert!(
            !the_hub_allows(protocol::model::AgentKind::Claude, full_access(), &asked(asks.clone(), true), true),
            "{asks:?} is the person's to answer"
        );
    }
}

#[test]
fn only_the_hub_can_issue_or_resolve_a_project_approval() {
    use protocol::event::EventBody;
    use protocol::fixtures::{approval_request, cancelled, plan};
    use protocol::model::ApprovalId;

    let reserved = ApprovalId::for_settings_change("one");
    let ask = |id| approval_request(id, plan("Review this")).into();
    assert!(matches!(from_worker(ask(reserved.as_str())), Some(EventBody::Notice { .. })));
    assert!(matches!(from_worker(cancelled(reserved.as_str())), Some(EventBody::Notice { .. })));
    assert!(matches!(from_worker(ask("ordinary")), Some(EventBody::ApprovalRequested { .. })));
    assert!(matches!(from_worker(cancelled("ordinary")), Some(EventBody::ApprovalResolved { .. })));
}

#[test]
fn a_worker_cannot_record_chat_questions_or_start_a_new_conversation() {
    use protocol::event::EventBody;
    use protocol::model::QuestionReply;
    use protocol::prompt::{Prompt, PromptFrom};

    let questions = serde_json::from_str(r#"[{"text":"Where?"}]"#).unwrap();
    let ask = EventBody::QuestionAsked { question_id: "q".into(), questions, reply: None, withdrawn: None };
    let reply =
        Box::new(QuestionReply { by: None, answers: vec![protocol::capability::asking::QuestionAnswer::default()] });
    let from = PromptFrom::QuestionReply {
        question_id: "q".into(),
        asked: protocol::model::Seq::FIRST,
        asked_at: protocol::model::Place::new(1),
        reply,
    };
    let answer = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("Skipped"), from };
    let switch = EventBody::AgentChanged {
        from: protocol::model::AgentKind::Claude,
        to: protocol::model::AgentKind::Codex,
        from_name: "First".into(),
        to_name: "Second".into(),
        history: protocol::capability::conversation::HistoryFormat::Messages,
    };
    let withdraw = EventBody::QuestionWithdrawn {
        question_id: "q".into(),
        asked: protocol::model::Seq::FIRST,
        why: "Done".into(),
    };
    let retry =
        EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("Continue"), from: PromptFrom::FreshContext };
    let command = protocol::fixtures::on_computer("c", "Mac", "make");
    let commands = [command.asked(), command.needs_approval("a"), command.started(), command.exited(0, "", "")];
    for event in [ask, answer, withdraw, switch, retry].into_iter().chain(commands) {
        assert!(matches!(from_worker(event), Some(EventBody::Notice { .. })));
    }
}
