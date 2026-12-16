use protocol::model::AgentKind;

use super::scenario::{Against, Scenario};
use super::trial::Live;
use crate::AgentOptions;

/// Give only the child a clean environment. Other tests may be sharing this process.
/// The adapter sets the scratch HOME and the local model's address on the command.
pub async fn scripted(
    agent: AgentKind,
    scenario: &'static Scenario,
    prepare: impl FnOnce(process::Environment) -> AgentOptions,
) -> Live {
    let environment = process::testing::git_environment()
        .set("SHELL", "/bin/sh")
        .set("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .given();
    let options = prepare(environment);
    assert!(options.login.is_none(), "scripted trials need no login");
    play(agent, scenario, Against::ScriptedModel, &options).await
}

/// Uses the vendor's service with the supplied login or the machine's login.
pub async fn vendor(agent: AgentKind, scenario: &'static Scenario, options: &AgentOptions) -> Live {
    play(agent, scenario, Against::RealModel, options).await
}

async fn play(agent: AgentKind, scenario: &'static Scenario, against: Against, options: &AgentOptions) -> Live {
    assert!(scenario.against.contains(&against), "{} cannot run against {against}", scenario.name);
    match agent {
        AgentKind::Claude => crate::claude::conformance::live(scenario, against, options).await,
        AgentKind::Codex => crate::codex::conformance::live(scenario, against, options).await,
        AgentKind::Antigravity => crate::antigravity::conformance::live(scenario, against, options).await,
        AgentKind::Unknown => panic!("unknown agent"),
    }
}
