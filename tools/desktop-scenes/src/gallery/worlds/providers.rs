use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::model::{GithubToken, SshLogin};
use test_hub::{GhRead, GithubAnswer, GithubScript, TestHub};

use super::github_apps::seed_github_app_installed;
use super::github_gh::seed_github_gh_default;
use crate::gallery::screens::FOCUS;

fn ada_logged_in() -> GhRead {
    GhRead::LoggedIn { username: "ada".into(), token: Some(GithubToken::new("gh-ada")), renews: false }
}

fn key_of(username: &str) -> SshLogin {
    SshLogin::Key { username: username.into() }
}

fn ada_script() -> GithubScript {
    GithubScript { users: vec![("gh-ada", GithubAnswer::user(1, "ada", None))], ..GithubScript::default() }
}

fn with_this_mac(seed: impl FnOnce(&TestHub), gh: GhRead, ssh: SshLogin) -> TestHub {
    let hub = match &gh {
        GhRead::LoggedIn { .. } => TestHub::builder().github_script(ada_script()).build(),
        GhRead::LoggedOut | GhRead::NotInstalled => TestHub::new(),
    };
    seed(&hub);
    hub.gh().set_as_agents(Ok(gh));
    hub.ssh().set(ssh);
    hub
}

pub(in crate::gallery) fn providers_ssh() -> TestHub {
    with_this_mac(seed_github_gh_default, ada_logged_in(), key_of("ada"))
}

pub(in crate::gallery) fn providers_no_key() -> TestHub {
    with_this_mac(seed_github_gh_default, ada_logged_in(), SshLogin::NoKey)
}

pub(in crate::gallery) fn providers_key_differs() -> TestHub {
    with_this_mac(seed_github_gh_default, ada_logged_in(), key_of("grace"))
}

pub(in crate::gallery) fn providers_gh_logged_out() -> TestHub {
    with_this_mac(seed_github_gh_default, GhRead::LoggedOut, key_of("ada"))
}

pub(in crate::gallery) fn providers_no_gh() -> TestHub {
    with_this_mac(seed_github_gh_default, GhRead::NotInstalled, key_of("ada"))
}

pub(in crate::gallery) fn providers_hub_is_a_bot() -> TestHub {
    with_this_mac(seed_github_app_installed, ada_logged_in(), key_of("ada"))
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn providers_project_account() -> TestHub {
    let hub = providers_hub_is_a_bot();
    hub.update_hub_settings(|settings| settings.local_project_github = Some(true));
    let second = hub.projects().into_iter().find(|p| p.name == "signal-box").unwrap();
    hub.connect("fixture")
        .unwrap()
        .call(protocol::client::github_accounts::ProjectGithubSet {
            project: second.id,
            expected: second.rev,
            account: Some("github-0002".into()),
            apply_to: vec![],
        })
        .unwrap();
    hub
}

pub(in crate::gallery) fn providers_managed() -> TestHub {
    let hub = providers_ssh();
    hub.github().update_settings(|github| github.set_up = vec!["remote".into()]);
    hub
}

pub(in crate::gallery) fn for_images() -> TestHub {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    hub.workspace(&project, FOCUS);
    hub
}

pub(in crate::gallery) fn with_history() -> TestHub {
    let hub = for_images();
    hub.prepare_preview_images(&hub.projects()[0].id);
    hub
}

pub fn shared() -> TestHub {
    let hub = for_images();
    hub.prepare_preview_providers(&hub.projects()[0].id);
    hub.project("timetable");
    hub
}

pub(in crate::gallery) fn running_with_accounts() -> TestHub {
    let hub = shared();
    hub.prepare_preview_logins(&hub.projects()[0].id);
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn matching_names() -> TestHub {
    use protocol::client::machines::{ChangeProvider, ProviderChange};
    use protocol::model::{Observation, Observed, ProviderDeclaration, ProviderSettings, Rev};
    use protocol::provider::{ProviderDetail, ProviderInfo};
    let hub = for_images();
    let client = hub.connect("preview").unwrap();
    let remote = client.records().unwrap().providers.into_iter().find(|p| p.name.as_str() == "remote").unwrap();
    let settings = ProviderSettings { label: Some("Linux sandbox".into()), ..Default::default() };
    client
        .call(ChangeProvider {
            name: remote.name,
            expected: Some(remote.rev),
            change: ProviderChange::Save { settings: settings.clone() },
        })
        .unwrap();
    client
        .call(ChangeProvider {
            name: "Linux sandbox".into(),
            expected: None,
            change: ProviderChange::AddMicrosandbox { settings },
        })
        .unwrap();
    let other = client
        .records()
        .unwrap()
        .providers
        .into_iter()
        .find(|p| !p.name.is_local() && p.name.as_str() != "remote")
        .unwrap();
    hub.observe(Observation::ProviderDeclared {
        name: other.name,
        declaration: Observed::AsOf {
            as_of_ms: 500,
            value: ProviderDeclaration {
                info: Some(ProviderInfo {
                    first: ProviderDetail { label: "Host".into(), value: "Release Studio".into() },
                    second: None,
                }),
                capabilities: protocol::provider::Capabilities::default(),
                environment: protocol::provider::WorkerEnvironment::default(),
            },
        },
        rev: Rev::default(),
    });
    hub
}

pub(in crate::gallery) fn testing() -> TestHub {
    let hub = shared();
    hub.wire().hold_forever(|r| matches!(r, ClientRequest::ChangeProvider(_)));
    hub
}

pub(in crate::gallery) fn failed_test() -> TestHub {
    let hub = shared();
    hub.wire().refuse(
        |r| matches!(r, ClientRequest::ChangeProvider(_)),
        ApiError::new(ErrorCode::Unavailable, "The provider could not list its machines."),
    );
    hub
}
