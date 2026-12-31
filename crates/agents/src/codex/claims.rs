use protocol::capability::account::CredentialRequests;
use protocol::capability::{
    Capabilities, Claimed, approvals, background, context, conversation, output, settings, setup, turns,
};

pub(super) fn credential_requests() -> CredentialRequests {
    let interval = protocol::worker::RenewAgentLogin::CACHE_FOR;
    CredentialRequests { refresh_interval_ms: u64::try_from(interval.as_millis()).ok() }
}

// Codex often returns just a heading even with automatic summaries. Keep every entry it sends.
pub(super) const THINKING: output::ThinkingForm = output::ThinkingForm::Highlights;

pub(super) fn claims() -> Capabilities {
    for_run(Some(credential_requests()))
}

pub(super) fn for_run(requests: Option<CredentialRequests>) -> Capabilities {
    let mut claims = Capabilities::default();
    claims.conversation.handoff = Some(conversation::HistoryFormat::Messages);
    claims.conversation.resume = Some(conversation::Resume { ids: conversation::ConversationIds::Chosen });
    claims.prompts.images = Some(Claimed {});
    claims.prompts.steer = Some(Claimed {});
    claims.prompts.hidden_context = Some(Claimed {});
    claims.output.stream_text = Some(Claimed {});
    claims.output.thinking = Some(output::Thinking { default: THINKING, others: Vec::new() });
    claims.output.stream_thinking = Some(Claimed {});
    claims.output.retries = Some(Claimed {});
    claims.output.rerouting = Some(Claimed {});
    claims.output.todos = Some(Claimed {});
    claims.background.subagents = Some(Claimed {});
    claims.background.background_commands =
        Some(background::BackgroundCommands { hears: background::Hears::WhenItLooks });
    claims.context.usage = Some(Claimed {});
    claims.context.auto_compaction = Some(Claimed {});
    // `thread/compact/start` takes nothing to keep.
    claims.context.compaction = Some(context::Compaction { keeping: context::Keeping::Ignored });
    claims.account.limits = Some(Claimed {});
    claims.account.credential_requests = requests;
    claims.account.credential_delivery = requests.map(|_| Claimed {});
    claims.setup.tool_servers = Some(Claimed {});
    // Not `tool_server_reload`, since its reload leaves a connected server as it is.
    claims.setup.tool_server_reconnect = Some(Claimed {});
    // Taking them kills the thread's background commands.
    claims.setup.tool_server_changes = Some(setup::ToolServerChanges { taken: setup::Taken::WhenIdle });
    claims.turns.cancel = Some(turns::Cancel { stops: turns::CancelStops::Nothing });
    claims.turns.goals = Some(Claimed {});
    claims.turns.own_turns = Some(Claimed {});
    claims.turns.tokens = Some(Claimed {});
    claims.approvals.modes = Some(approvals::Modes { default: full_access(), others: vec![plan()] });
    claims.approvals.requests = Some(approvals::Requests {
        parts: vec![approvals::DecisionPart::Stop, approvals::DecisionPart::ForConversation],
        kept: Vec::new(),
    });
    claims.asking.plan_approval = Some(Claimed {});
    claims.asking.questions = Some(Claimed {});
    claims.asking.server_requests = Some(Claimed {});
    claims.settings.effort = Some(Claimed {});
    claims.settings.speed = Some(Claimed {});
    claims.settings.models = Some(Claimed {});
    claims.settings.live_changes = Some(settings::LiveChanges {
        model: Some(settings::Takes::NextTurn),
        mode: Some(settings::Takes::NextTurn),
        effort: Some(settings::Takes::NextTurn),
        speed: Some(settings::Takes::NextTurn),
        ..Default::default()
    });
    claims
}

pub(super) fn full_access() -> approvals::ApprovalMode {
    approvals::ApprovalMode {
        unasked: approvals::Unasked::Everything,
        beyond: approvals::Beyond::Refused,
        sandbox: None,
        plan: false,
    }
}

pub(super) fn plan() -> approvals::ApprovalMode {
    approvals::ApprovalMode {
        unasked: approvals::Unasked::Reads,
        beyond: approvals::Beyond::Asks,
        sandbox: Some(approvals::Sandbox::ReadOnly),
        plan: true,
    }
}
