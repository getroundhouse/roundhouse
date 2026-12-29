use gpui_kit::px;
use look::Region;
use protocol::model::{GithubRepositoryName, InstalledApp, Reach, SessionStatus, Title};
use protocol::worker::SetupWorkspace;
use spec_screens::chats;
use test_hub::{TestHub, WorkerAnswer};
use tokio::sync::oneshot;

use super::frame::{COMPOSER, Frame, Part, SIDEBAR, SIDEBAR_MENU, WORKSPACE_CARD};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::unseen_screens::unseen;
use super::worlds::{conversation, sidebar, titled};

/// What's typed for a workspace the screen's hub never finishes making.
const TASK: &str = "Keep the PR badge at its own width when the sidebar is narrow";

const EUSTON: &str = "euston";
const WORKSPACE: Step = Step::Hover { on: Target::Id("workspace-title"), shows: Region::WorkspaceCard.id() };

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "workspace-one-sidebar",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::WindowWidth(px(800.0))],
    },
    Screen {
        name: "workspace-smallest",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::WindowWidth(px(480.0))],
    },
    Screen {
        name: "workspace-smallest-changes",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::WindowWidth(px(480.0)), Step::Click("toggle-diff")],
    },
    Screen {
        name: "workspace-smallest-card",
        hub: Some(conversation),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select(FOCUS), Step::WindowWidth(px(480.0)), WORKSPACE],
    },
    Screen {
        name: "workspace-smallest-list",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::WindowWidth(px(480.0)), Step::Click("toggle-sidebar")],
    },
    Screen {
        name: "workspace-card",
        hub: Some(|| at_station(conversation(), EUSTON)),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select(EUSTON), WORKSPACE],
    },
    Screen {
        name: "workspace-card-moving",
        hub: Some(on_the_older_build),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select(EUSTON), WORKSPACE],
    },
    Screen {
        name: "workspace-card-warning",
        hub: Some(|| at_station(unseen(), EUSTON)),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select(EUSTON), WORKSPACE],
    },
    Screen {
        name: "workspace-card-train",
        hub: Some(at_sants),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select("sants-4"), WORKSPACE],
    },
    Screen {
        name: "workspace-card-copy-name",
        hub: Some(at_sants),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select("sants-4"), WORKSPACE, Step::Point("workspace-name-row")],
    },
    Screen {
        name: "workspace-card-copy-path",
        hub: Some(at_sants),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select("sants-4"), WORKSPACE, Step::Point("workspace-path-row")],
    },
    Screen {
        name: "workspace-card-station-name",
        hub: Some(at_sants),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select("sants-4"), WORKSPACE, Step::Point("station")],
    },
    Screen {
        name: "workspace-card-station",
        hub: Some(at_sants),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select("sants-4"), WORKSPACE, Step::Click("station"), Step::WaitFor("station-back")],
    },
    Screen {
        name: "workspace-card-long-station",
        hub: Some(|| at_station(some_titled(), "ogilvie-2")),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select("ogilvie-2"), WORKSPACE, Step::Point("station")],
    },
    Screen {
        name: "workspace-card-ogilvie",
        hub: Some(|| at_station(some_titled(), "ogilvie-2")),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select("ogilvie-2"), WORKSPACE, Step::Click("station"), Step::WaitFor("station-back")],
    },
    Screen {
        name: "workspace-card-retiro",
        hub: Some(|| at_station(some_titled(), "retiro")),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select("retiro"), WORKSPACE, Step::Click("station"), Step::WaitFor("station-back")],
    },
    Screen {
        name: "workspace-card-embarcadero",
        hub: Some(|| at_station(some_titled(), "embarcadero")),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select("embarcadero"), WORKSPACE, Step::Click("station"), Step::WaitFor("station-back")],
    },
    Screen {
        name: "workspace-card-no-path",
        hub: Some(without_path),
        frame: WORKSPACE_CARD,
        steps: &[Step::Click("workspace-ws-4"), WORKSPACE],
    },
    Screen {
        name: "new-workspace-projects",
        hub: Some(|| super::worlds::with_opus_draft(titled())),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::Click("create"), Step::Click("new-workspace-repo")],
    },
    Screen {
        name: "new-workspace-menu",
        hub: Some(|| super::worlds::with_opus_draft(titled())),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::Click("create"), Step::Click("new-workspace-add")],
    },
    Screen {
        name: "creating-workspace",
        hub: Some(creating),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("create"),
            Step::Type(TASK),
            Step::Click("new-workspace-create"),
            Step::FinishLift,
            Step::MoveAway,
        ],
    },
    Screen {
        name: "new-workspace-waiting",
        hub: Some(creating),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("create"),
            Step::Type(TASK),
            Step::Click("new-workspace-create"),
            // Create opens another draft while the first workspace is still being made.
            Step::Click("create"),
            Step::Click("new-workspace-model"),
            Step::Type("opus extra high"),
            Step::WaitFor("apply-model"),
            Step::Press("enter"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "setting-up",
        hub: Some(setting_up),
        frame: Frame::Transcript(&[Part::Region(Region::SetupLog)]),
        steps: &[Step::Select(FOCUS), Step::OpenSetupLog],
    },
    push_card("push-refused", push_refused),
    push_card("push-not-found", push_not_found),
    push_card("push-refused-app", push_refused_app),
    push_card("push-and-pull-request", || {
        let hub = push_refused();
        let focus = hub.find_workspace(FOCUS).unwrap();
        hub.set_repository_unseen(&focus, super::unseen_screens::signed_in_unseen());
        hub
    }),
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
        name: "workspace-link-menu",
        hub: Some(|| {
            let hub = some_titled();
            let chat = hub.chat(&hub.find_workspace("alder").unwrap(), SessionStatus::Idle, chats::finished());
            hub.read_reply(&chat);
            hub
        }),
        frame: SIDEBAR_MENU,
        steps: &[Step::Select(FOCUS), Step::RightClick("workspace-ws-1")],
    },
    Screen {
        name: "workspace-link-draft",
        hub: Some(titled),
        frame: COMPOSER,
        steps: &[
            Step::Select(FOCUS),
            Step::WindowWidth(px(1320.0)),
            Step::Type("Check roundhouse://workspace/ws-1 for tests we can reuse."),
        ],
    },
    Screen {
        name: "workspace-link-wrapped",
        hub: Some(titled),
        frame: COMPOSER,
        steps: &[
            Step::Select(FOCUS),
            Step::WindowWidth(px(1320.0)),
            Step::Type(
                "Before you change how we handle redirects, check the work in roundhouse://workspace/ws-1 for tests we can reuse.",
            ),
        ],
    },
    Screen {
        name: "workspace-link-missing",
        hub: Some(titled),
        frame: COMPOSER,
        steps: &[
            Step::Select(FOCUS),
            Step::WindowWidth(px(1320.0)),
            Step::Type("Check roundhouse://workspace/missing for tests we can reuse."),
        ],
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
    hub.wire().hold_seven("Workspaces.create");
    hub
}

