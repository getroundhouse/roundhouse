use crate::capability::approvals::{ApprovalMode, Beyond, DecisionPart, Kept, Modes, Requests, Unasked};
use crate::capability::settings::{Effort, EffortOffer, Input, ModelCatalog, ModelOffer, Stage};
use crate::capability::{Capabilities, Claimed, context};
use crate::model::{AgentDescription, AgentKind, ModelName};

/// Asks about nothing but what Claude's CLI asks about in any mode.
pub fn full_access() -> ApprovalMode {
    ApprovalMode { unasked: Unasked::Everything, beyond: Beyond::Asks, sandbox: None, plan: false }
}

pub fn plan_mode() -> ApprovalMode {
    ApprovalMode { unasked: Unasked::Reads, plan: true, ..full_access() }
}

pub fn modes() -> Modes {
    Modes { default: full_access(), others: vec![plan_mode()] }
}

/// `efforts` are least first.
pub fn offer(model: &'static str, label: &str, efforts: &[Effort], default: Effort) -> ModelOffer {
    ModelOffer {
        model: ModelName::named(model),
        label: label.to_string(),
        description: None,
        model_provider: None,
        efforts: efforts.iter().cloned().map(EffortOffer::Id).collect(),
        default_effort: Some(default),
        resolved_model: None,
        speed_info: None,
        speeds: Vec::new(),
        inputs: vec![Input::Images],
        context_tokens: None,
        price: None,
        stage: Stage::Current,
        credit_plans: Vec::new(),
    }
}

pub fn claude_models() -> ModelCatalog {
    let efforts = [Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh, Effort::Max];
    let offered = [("fable", "Fable"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")]
        .map(|(model, label)| offer(model, label, &efforts, Effort::Xhigh));
    ModelCatalog { offered: offered.to_vec(), default_model: Some(ModelName::named("opus")) }
}

pub fn claude() -> AgentDescription {
    AgentDescription {
        sign_in: None,
        kind: AgentKind::Claude,
        capabilities: claude_claims(),
        name: "Claude Code".to_string(),
        managed_version: None,
        usage_heading: "Claude usage".to_string(),
        login: None,
    }
}

/// What Claude claims, as far as a client acts on a kind's claims.
pub fn claude_claims() -> Capabilities {
    let mut claims = Capabilities::default();
    claims.settings.models = Some(Claimed {});
    claims.settings.effort = Some(Claimed {});
    claims.approvals.modes = Some(modes());
    let parts = vec![DecisionPart::KeepAllow, DecisionPart::Words, DecisionPart::Stop];
    claims.approvals.requests =
        Some(Requests { parts, kept: vec![Kept::Conversation, Kept::Worktree, Kept::Project, Kept::User] });
    claims.context.compaction = Some(context::Compaction { keeping: context::Keeping::Read });
    claims
}
