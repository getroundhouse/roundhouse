//! Two images on the stand-in provider so a person can compare builds and roll back in the desktop preview.
use std::time::Duration;

use protocol::client::machines::{ChangeMachine, ChangeProvider, MachineChange, ProviderChange};
use protocol::model::{ImageState, MachineSettings, ProjectId, ProviderSettings};
use waiting::thread::{until, until_ok};

use crate::TestHub;

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on synthetic fixture failures")]
impl TestHub {
    /// A shared connection with two reusable sizes and a separate provider reserved for one project.
    pub fn prepare_preview_providers(&self, project: &ProjectId) {
        self.prepare_preview_sizes();
        let client = self.connect("provider preview").unwrap();
        let settings = ProviderSettings { project: Some(project.clone()), ..Default::default() };
        client
            .call(ChangeProvider {
                name: "Release builds".into(),
                expected: None,
                change: ProviderChange::AddMicrosandbox { settings },
            })
            .unwrap();
    }

    /// Make Linux sandbox the default and give it the Standard and Large sizes.
    pub fn prepare_preview_sizes(&self) {
        use protocol::provider::Size;
        let client = self.connect("provider preview").unwrap();
        let feed = client_core::RecordsFeed::start(&client);
        let remote = || feed.snapshot().providers().iter().find(|p| p.name.as_str() == "remote").cloned();
        let limit = Duration::from_secs(10);
        until(limit, "waiting for the stand-in provider", || remote().is_some());
        let settings = ProviderSettings {
            label: Some("Linux sandbox".into()),
            default_size: Some("Standard".into()),
            sizes: [
                ("Standard".into(), Size { cpus: 4, memory_mib: 8192 }),
                ("Large".into(), Size { cpus: 8, memory_mib: 16384 }),
            ]
            .into(),
            ..Default::default()
        };
        let rev = remote().unwrap().rev;
        client
            .call(ChangeProvider {
                name: "remote".into(),
                expected: Some(rev),
                change: ProviderChange::Save { settings },
            })
            .unwrap();
        until(limit, "waiting for the shared sizes", || remote().is_some_and(|p| p.rev != rev));
        client
            .call(ChangeProvider {
                name: "remote".into(),
                expected: Some(remote().unwrap().rev),
                change: ProviderChange::MakeDefault,
            })
            .unwrap();
    }

    /// Two synthetic accounts and two running workspaces on the hub default for trying a login change.
    pub fn prepare_preview_logins(&self, project: &ProjectId) {
        let mut ada = protocol::fixtures::github_account("gh-ada");
        ada.held_login.as_mut().unwrap().how = protocol::model::GithubLoginKind::SignIn;
        let mut grace = protocol::fixtures::github_account("gh-grace");
        grace.user = protocol::fixtures::github_user(8);
        self.github().add_account(&ada);
        self.github().add_account(&grace);
        self.observe(protocol::fixtures::observed::username(ada.id.clone(), "ada"));
        self.observe(protocol::fixtures::observed::username(grace.id.clone(), "grace"));
        self.github().set_default(&ada.id);
        let client = self.connector_with_seven()(&"preview".into()).unwrap();
        for name in ["birch", "maple"] {
            let made = crate::create_workspace(&client, project).unwrap();
            self.update_workspace(&made.id, |workspace| name.clone_into(&mut workspace.name));
        }
    }

    /// For a fresh project with the stand-in image provider enabled. The worker runs no commands.
    pub fn prepare_preview_images(&self, project: &ProjectId) {
        let client = self.connect("preview").unwrap();
        let read = || self.projects().into_iter().find(|p| p.id == *project).unwrap();
        for (index, command) in ["cargo check --locked", "cargo build --locked"].into_iter().enumerate() {
            let settings = MachineSettings {
                image: format!("set -e\n(cd roundhouse && tools/sandbox/install.sh)\n(cd roundhouse && {command})"),
                ..Default::default()
            };
            let limit = Duration::from_secs(10);
            until_ok(limit, || {
                client.call(ChangeMachine {
                    project: project.clone(),
                    provider: "remote".into(),
                    expected: read().rev,
                    change: MachineChange::Save { settings: settings.clone() },
                })
            });
            until(limit, "no preview image built", || {
                let current = read();
                current.images.len() > index && current.images[0].state != ImageState::Building
            });
            assert_eq!(read().images[0].state, ImageState::Current);
        }
    }
}
