use protocol::client::machines::{LocalInstallation, MachineInfo, MachineLogin, ReadMachineInfo};
use protocol::client::{ClientRequest, ClientResponse};
use protocol::model::{AgentAccount, AgentKind, CliSource};
use test_hub::{HOUR_MS, NOW_MS, TestHub};

use super::common::{AGENTS, CODEX, OPEN, SELECT, SMALL, STUDIO, page};
use super::{Screen, Step, worlds};

const LOCAL: Step = Step::Click("machine-local-computer");
const ANTIGRAVITY: Step = Step::Click("antigravity");
const INSTALL: Step = Step::Click("local-installation");
const READY: Step = Step::WaitFor("cli-codex");

pub(super) const EXAMPLES: &[Screen] = &[
    page("agents-local", local, &[SELECT, OPEN, AGENTS, LOCAL]),
    page("agents-local-small", local, &[SELECT, OPEN, AGENTS, SMALL, LOCAL]),
    page("agents-antigravity", local, &[SELECT, OPEN, AGENTS, ANTIGRAVITY]),
    page("agents-antigravity-small", local, &[SELECT, OPEN, AGENTS, ANTIGRAVITY, SMALL]),
    page("local-installations", managed, &[SELECT, STUDIO, OPEN, AGENTS, CODEX, INSTALL, READY]),
    page("local-picker", managed, &[SELECT, STUDIO, OPEN, AGENTS, CODEX, INSTALL, READY, Step::Click("cli-codex")]),
    page("local-system", system, &[SELECT, STUDIO, OPEN, AGENTS, CODEX, INSTALL, READY]),
    page("local-missing", missing, &[SELECT, STUDIO, OPEN, AGENTS, CODEX, INSTALL, READY, SMALL]),
];

fn managed() -> TestHub {
    installations(CliSource::Managed, true)
}
fn system() -> TestHub {
    installations(CliSource::System, true)
}
fn missing() -> TestHub {
    installations(CliSource::System, false)
}

fn installations(source: CliSource, present: bool) -> TestHub {
    let hub = worlds::with_plan();
    machine(&hub, |info| {
        info.name = "Mac Studio".into();
        let path = present.then(|| "/opt/homebrew/bin/codex".to_owned());
        info.installations.retain(|i| i.agent != AgentKind::Codex);
        info.installations.push(LocalInstallation { agent: AgentKind::Codex, source, path });
    });
    hub
}

fn local() -> TestHub {
    let hub = worlds::with_all_agents();
    worlds::accounts::hold_logins(&hub);
    machine(&hub, |info| {
        info.name = "Local".into();
        let email = Some("ada@example.com");
        let mut login = |agent, provider: &str, name: &str, email: Option<&str>, method: Option<&str>| {
            let mut identity = AgentAccount {
                logged_in: true,
                email: email.map(String::from),
                login: method.map(String::from),
                ..Default::default()
            };
            if agent == AgentKind::Claude {
                identity.plan = Some("Max".into());
                identity.id = Some("claude-0000000000000000".into());
            }
            info.logins.push(MachineLogin {
                agent,
                provider: provider.into(),
                instance: name.into(),
                machine: name.to_owned(),
                identity,
                read_at_ms: NOW_MS - 20 * HOUR_MS,
            });
        };
        login(AgentKind::Claude, "local", "computer", email, Some("Claude account"));
        login(AgentKind::Antigravity, "local", "computer", email, Some("Google OAuth"));
        login(AgentKind::Antigravity, "remote", "build-02", email, Some("Google OAuth"));
        login(AgentKind::Antigravity, "remote", "test-03", None, Some("API key"));
        login(AgentKind::Antigravity, "remote", "studio", None, None);
    });
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on the test hub's machine information")]
pub(super) fn machine(hub: &TestHub, edit: impl FnOnce(&mut MachineInfo)) {
    let mut info = hub.connect("machine").unwrap().call(ReadMachineInfo {}).unwrap();
    info.hub = "7049e843ca594a5d835fe8c0095d8aca".into();
    edit(&mut info);
    hub.wire().respond(
        |r| matches!(r, ClientRequest::MachineInfo(_)),
        move |_| Ok(ClientResponse::MachineInfo(info.clone())),
    );
}
