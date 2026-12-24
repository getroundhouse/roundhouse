use gpui_kit::px;
use protocol::model::{PrState, QueueState, SessionStatus, Title};
use spec_screens::chats;
use test_hub::{PAIRING_CODE, TestHub};

use super::frame::{Frame, SIDEBAR, SIDEBAR_MENU};
use super::pull_requests;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{conversation, with_lines};

pub(super) const DRAFT: &str = "Keep the badge at its own width";
const SAMPLE_PAIR_LINK: &str = "roundhouse://pair?v=1&name=Mac%20Studio&key=5f2d8c41a7e93b06d4c1f8a2e7b35c90d6a14e8f2b7c03d95e61a4f8c2d7b930&relay=https:%2F%2Fusw1.relay.getroundhouse.dev%2F&code=9f3k-7m2p";

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "sidebar-on-home",
        hub: Some(|| with_lines(conversation())),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Type(DRAFT), Step::Click("home"), Step::MoveAway],
    },
    Screen {
        name: "sort-menu",
        hub: Some(conversation),
        frame: SIDEBAR_MENU,
        steps: &[Step::ClientSeven, Step::Select(FOCUS), Step::Click("sort-workspaces")],
    },
    Screen {
        name: "sidebar-add-menu",
        hub: Some(conversation),
        frame: SIDEBAR_MENU,
        steps: &[Step::ClientSeven, Step::Select(FOCUS), Step::Click("sidebar-add")],
    },
    Screen {
        name: "sidebar-project-picker",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::ClientSeven, Step::Select(FOCUS), Step::Click("filter-projects"), Step::Type("round")],
    },
    Screen {
        name: "sidebar-status",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::Click("sort-workspaces"),
            Step::ClickItem("Status"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "sidebar-recent",
        hub: Some(with_dates),
        frame: SIDEBAR,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::Click("sort-workspaces"),
            Step::ClickItem("Activity date"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "sidebar-create",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Point("project-repo-1"), Step::Point("new-in-repo-1")],
    },
    Screen {
        name: "sidebar-filtered",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::Click("filter-projects"),
            Step::Type("roundhouse"),
            Step::Press("enter"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "sidebar-first-pin",
        hub: Some(with_section),
        frame: SIDEBAR,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::Click("sort-workspaces"),
            Step::ClickItem("My sections"),
            Step::Drag("workspace-ws-4", px(-76.0)),
        ],
    },
    Screen {
        name: "sidebar-unpin-into-section",
        hub: Some(with_section),
        frame: SIDEBAR,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::Click("sort-workspaces"),
            Step::ClickItem("My sections"),
            Step::RightClick("workspace-ws-1"),
            Step::ClickItem("Pin workspace"),
            Step::WaitFor("group-Pinned"),
            Step::Drag("workspace-ws-1", px(44.0)),
        ],
    },
    Screen {
        name: "sidebar-pinned",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::RightClick("workspace-ws-4"),
            Step::ClickItem("Pin workspace"),
            Step::WaitFor("group-Pinned"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "sidebar-sections",
        hub: Some(with_section),
        frame: SIDEBAR,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::Click("sort-workspaces"),
            Step::ClickItem("My sections"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "sidebar-edge",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Point("left-sidebar-edge")],
    },
    Screen {
        name: "row-end",
        hub: Some(expiring),
        frame: SIDEBAR,
        // Typed in the screen's own workspace, the fourth, which is then left for another, so its row has a pencil.
        steps: &[Step::Select(FOCUS), Step::Type(DRAFT), Step::Select("alder"), Step::Point("workspace-ws-4")],
    },
    Screen {
        name: "project-collapsed",
        hub: Some(conversation),
        // The first project is collapsed, with a workspace that has a reply nobody has read, and the pointer is left
        // on the second project's row.
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Click("project-repo-1"), Step::Point("project-repo-2")],
    },
    Screen {
        name: "project-dragged",
        hub: Some(conversation),
        // The first project is held partway down over the second, not yet past half of it, so its own place is
        // still empty and the second hasn't moved.
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Drag("project-repo-1", px(54.0))],
    },
    Screen {
        name: "hub-switcher-menu",
        hub: Some(conversation),
        frame: SIDEBAR_MENU,
        steps: &[Step::SavedHubs(&["Mac Studio"]), Step::Select(FOCUS), Step::Click("hub-switcher"), Step::MoveAway],
    },
    Screen {
        name: "connect-hub",
        hub: Some(conversation),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("hub-switcher"),
            Step::ClickItem("Connect another hub…"),
            Step::WaitFor("connect-hub-dialog"),
            Step::Type(SAMPLE_PAIR_LINK),
            Step::WaitFor("pair-link-device-name"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "pair-device",
        hub: Some(pairing_waiting),
        frame: Frame::Dialog,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::Click("hub-switcher"),
            Step::ClickItem("Pair a device with this Mac…"),
            Step::WaitFor("pairing-link-text"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "pair-device-paired",
        hub: Some(pairing_waiting),
        frame: Frame::Dialog,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::Click("hub-switcher"),
            Step::ClickItem("Pair a device with this Mac…"),
            Step::WaitFor("pairing-link-text"),
            Step::ChangeHub(pair_device),
            Step::WaitFor("paired-device-card"),
            Step::MoveAway,
        ],
    },
    Screen { name: "sidebar-top", hub: Some(long_list), frame: SIDEBAR, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "sidebar-middle",
        hub: Some(long_list),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::WheelDown("workspaces-list", px(223.0)), Step::MoveAway],
    },
    Screen {
        name: "sidebar-bottom",
        hub: Some(long_list),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::ScrollToTheEnd("workspaces-list"), Step::MoveAway],
    },
    Screen {
        name: "sidebar-update",
        hub: Some(long_list),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateReady("1.0.1")],
    },
];

