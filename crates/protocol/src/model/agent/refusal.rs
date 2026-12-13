use super::super::{AgentKind, ModelName};
use crate::capability::approvals::ModeChoice;
use crate::capability::settings::Effort;
use crate::words::listed;

/// An agent the hub doesn't run, or models it couldn't read, or a model, effort or mode its description doesn't offer,
/// as [`AgentDescription::settings_for`] refuses all but the first. Its words follow "Roundhouse didn't start a
/// workspace: ", so `start_workspace`, `start_chat` and `change_chat` will refuse alike (#3672).
///
/// [`AgentDescription::settings_for`]: super::AgentDescription::settings_for
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `runs` are the kinds the hub describes.
    NotRun {
        asked: AgentKind,
        runs: Vec<AgentKind>,
    },
    /// The agent discovers its models, and the description holds none of those it offers where the chat would run.
    /// `why` is what reading them said, when the hub tried.
    ModelsUnread {
        agent: AgentKind,
        why: Option<String>,
    },
    Model {
        agent: AgentKind,
        asked: ModelName,
        offered: Vec<ModelName>,
        default: Option<ModelName>,
    },
    Effort {
        model: ModelName,
        asked: Effort,
        takes: Vec<Effort>,
        default: Effort,
    },
    NoEffort {
        model: ModelName,
    },
    Mode {
        agent: AgentKind,
        asked: ModeChoice,
        default: Option<ModeChoice>,
    },
}

impl Refusal {
    /// What was refused, as a clause with no full stop and without what to ask for instead, for words that give it as
    /// the reason something else didn't happen.
    pub fn fact(&self) -> String {
        match self {
            Refusal::NotRun { asked, .. } => format!("this hub doesn't run {}", agent_named(*asked)),
            Refusal::ModelsUnread { agent, why } => format!(
                "Roundhouse couldn't read which models {} offers in this project{}",
                agent.as_str(),
                why.as_ref().map_or_else(String::new, |why| format!(": {}", why.trim_end_matches('.'))),
            ),
            Refusal::Model { agent, asked, .. } => {
                format!("{} doesn't offer {} in this project", agent.as_str(), asked.as_str())
            }
            Refusal::Effort { model, asked, .. } => format!("{} doesn't take {}", model.as_str(), the_effort(asked)),
            Refusal::NoEffort { model } => format!("{} takes no effort", model.as_str()),
            Refusal::Mode { agent, asked, .. } => format!("{} has no {} mode", agent.as_str(), named(*asked)),
        }
    }

    /// What follows the fact: its full stop, then what the agent could ask for instead, or when to try again.
    fn instead(&self) -> String {
        match self {
            Refusal::NotRun { runs, .. } => format!(".{}", it("runs", runs.iter().map(|kind| kind.as_str()))),
            Refusal::ModelsUnread { .. } => ". Try again later.".to_string(),
            Refusal::Model { offered, default, .. } => format!(
                ".{}{}",
                it("offers", offered.iter().map(ModelName::as_str)),
                leave_out("model", default.as_ref().map(ModelName::as_str)),
            ),
            Refusal::Effort { takes, default, .. } => format!(
                ".{}{}",
                it("takes", takes.iter().filter_map(Effort::as_str)),
                leave_out("effort", default.as_str()),
            ),
            Refusal::NoEffort { .. } => ", so leave effort out.".to_string(),
            Refusal::Mode { default, .. } => format!(".{}", leave_out("mode", default.map(ModeChoice::as_str))),
        }
    }
}

/// The fact, then what to ask for instead.
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.fact(), self.instead())
    }
}

impl std::error::Error for Refusal {}

/// " It offers a, b and c.", or nothing when there's none to name.
fn it<'a>(does: &str, names: impl Iterator<Item = &'a str>) -> String {
    listed(names).map_or_else(String::new, |names| format!(" It {does} {names}."))
}

/// "the effort turbo", or "that effort" for one with no name.
fn the_effort(asked: &Effort) -> String {
    asked.as_str().map_or_else(|| "that effort".to_string(), |asked| format!("the effort {asked}"))
}

/// "that agent" for a kind this build has no name for.
fn agent_named(asked: AgentKind) -> &'static str {
    match asked {
        AgentKind::Claude | AgentKind::Codex | AgentKind::Antigravity => asked.as_str(),
        AgentKind::Unknown => "that agent",
    }
}

/// "such" for one this build has no name for, so the agent reads "no such mode".
fn named(asked: ModeChoice) -> &'static str {
    match asked {
        ModeChoice::FullAccess | ModeChoice::Plan => asked.as_str(),
        ModeChoice::Unknown => "such",
    }
}

fn leave_out(setting: &str, default: Option<&str>) -> String {
    default.map_or_else(String::new, |default| format!(" Leave {setting} out for {default}."))
}
