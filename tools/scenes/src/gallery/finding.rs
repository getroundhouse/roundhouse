use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::PlatformTextSystem;
use protocol::event::{EventBody, ExitReason, FailureKind, NoticeLevel, RequestFailure, TurnOutcome};
use protocol::model::SessionStatus;
use spec_screens::{mcp_output, subagent_chats};
use test_hub::TestHub;

use super::worlds::{codex_images, sidebar};
use super::{capture, file_chats, pictures, tool_chats, typed_chats};

#[test]
fn what_each_kind_of_call_draws_is_what_finding_counts() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    // Letters most texts have, a number, what's in a path, and a space, which JSON and code have plenty of.
    let queries = ["e", "a", "1", "/", " "];
    let mut problems = Vec::new();
    let mut texts_counted = 0;

    let samples = [tools_and_files as fn() -> TestHub, typed_and_mcp];
    let checks = samples.into_iter().flat_map(|chat| capture::found_both_ways(chat, &queries, &text_system));
    for capture::FoundBothWays { query, drawn, counted } in checks {
        assert!(!counted.is_empty(), "{query:?} is in some of the texts");
        texts_counted += counted.len();
        let texts: BTreeSet<&String> = drawn.keys().chain(counted.keys()).collect();
        for text in texts {
            let (drawn, counted) = (drawn.get(text).copied().unwrap_or(0), counted.get(text).copied().unwrap_or(0));
            if drawn != counted {
                problems.push(format!("{query:?} in {text}: {drawn} drawn, {counted} counted"));
            }
        }
    }

    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(texts_counted > 100, "with plenty to compare: {texts_counted}");
}

// Keep each sample within one conversation window so the renderer can draw every destination.
fn tools_and_files() -> TestHub {
    let hub = TestHub::new();
    let chats = [
        tool_chats::commands(),
        tool_chats::any_tool(),
        tool_chats::advisor(),
        tool_chats::web(),
        file_chats::files(),
        file_chats::file_contents(),
        file_chats::searches(),
        file_chats::failures(),
        subagent_chats::subagents(false),
    ];
    let focus = sidebar(&hub);
    hub.chat(&focus, SessionStatus::Idle, chats.concat());
    hub
}

fn typed_and_mcp() -> TestHub {
    let hub = TestHub::new();
    let (looked_at, made) = codex_images(&hub);
    let chats = [
        typed_chats::commands_that_ended(),
        typed_chats::files_changed(),
        typed_chats::one_file_patches(),
        typed_chats::searched(),
        typed_chats::mcp_tools(),
        mcp_output::workspace(),
        mcp_output::stations(),
        typed_chats::later(),
        typed_chats::images(looked_at.clone(), made.clone()),
        what_went_wrong(),
    ];
    let focus = sidebar(&hub);
    let chat = hub.chat(&focus, SessionStatus::Idle, chats.concat());
    hub.attachments().add_from_agent(&chat, &looked_at, pictures::signal_board());
    hub.attachments().add_from_agent(&chat, &made, pictures::signal_at_caution());
    hub
}

fn what_went_wrong() -> Vec<EventBody> {
    let failed = EventBody::TurnEnded {
        outcome: TurnOutcome::Error,
        result: None,
        errors: vec!["API Error: 529 the servers are overloaded, try again in a minute".into()],
        duration_ms: Some(1_200),
        cost_usd: None,
        num_turns: None,
        started_at_ms: None,
        models: Vec::new(),
        tokens: None,
        reroutes: Vec::new(),
        only_compacted: false,
        request_failed: false,
        reply: None,
    };
    let stopped = EventBody::AgentExited {
        reason: ExitReason::Unexpected,
        code: Some(1),
        signal: None,
        stderr_tail: vec!["Error: the session file at /tmp/claude/session.json is locked".into()],
    };
    let notice = EventBody::Notice {
        level: NoticeLevel::Warning,
        message: "The agent's CLI is 2 versions behind".into(),
        subagent: None,
    };
    let limit = RequestFailure {
        http_status: None,
        message: super::failure_chats::LIMIT_REACHED.into(),
        kind: FailureKind::Limit,
        resets_at_ms: None,
    };
    vec![
        notice,
        EventBody::RequestFailed { subagent: None, failure: limit, again: None, tries: Vec::new() },
        failed,
        stopped,
    ]
}
