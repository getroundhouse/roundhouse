use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::capability::{Capabilities, Claimed, background, context, conversation, output, settings, setup, turns};
use protocol::event::{CompactedBy, CompactionOutcome, EventBody, TurnOutcome};
use protocol::model::CacheTtl;

use super::host::TurnHandler;

/// Capabilities claimed by the in-process scripted agent (mirroring Claude's full capability contract).
pub fn scripted_capabilities() -> Capabilities {
    let mut claims = protocol::fixtures::claude_claims();
    claims.conversation.resume = Some(conversation::Resume { ids: conversation::ConversationIds::Given });
    claims.prompts.images = Some(Claimed {});
    claims.prompts.steer = Some(Claimed {});
    claims.output.stream_text = Some(Claimed {});
    claims.output.thinking = Some(output::Thinking { default: output::ThinkingForm::Summary, others: Vec::new() });
    claims.output.stream_thinking = Some(Claimed {});
    claims.output.todos = Some(Claimed {});
    claims.output.cover_lines = Some(Claimed {});
    claims.calls.typed = Some(Claimed {});
    claims.calls.file_changes = Some(Claimed {});
    claims.turns.cancel = Some(turns::Cancel { stops: turns::CancelStops::Nothing });
    claims.turns.tokens = Some(Claimed {});
    claims.turns.cost = Some(Claimed {});
    claims.turns.own_turns = Some(Claimed {});
    claims.approvals.suggested_rules = Some(Claimed {});
    claims.approvals.always_asks = Some(Claimed {});
    claims.approvals.denials = Some(Claimed {});
    claims.asking.questions = Some(Claimed {});
    claims.asking.plan_approval = Some(Claimed {});
    claims.settings.live_changes = Some(settings::LiveChanges {
        model: Some(settings::Takes::NextTurn),
        mode: Some(settings::Takes::Now),
        effort: Some(settings::Takes::Now),
        ..Default::default()
    });
    claims.context.auto_compaction = Some(Claimed {});
    claims.context.compaction_summary = Some(Claimed {});
    claims.context.compaction_tokens = Some(Claimed {});
    claims.context.compaction_progress = Some(Claimed {});
    claims.context.usage = Some(Claimed {});
    claims.context.cache = Some(context::Cache {
        kind: context::CacheKind::Marked { ttls: vec![CacheTtl::FiveMinutes, CacheTtl::OneHour] },
    });
    claims.account.limits = Some(Claimed {});
    claims.setup.tool_servers = Some(Claimed {});
    claims.setup.tool_server_reconnect = Some(Claimed {});
    claims.setup.tool_server_reload = Some(Claimed {});
    claims.setup.tool_server_changes = Some(setup::ToolServerChanges { taken: setup::Taken::AtOnce });
    claims.background.subagents = Some(Claimed {});
    claims.background.background_commands = Some(background::BackgroundCommands { hears: background::Hears::AtOnce });
    claims.background.tool_tasks = Some(Claimed {});
    claims
}

pub(super) fn merge_settings(target: &mut Settings, change: Settings) {
    target.model = change.model.or_else(|| target.model.take());
    target.mode = change.mode.or(target.mode);
    target.effort = change.effort.or_else(|| target.effort.take());
    target.speed = change.speed.clone().or_else(|| target.speed.clone());
    target.thinking = change.thinking.or(target.thinking);
    target.persona = change.persona.or_else(|| target.persona.take());
    target.style = change.style.or_else(|| target.style.take());
    target.verbosity = change.verbosity.or(target.verbosity);
    target.advisor = change.advisor.or_else(|| target.advisor.take());
    target.budget = change.budget.or(target.budget);
}

pub(super) fn default_prompt_handler() -> TurnHandler {
    Arc::new(|mut turn| {
        Box::pin(async move {
            let reply = format!("echo: {}", turn.text());
            turn.say(reply);
        })
    })
}

pub(super) fn default_compact_handler() -> TurnHandler {
    Arc::new(|mut turn| {
        Box::pin(async move {
            let keeping = (!turn.text().is_empty()).then(|| turn.text().to_string());
            turn.event(EventBody::AgentCompacting { written_chars: Some(40) });
            turn.event(EventBody::AgentCompacted {
                asked: Some(turn.seq),
                keeping,
                outcome: CompactionOutcome::Compacted {
                    by: CompactedBy::Asked,
                    before_tokens: Some(40_000),
                    after_tokens: Some(8_000),
                    took_ms: Some(15),
                    summary: Some("Compacted conversation.".into()),
                },
            });
            turn.end_with(EventBody::TurnEnded {
                outcome: TurnOutcome::Success,
                result: None,
                errors: Vec::new(),
                duration_ms: Some(15),
                cost_usd: None,
                num_turns: Some(1),
                started_at_ms: None,
                models: Vec::new(),
                tokens: None,
                reroutes: Vec::new(),
                only_compacted: true,
                request_failed: false,
                reply: None,
            });
        })
    })
}