fn renaming() -> TestHub {
    let hub = titled();
    hub.wire().hold_seven("Workspaces.regenerate_title");
    hub
}

/// The hub started its setup, which never ends, so there's one to skip.
#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn setting_up() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    hub.worker(&focus).on(|_: &SetupWorkspace| Some(WorkerAnswer::Later(oneshot::channel().1)));
    hub.connect("gallery").unwrap().workspace_rerun_setup(&focus).unwrap();
    hub.chat(&focus, SessionStatus::Idle, Vec::new());
    let log = "Copying .env\nCopying .env.local\n$ npm install\nadded 1,204 packages in 38s\n$ npm run build\n";
    hub.set_setup_log(&focus, log);
    hub
}

const ON_GITHUB: GithubRepositoryName = GithubRepositoryName::named("railworks/roundhouse");

const fn push_card(name: &'static str, hub: fn() -> TestHub) -> Screen {
    Screen {
        name,
        hub: Some(hub),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select(FOCUS), Step::WaitFor("push-blocked"), WORKSPACE],
    }
}

fn reaching(reach: Reach) -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    hub.chat(&focus, SessionStatus::Idle, Vec::new());
    check_push(hub, reach)
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(super) fn push_and_reserve() -> TestHub {
    let hub = super::worlds::context_in_reserve();
    let focus = hub.find_workspace(FOCUS).unwrap();
    hub.update_workspace(&focus, |w| w.title = Title::tidied("Keep the timetable visible when the sidebar is narrow"));
    check_push(hub, Reach::NotFound { repository: ON_GITHUB, username: "ada".into(), installation: None })
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn check_push(hub: TestHub, reach: Reach) -> TestHub {
    let focus = hub.find_workspace(FOCUS).unwrap();
    hub.observe(protocol::fixtures::observed::managed_provider("remote"));
    hub.update_workspace(&focus, |w| w.provider = "remote".into());
    let repo = hub.workspace_record(&focus).repository_id.unwrap();
    hub.observe(protocol::fixtures::observed::reach(repo.as_str(), reach));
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

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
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

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn long_titled() -> TestHub {
    let hub = titled();
    let long =
        "Let the workspace's name shrink and end in an ellipsis when the sidebar is narrow, and keep the badge whole";
    let focus = hub.find_workspace(FOCUS).unwrap();
    hub.update_workspace(&focus, |workspace| workspace.title = Title::tidied(long));
    hub
}

pub fn at_sants() -> TestHub {
    at_station(some_titled(), "sants-4")
}

/// Use the same station in the title, the worktree path and any branch still named after the workspace.
#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn at_station(hub: TestHub, name: &str) -> TestHub {
    let id = hub.find_workspace(FOCUS).unwrap();
    hub.update_workspace(&id, |workspace| {
        if workspace.branch.as_str() == workspace.name {
            workspace.branch = format!("{name}/start").into();
        }
        workspace.name = name.into();
        workspace.path = Some(format!("/Users/developer/roundhouse/workspaces/roundhouse/{name}"));
    });
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn on_the_older_build() -> TestHub {
    let hub = at_station(conversation(), EUSTON);
    let id = hub.find_workspace(EUSTON).unwrap();
    hub.observe(protocol::fixtures::observed::worker_build(id, Some("0.9.0")));
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn without_path() -> TestHub {
    let hub = at_station(conversation(), EUSTON);
    let id = hub.find_workspace(EUSTON).unwrap();
    hub.update_workspace(&id, |workspace| {
        workspace.path = None;
        workspace.port_base = 0;
    });
    hub
}
