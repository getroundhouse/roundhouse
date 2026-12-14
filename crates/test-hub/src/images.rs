//! Two images on the stand-in provider so a person can compare builds and roll back in the desktop preview.
use std::time::Duration;

use protocol::client::machines::{ChangeMachine, MachineChange};
use protocol::model::{ImageState, MachineSettings, ProjectId};
use waiting::thread::{until, until_ok};

use crate::TestHub;

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on synthetic fixture failures")]
impl TestHub {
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
