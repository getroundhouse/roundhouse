use std::path::Path;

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
    let mut environment = process::testing::git_environment();
    #[cfg(unix)]
    environment.set("SHELL", "/bin/sh").set("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
    // Discourage unrelated requests from clients that respect proxy settings.
    environment
        .set("HTTPS_PROXY", "http://127.0.0.1:9")
        .set("HTTP_PROXY", "http://127.0.0.1:9")
        .set("NO_PROXY", "127.0.0.1,localhost");
    let options = prepare(environment.given());
    assert!(options.login.is_none(), "scripted trials need no login");
    play(agent, scenario, Against::ScriptedModel, &options).await
}

/// What one launch of a trial runs with, since two can't share a `gone`.
pub(crate) fn launching(options: &AgentOptions) -> AgentOptions {
    AgentOptions { gone: tokio::sync::watch::Sender::default(), ..options.clone() }
}

pub(crate) fn scratch_home(home: &Path) -> Vec<(String, String)> {
    vec![
        ("HOME".into(), home.display().to_string()),
        #[cfg(windows)]
        ("USERPROFILE".into(), home.display().to_string()),
        #[cfg(windows)]
        ("APPDATA".into(), home.join("AppData/Roaming").display().to_string()),
        #[cfg(windows)]
        ("LOCALAPPDATA".into(), home.join("AppData/Local").display().to_string()),
    ]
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
