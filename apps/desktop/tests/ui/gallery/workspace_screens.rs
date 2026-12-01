#![cfg(test)]

use look::Region;
use protocol::model::{GithubRepositoryName, InstalledApp, Reach, SessionStatus, SetupStatus, Title, WorkspaceStatus};

use super::frame::{Frame, Part, SIDEBAR, SIDEBAR_MENU};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{conversation, sidebar, titled};
use client_core::fake_hub::World;

/// What's typed for a workspace the screen's hub never finishes making.
const TASK: &str = "Keep the PR badge at its own width when the sidebar is narrow";

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "new-workspace-projects",
        spec: "workspaces.md",
        world: Some(titled),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("new-in-repo-1"), Step::Click("new-workspace-repo")],
    },
    Screen {
        name: "new-workspace-menu",
        spec: "workspaces.md",
        world: Some(titled),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("new-in-repo-1"), Step::Click("new-workspace-add")],
    },
    Screen {
        name: "creating-workspace",
        spec: "workspaces.md",
        world: Some(creating),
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
        spec: "workspaces.md",
        world: Some(creating),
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
        spec: "workspaces.md",
        world: Some(setting_up),
        frame: Frame::Around(Part::Region(Region::SetupLog), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS), Step::OpenSetupLog],
    },
    Screen {
        name: "push-refused",
        spec: "workspaces.md",
        world: Some(push_refused),
        frame: Frame::Around(Part::Region(Region::PushLine), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "push-not-found",
        spec: "workspaces.md",
        world: Some(push_not_found),
        frame: Frame::Around(Part::Region(Region::PushLine), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "push-refused-app",
        spec: "workspaces.md",
        world: Some(push_refused_app),
        frame: Frame::Around(Part::Region(Region::PushLine), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "titles-in-the-sidebar",
        spec: "workspaces.md",
        world: Some(some_titled),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "renaming-in-the-sidebar",
        spec: "workspaces.md",
        world: Some(titled),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Click("regenerate-title"), Step::MoveAway],
    },
    Screen {
        name: "long-title",
        spec: "workspaces.md",
        world: Some(long_titled),
        frame: Frame::Exactly(Part::Region(Region::Header), &[]),
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "untitled-workspace-menu",
        spec: "workspaces.md",
        world: Some(conversation),
        // The screen's own workspace, the fourth, which nothing has titled yet.
        frame: SIDEBAR_MENU,
        steps: &[Step::Select(FOCUS), Step::RightClick("workspace-ws-4")],
    },
];

fn creating() -> World {
    let mut world = titled();
    let roundhouse = world.repos[0].id.clone();
    let made = world.workspace(&roundhouse, "gale");
    let workspace = world.workspace_mut(&made);
    workspace.status = WorkspaceStatus::Creating;
    workspace.path = None;
    world
}

fn setting_up() -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    world.workspace_mut(&focus).setup = SetupStatus::Running;
    world.chat(&focus, SessionStatus::Idle, Vec::new());
    let log = "Copying .env\nCopying .env.local\n$ npm install\nadded 1,204 packages in 38s\n$ npm run build\n";
    world.setup_logs.insert(focus, log.to_string());
    world
}

const ON_GITHUB: GithubRepositoryName = GithubRepositoryName::named("railworks/roundhouse");

fn reaching(reach: Reach) -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    world.chat(&focus, SessionStatus::Idle, Vec::new());
    let repo = world.workspace_mut(&focus).repo_id.clone();
    world.observe(protocol::fixtures::observed::reach(repo, reach));
    world
}

/// GitHub refuses the push, as it does for a user who can't write to the repository.
fn push_refused() -> World {
    let reason = "Permission to railworks/roundhouse.git denied to ada.";
    reaching(Reach::Refused {
        repository: ON_GITHUB,
        username: "ada".into(),
        reason: reason.into(),
        installation: None,
    })
}

fn push_not_found() -> World {
    reaching(Reach::NotFound { repository: ON_GITHUB, username: "ada".into(), installation: None })
}

fn push_refused_app() -> World {
    let bot = "railworks-roundhouse[bot]";
    let reason = format!("Permission to railworks/roundhouse.git denied to {bot}.");
    let installation = Some(InstalledApp { slug: "railworks-roundhouse".into(), on: "railworks".into() });
    reaching(Reach::Refused { repository: ON_GITHUB, username: bot.into(), reason, installation })
}

fn some_titled() -> World {
    let mut world = conversation();
    let long_prompt = "When the sidebar is narrow, the PR badge runs over the workspace's name. Let the name shrink.";
    let titles = [
        ("alder", Title::tidied("Fix the login redirect")),
        ("birch", Title::from_first_line(long_prompt)),
        (FOCUS, Title::tidied("Show PR state in the sidebar")),
        ("elm", Title::tidied("Retry a failed setup")),
    ];
    for workspace in &mut world.workspaces {
        workspace.title = titles.iter().find(|(name, _)| *name == workspace.name).and_then(|(_, title)| title.clone());
    }
    world
}

fn long_titled() -> World {
    let mut world = titled();
    let long =
        "Let the workspace's name shrink and end in an ellipsis when the sidebar is narrow, and keep the badge whole";
    for workspace in world.workspaces.iter_mut().filter(|workspace| workspace.name == FOCUS) {
        workspace.title = Title::tidied(long);
    }
    world
}
