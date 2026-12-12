#![cfg(test)]

use look::Region;
use protocol::client::ClientRequest;
use protocol::model::{GithubRepositoryName, InstalledApp, Reach, SessionStatus, SetupStatus, Title, WorkspaceStatus};
use test_hub::TestHub;

use super::frame::{Frame, Part, SIDEBAR, SIDEBAR_MENU};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{conversation, sidebar, titled};

/// What's typed for a workspace the screen's hub never finishes making.
const TASK: &str = "Keep the PR badge at its own width when the sidebar is narrow";

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "new-workspace-projects",
        hub: Some(titled),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("new-in-repo-1"), Step::Click("new-workspace-repo")],
    },
    Screen {
        name: "new-workspace-repository",
        hub: Some(titled),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("new-in-repo-1"), Step::Click("new-workspace-repository")],
    },
    Screen {
        name: "new-workspace-chosen",
        hub: Some(titled),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("new-in-repo-1"), Step::MoveAway],
    },
    Screen {
        name: "new-workspace-menu",
        hub: Some(titled),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("new-in-repo-1"), Step::Click("new-workspace-add")],
    },
    Screen {
        name: "creating-workspace",
        hub: Some(creating),
        frame: SIDEBAR,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("new-in-repo-1"),
            Step::Type(TASK),
            Step::Click("new-workspace-create"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "new-workspace-waiting",
        hub: Some(creating),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("new-in-repo-1"),
            Step::Type(TASK),
            Step::Click("new-workspace-create"),
            // The project's own `+` waits while one is being made in it, and the sidebar's Create opens the dialog.
            Step::Click("create"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "setting-up",
        hub: Some(setting_up),
        frame: Frame::Around(Part::Region(Region::SetupLog), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS), Step::OpenSetupLog],
    },
    Screen {
        name: "push-refused",
        hub: Some(push_refused),
        frame: Frame::Around(Part::Region(Region::PushLine), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "push-not-found",
        hub: Some(push_not_found),
        frame: Frame::Around(Part::Region(Region::PushLine), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "push-refused-app",
        hub: Some(push_refused_app),
        frame: Frame::Around(Part::Region(Region::PushLine), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS)],
    },
    Screen { name: "titles-in-the-sidebar", hub: Some(some_titled), frame: SIDEBAR, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "renaming-in-the-sidebar",
        hub: Some(renaming),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Click("regenerate-title"), Step::MoveAway],
    },
    Screen {
        name: "long-title",
        hub: Some(long_titled),
        frame: Frame::Exactly(Part::Region(Region::Header), &[]),
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "untitled-workspace-menu",
        hub: Some(conversation),
        // The screen's own workspace, the fourth, which nothing has titled yet.
        frame: SIDEBAR_MENU,
        steps: &[Step::Select(FOCUS), Step::RightClick("workspace-ws-4")],
    },
];

fn creating() -> TestHub {
    let hub = titled();
    let roundhouse = hub.repos().into_iter().find(|repo| repo.name == "roundhouse").unwrap().id;
    let made = hub.workspace(&roundhouse, "gale");
    hub.update_workspace(&made, |workspace| {
        workspace.status = WorkspaceStatus::Creating;
        workspace.path = None;
    });
    hub.wire()
        .hold_forever(|req| matches!(req, ClientRequest::NewWorkspaceCreate(_) | ClientRequest::WorkspaceCreate(_)));
    hub
}

fn renaming() -> TestHub {
    let hub = titled();
    hub.wire().hold_forever(|req| matches!(req, ClientRequest::WorkspaceRegenerateTitle(_)));
    hub
}

fn setting_up() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    hub.update_workspace(&focus, |workspace| workspace.setup = SetupStatus::Running);
    hub.chat(&focus, SessionStatus::Idle, Vec::new());
    let log = "Copying .env\nCopying .env.local\n$ npm install\nadded 1,204 packages in 38s\n$ npm run build\n";
    hub.set_setup_log(&focus, log);
    hub
}

const ON_GITHUB: GithubRepositoryName = GithubRepositoryName::named("railworks/roundhouse");

fn reaching(reach: Reach) -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    hub.chat(&focus, SessionStatus::Idle, Vec::new());
    let repo = hub.workspace_record(&focus).repo_id;
    hub.observe(protocol::fixtures::observed::reach(repo, reach));
    hub
}

/// GitHub refuses the push, as it does for a user who can't write to the repository.
fn push_refused() -> TestHub {
    let reason = "Permission to railworks/roundhouse.git denied to ada.";
    reaching(Reach::Refused {
        repository: ON_GITHUB,
        username: "ada".into(),
        reason: reason.into(),
        installation: None,
    })
}

fn push_not_found() -> TestHub {
    reaching(Reach::NotFound { repository: ON_GITHUB, username: "ada".into(), installation: None })
}

fn push_refused_app() -> TestHub {
    let bot = "railworks-roundhouse[bot]";
    let reason = format!("Permission to railworks/roundhouse.git denied to {bot}.");
    let installation = Some(InstalledApp { slug: "railworks-roundhouse".into(), on: "railworks".into() });
    reaching(Reach::Refused { repository: ON_GITHUB, username: bot.into(), reason, installation })
}

fn some_titled() -> TestHub {
    let hub = conversation();
    let long_prompt = "When the sidebar is narrow, the PR badge runs over the workspace's name. Let the name shrink.";
    let titles = [
        ("alder", Title::tidied("Fix the login redirect")),
        ("birch", Title::from_first_line(long_prompt)),
        (FOCUS, Title::tidied("Show PR state in the sidebar")),
        ("elm", Title::tidied("Retry a failed setup")),
    ];
    for (name, title) in titles {
        let id = hub.find_workspace(name).unwrap();
        hub.update_workspace(&id, |workspace| workspace.title = title);
    }
    hub
}

fn long_titled() -> TestHub {
    let hub = titled();
    let long =
        "Let the workspace's name shrink and end in an ellipsis when the sidebar is narrow, and keep the badge whole";
    let focus = hub.find_workspace(FOCUS).unwrap();
    hub.update_workspace(&focus, |workspace| workspace.title = Title::tidied(long));
    hub
}
