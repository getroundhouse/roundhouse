use super::super::{AgentKind, ModelName};
use crate::capability::approvals::ModeChoice;
use crate::capability::settings::Effort;
use crate::words::listed;

/// A model, effort or mode an agent's description doesn't offer, as [`AgentDescription::settings_for`] refuses it. Its
/// words follow "Roundhouse didn't start a workspace: ", so `start_workspace`, `start_chat` and `change_chat` will
/// refuse alike (#3672).
///
/// [`AgentDescription::settings_for`]: super::AgentDescription::settings_for
#[derive(thiserror::Error, Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The agent discovers its models, and the description holds none of those it offers where the chat would run.
    #[error("Roundhouse couldn't read which models {} offers in this project. Try again later.", .agent.as_str())]
    ModelsUnread { agent: AgentKind },
    #[error(
        "{} doesn't offer {} in this project.{}{}",
        .agent.as_str(),
        .asked.as_str(),
        it("offers", .offered.iter().map(ModelName::as_str)),
        leave_out("model", .default.as_ref().map(ModelName::as_str)),
    )]
    Model { agent: AgentKind, asked: ModelName, offered: Vec<ModelName>, default: Option<ModelName> },
    #[error(
        "{} doesn't take {}.{}{}",
        .model.as_str(),
        the_effort(.asked),
        it("takes", .takes.iter().filter_map(Effort::as_str)),
        leave_out("effort", .default.as_str()),
    )]
    Effort { model: ModelName, asked: Effort, takes: Vec<Effort>, default: Effort },
    #[error("{} takes no effort, so leave effort out.", .model.as_str())]
    NoEffort { model: ModelName },
    #[error(
        "{} has no {} mode.{}",
        .agent.as_str(),
        named(*.asked),
        leave_out("mode", .default.map(ModeChoice::as_str)),
    )]
    Mode { agent: AgentKind, asked: ModeChoice, default: Option<ModeChoice> },
}

/// " It offers a, b and c.", or nothing when there's none to name.
fn it<'a>(does: &str, names: impl Iterator<Item = &'a str>) -> String {
    listed(names).map_or_else(String::new, |names| format!(" It {does} {names}."))
}

/// "the effort turbo", or "that effort" for one with no name.
fn the_effort(asked: &Effort) -> String {
    asked.as_str().map_or_else(|| "that effort".to_string(), |asked| format!("the effort {asked}"))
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
