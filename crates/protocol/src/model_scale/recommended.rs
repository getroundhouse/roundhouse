use super::{ModelChoice, ScaleLevel, ScaleLevelId};
use crate::capability::settings::Effort;
use crate::model::{AgentKind, ModelName};

pub const START_LEVEL: ScaleLevelId = ScaleLevelId(4);

/// Settings previews the same reset the hub applies when the custom copy is discarded.
pub fn recommended() -> Vec<ScaleLevel> {
    use Effort::{High, Medium, Xhigh};
    let choice = |agent, id, effort| ModelChoice { agent, model: ModelName::named(id), effort };
    let sol = |effort| choice(AgentKind::Codex, "gpt-6.2-sol", effort);
    let astra = |effort| choice(AgentKind::Codex, "gpt-6.3-astra", effort);
    let opus = |effort| choice(AgentKind::Claude, "opus", effort);
    let fable = |effort| choice(AgentKind::Claude, "fable", effort);
    let sonnet = |effort| choice(AgentKind::Claude, "sonnet", effort);
    let helium = |effort| choice(AgentKind::Antigravity, "gemini-helium", effort);
    let neon = |effort| choice(AgentKind::Antigravity, "gemini-4-neon", effort);
    vec![
        ScaleLevel { id: ScaleLevelId(1), choices: vec![sol(Medium), helium(Medium), sonnet(High)] },
        ScaleLevel { id: ScaleLevelId(2), choices: vec![sol(Xhigh), opus(Medium), neon(Medium)] },
        ScaleLevel { id: ScaleLevelId(3), choices: vec![astra(Medium), opus(High), helium(Xhigh)] },
        ScaleLevel { id: ScaleLevelId(4), choices: vec![astra(High), fable(Medium), neon(High), opus(Xhigh)] },
        ScaleLevel { id: ScaleLevelId(5), choices: vec![astra(Xhigh), neon(Xhigh), fable(High)] },
    ]
}
