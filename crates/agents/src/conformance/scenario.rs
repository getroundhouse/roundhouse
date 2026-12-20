use std::fmt;
use std::future::Future;
use std::pin::Pin;

use super::driver::Driver;
use super::trial::Trial;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Against {
    /// A stand-in for the API whose every reply the scenario's script makes. The same every time, so its captures are
    /// fixtures.
    ScriptedModel,
    RealModel,
}

impl fmt::Display for Against {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Against::ScriptedModel => "scripted",
            Against::RealModel => "real",
        })
    }
}

pub const BOTH: &[Against] = &[Against::ScriptedModel, Against::RealModel];
/// For a scenario only a script can make happen, such as a model that thinks on cue.
pub const SCRIPTED_ONLY: &[Against] = &[Against::ScriptedModel];

#[derive(Debug)]
pub struct Failed(pub String);

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub type StepsFuture<'a> = Pin<Box<dyn Future<Output = Result<(), Failed>> + Send + 'a>>;

/// What a scenario does, from the first launch. Whatever still runs once they're done is stopped.
pub type Steps = for<'a> fn(&'a mut Driver) -> StepsFuture<'a>;

pub struct Check {
    /// What holds when it passes, such as "a command ran".
    pub name: &'static str,
    pub check: fn(&Trial) -> Result<(), String>,
}

pub struct Scenario {
    /// Names its fixtures, so it's a file name.
    pub name: &'static str,
    pub against: &'static [Against],
    /// Whether the chat is in plan mode.
    pub plans: bool,
    pub steps: Steps,
    pub checks: &'static [Check],
}

impl Scenario {
    pub fn settings(
        &self,
        kind: &protocol::model::AgentDescription,
        model: protocol::model::ModelName,
        effort: protocol::capability::settings::Effort,
    ) -> Result<protocol::capability::settings::Settings, Failed> {
        let mode = if self.plans { kind.plan_mode() } else { kind.default_mode() };
        let mode = mode.ok_or_else(|| Failed(format!("{:?} offers no mode for {}", kind.kind, self.name)))?;
        let settings = protocol::capability::settings::Settings {
            model: Some(model),
            mode: Some(mode),
            effort: Some(effort),
            ..Default::default()
        };
        Ok(settings)
    }
}