fn with_dates() -> TestHub {
    let hub = conversation();
    for (workspace, days) in [("ws-2", 1), ("ws-3", 1), ("ws-1", 4)] {
        let at = test_hub::NOW_MS - days * 24 * test_hub::HOUR_MS;
        hub.update_workspace(&workspace.into(), |row| {
            row.created_at_ms = at;
            row.user_active_at_ms = Some(at);
        });
    }
    hub
}

#[expect(clippy::unwrap_used, reason = "a missing section would invalidate the scene")]
fn with_section() -> TestHub {
    use protocol::client::sidebar::{Edit, EditOutcome, Icon, SidebarClient};

    let hub = conversation();
    let client = hub.connector_with_seven()(&"setup".into()).unwrap();
    let edit = |change| client.send(|api: SidebarClient| api.edit(change)).wait().unwrap();
    let created = edit(Edit::Create { name: "Release notes".into(), icon: Some(Icon::Flag) });
    let EditOutcome::Created { id } = created else { panic!("could not create the section") };
    for workspace in ["ws-4", "ws-5"] {
        assert_eq!(edit(Edit::Move { workspace: workspace.into(), section: Some(id.clone()) }), EditOutcome::Applied);
    }
    hub
}

fn pairing_waiting() -> TestHub {
    let hub = conversation();
    hub.pairing().allow();
    hub
}

#[expect(clippy::unwrap_used, reason = "a failed pairing invalidates the scene")]
fn pair_device(hub: &TestHub) {
    let runtime = client_dial::ClientRuntime::new("gallery-client").unwrap();
    client_dial::block_on(runtime.handle(), hub.hub().pair_device(&PAIRING_CODE.into(), "Ada’s MacBook Air", "dev-1"))
        .unwrap()
        .unwrap();
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(super) fn expiring() -> TestHub {
    let hub = with_lines(conversation());
    let chat = hub.last_session_id().unwrap();
    hub.cached(&chat, 51);
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn long_list() -> TestHub {
    let hub = TestHub::new();
    let group = |project: &str, rows: &[(&str, &str, bool)]| {
        let project = hub.project(project);
        for &(name, title, unread) in rows.iter().rev() {
            let id = hub.workspace(&project, name);
            hub.update_workspace(&id, |workspace| workspace.title = Title::tidied(title));
            let chat = hub.chat(&id, SessionStatus::Idle, chats::answered(title, "Done. The tests pass."));
            if unread {
                hub.unread(&chat);
            }
        }
    };
    group(
        "platform",
        &[("larch", "Restore closed tabs", false), ("maple", "Sign in", false), ("oak", "Cache project icons", true)],
    );
    let focus = super::worlds::sidebar(&hub);
    super::worlds::converse(&hub, &focus);
    for (name, title) in [
        (FOCUS, "Show PR state"),
        ("birch", "Open large diffs faster"),
        ("cedar", "Confirm file deletion"),
        ("alder", "Login redirect"),
        ("elm", "Retry failed setup"),
        ("fir", "Read settings from TOML"),
    ] {
        hub.update_workspace(&hub.find_workspace(name).unwrap(), |workspace| workspace.title = Title::tidied(title));
    }
    group(
        "timetable",
        &[
            ("willow", "Group overnight trains", false),
            ("pine", "Export to calendar", true),
            ("spruce", "Add route filters", false),
            ("ash", "Fix weekend schedules", false),
        ],
    );
    group(
        "handbook",
        &[
            ("beech", "Update shortcuts", false),
            ("holly", "Explain pairing", true),
            ("juniper", "Check links", true),
            ("yew", "Add a quickstart", false),
        ],
    );
    let mut merged = pull_requests::open();
    merged.pull_request.summary.said.state = PrState::Merged;
    hub.set_pull_request(&hub.find_workspace("fir").unwrap(), Some(&merged));
    let mut queued = pull_requests::open();
    queued.pull_request.summary.said.queue = Some(QueueState::Queued);
    hub.set_pull_request(&hub.find_workspace("spruce").unwrap(), Some(&queued));
    with_lines(hub)
}
