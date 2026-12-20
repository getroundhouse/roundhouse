use client_core::mcp_oauth::{GOOGLE, SLACK, saved};
use look::on_boards::Undecided;
use protocol::client::mcp_oauth::Saved;

use super::examples::{OFFICE, PLANNING, client, input};
use super::view::{Example, Sample, Show};
use crate::mcp_oauth::Screen;

#[derive(Clone, Copy)]
pub enum ClientTask {
    Calendar,
    Gmail,
    Slack,
}

#[derive(Clone, Copy)]
pub enum ClientScene {
    Providers,
    AfterRemoval,
    AfterSetup,
    WithPlanning,
    Google,
    Slack,
    ActiveSlack,
    Edit(ClientExample),
    Rotate(ClientExample),
    Remove,
    Settings(ClientTask),
    Choose(ClientTask),
    Use(ClientTask, ClientExample),
    Empty,
    Filled,
    Entered,
}

#[derive(Clone, Copy)]
pub enum ClientExample {
    Archive,
    Office,
    External,
    Internal,
    Staging,
}

impl ClientExample {
    pub(super) fn registration(self) -> Saved {
        match self {
            Self::Archive => client(
                GOOGLE,
                "Archive",
                "472918630521-1n8p5v7s4q6k9t3c2r0m8d4b6f7h5ja2.apps.googleusercontent.com",
                &["Drive Archive"],
            ),
            Self::Office => client(GOOGLE, "Office", OFFICE, &["Drive", "Gmail"]),
            Self::External => client(SLACK, "External", "123456789012.786431092528", &["Slack Partners"]),
            Self::Internal => client(SLACK, "Internal", "123456789012.786431092521", &["Slack Team", "Slack Ops"]),
            Self::Staging => client(SLACK, "Staging", "123456789012.917605283714", &[]),
        }
    }
}

pub(super) fn google() -> Vec<Saved> {
    vec![ClientExample::Archive.registration(), ClientExample::Office.registration()]
}

pub(super) fn slack() -> Vec<Saved> {
    vec![
        ClientExample::External.registration(),
        ClientExample::Internal.registration(),
        ClientExample::Staging.registration(),
    ]
}

fn choosing(task: ClientTask, scene: ClientScene, sample: &mut Sample) -> Screen {
    let mut draft = match task {
        ClientTask::Calendar => Example::Calendar.draft(),
        ClientTask::Gmail => Example::Existing.draft(),
        ClientTask::Slack => Example::Slack.draft(),
    };
    draft.settings.clients = match task {
        ClientTask::Slack => {
            draft.target.name = "Slack Design".into();
            slack()
        }
        ClientTask::Gmail | ClientTask::Calendar => google(),
    };
    if let ClientScene::Use(_, app) = scene {
        draft.client = Some(saved(&app.registration()));
    } else if !matches!(task, ClientTask::Gmail) {
        draft.client = None;
    }
    sample.draft = Some(draft);
    if matches!(scene, ClientScene::Choose(_)) { Screen::Choose } else { Screen::Settings }
}

pub fn oauth_clients(scene: ClientScene, show: Show) -> Undecided {
    Undecided::new(move |window, cx| {
        use ClientScene as S;
        let mut clients = google();
        if matches!(scene, S::AfterSetup | S::WithPlanning) {
            clients.push(client(GOOGLE, "Planning", PLANNING, &["Calendar"]));
        }
        clients.extend(slack());
        if matches!(scene, S::AfterRemoval | S::ActiveSlack) {
            clients.pop();
        }
        let mut sample = Sample { clients, ..Sample::default() };
        let screen = match scene {
            S::Providers | S::AfterRemoval | S::AfterSetup => Screen::Providers,
            S::WithPlanning | S::Google => Screen::Clients(GOOGLE.into()),
            S::Slack | S::ActiveSlack => Screen::Clients(SLACK.into()),
            S::Edit(app) => {
                let client = app.registration();
                Screen::Edit { name: input(&client.name, "", false, window, cx), client }
            }
            S::Rotate(app) => {
                Screen::Replace { client: app.registration(), secret: input("replacement", "", true, window, cx) }
            }
            S::Remove => Screen::Remove(ClientExample::Staging.registration()),
            S::Settings(task) | S::Choose(task) | S::Use(task, _) => choosing(task, scene, &mut sample),
            S::Empty | S::Filled | S::Entered => {
                let mut draft = Example::Calendar.draft();
                draft.settings.clients = google();
                draft.client = Some(Example::Calendar.entered());
                sample.draft = Some(draft);
                if matches!(scene, S::Entered) {
                    Screen::Settings
                } else {
                    Example::Calendar.details(matches!(scene, S::Filled), window, cx)
                }
            }
        };
        show(sample.dialog(&screen, window, cx), window, cx)
    })
}
