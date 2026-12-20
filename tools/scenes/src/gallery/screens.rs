use look::Region;
use protocol::client::ClientRequest;
use protocol::model::SessionStatus;
use spec_screens::{chats, question_chats};
use test_hub::TestHub;

use super::frame::{
    CHAT, COMPOSER, COMPOSER_MENU, Frame, OUTLINE, Part, QUESTION, QUEUE, QUEUE_OVER_A_QUESTION, SIDEBAR, SIDEBAR_MENU,
    TABS, TABS_MENU, TURN_CARD,
};
use super::steps::{Screen, Step, Target};
use super::worlds::{
    archiving, attachments, chat_tabs, chat_world, closed_chats, conversation, directed, followed_pull_request,
    following_pull_request, news_queued_during_an_approval, planning, queue_held, queued, queued_compaction,
    setup_failed, steered, streaming, titled, unread, unread_titled, waiting_on_checks, waiting_on_stacks, with_lines,
    working_background,
};
use super::{long_chats, pictures};

/// The workspace a screen selects, in the first repository, below the ones the sidebar always has.
pub const FOCUS: &str = "aspen";

/// One of each way a row can stand that has something to fix, beside those allowed.
const PERMISSIONS: &[(desktop::Permission, desktop::Standing)] = &[
    (desktop::Permission::Notifications, desktop::Standing::Allowed),
    (desktop::Permission::FullDiskAccess, desktop::Standing::Off),
    (desktop::Permission::ScreenRecording, desktop::Standing::Off),
    (desktop::Permission::Microphone, desktop::Standing::Allowed),
    (desktop::Permission::InputMonitoring, desktop::Standing::NotAsked),
    (desktop::Permission::Accessibility, desktop::Standing::Allowed),
];

const NEW_WORKSPACE_PROMPT: &str = "When the sidebar is narrow, the PR badge runs over the workspace's name. Let the name \
                                    shrink and end in an ellipsis, and keep the badge at its own width.";

const HUB_LOG: &str = "INFO hub: listening\nWARN layout: row fir overflows by 4 px\n";

const fn chat(name: &'static str, hub: fn() -> TestHub) -> Screen {
    Screen { name, hub: Some(hub), frame: CHAT, steps: &[Step::Select(FOCUS)] }
}

pub(crate) const SCREENS: &[Screen] = &[
    Screen { name: "first-run", hub: Some(TestHub::new), frame: Frame::Layout, steps: &[] },
    Screen {
        name: "setup-failed",
        hub: Some(setup_failed),
        frame: Frame::Around(Part::Region(Region::SetupLog), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS), Step::OpenSetupLog],
    },
    Screen { name: "conversation", hub: Some(conversation), frame: Frame::Layout, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "turn-card",
        hub: Some(conversation),
        frame: TURN_CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id(chats::FINISHED_TURN_END), shows: Region::TurnCard.id() },
        ],
    },
    Screen {
        name: "turn-card-midnight",
        hub: Some(conversation_past_midnight),
        frame: TURN_CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id(chats::FINISHED_TURN_END), shows: Region::TurnCard.id() },
        ],
    },
    Screen { name: "streaming", hub: Some(streaming), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "attachments",
        hub: Some(attachments),
        frame: Frame::Transcript(&[Part::Region(Region::Composer)]),
        steps: &[
            Step::Select(FOCUS),
            Step::PasteImage(pictures::terminal),
            Step::PasteFile("hub.log", HUB_LOG),
            Step::Type("And it happens here too"),
        ],
    },
    Screen {
        name: "attachment-opened",
        hub: Some(attachments),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("picture/attachment/shot-1"), Step::WaitFor("opened-in-tiles")],
    },
    Screen {
        name: "background",
        hub: Some(|| chat_world(SessionStatus::Background, chats::background())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen { name: "working-background", hub: Some(working_background), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "waiting-on-pull-request",
        hub: Some(waiting_on_checks),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen { name: "waiting-on-stacks", hub: Some(waiting_on_stacks), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    chat("started-chat", super::worlds::chat_start),
    chat("answering-a-proposal", || super::worlds::workspace_start(test_hub::answers::answering)),
    Screen {
        name: "queued-proposal-reply",
        hub: Some(|| super::worlds::workspace_start(test_hub::answers::queued_reply)),
        frame: QUEUE,
        steps: &[Step::Select(FOCUS)],
    },
    chat("answered-a-proposal", || super::worlds::workspace_start(test_hub::answers::answered)),
    chat("changing-chats", || super::worlds::workspace_start(test_hub::starts::changing_chats)),
    chat("changing-workspaces", || super::worlds::workspace_start(test_hub::starts::changing_workspaces)),
    chat("message-chat", || super::worlds::workspace_start(test_hub::starts::messaging)),
    chat("following-chat", || super::worlds::workspace_start(test_hub::starts::following_chat)),
    chat("stopped-turn", || super::worlds::workspace_start(test_hub::starts::stopped_turn)),
    chat("stopped-following-chat", || super::worlds::workspace_start(test_hub::starts::stopped_following_chat)),
    chat("starting-workspace", || super::worlds::workspace_start(test_hub::starts::starting)),
    chat("started-workspace", || super::worlds::workspace_start(test_hub::starts::delivered)),
    chat("workspace-start-chat-closed", || super::worlds::workspace_start(test_hub::starts::closed)),
    chat("workspace-not-created", || super::worlds::workspace_start(test_hub::starts::not_made)),
    Screen {
        name: "queued-workspace-start",
        hub: Some(super::worlds::start_queued),
        frame: QUEUE_OVER_A_QUESTION,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "following-pull-request",
        hub: Some(following_pull_request),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "followed-pull-request",
        hub: Some(followed_pull_request),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen { name: "prompts-from-a-chat", hub: Some(directed), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "question",
        hub: Some(|| chat_world(SessionStatus::WaitingApproval, question_chats::question())),
        frame: QUESTION,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "questions",
        hub: Some(|| chat_world(SessionStatus::WaitingApproval, question_chats::questions())),
        frame: QUESTION,
        steps: &[
            Step::Select(FOCUS),
            // Answers the first question, which brings up the second.
            Step::Click("question-answer-0"),
            Step::Click("question-answer-0"),
            Step::Click("question-answer-1"),
            Step::Click("question-other"),
            Step::Type("Only while it's open"),
        ],
    },
    Screen { name: "steered", hub: Some(steered), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "queued",
        hub: Some(queued),
        frame: QUEUE,
        steps: &[Step::Select(FOCUS), Step::Hover { on: Target::Id("queued-queued-2"), shows: "edit-queued-queued-2" }],
    },
    Screen { name: "queued-compaction", hub: Some(queued_compaction), frame: QUEUE, steps: &[Step::Select(FOCUS)] },
    Screen { name: "queue-held", hub: Some(queue_held), frame: QUEUE, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "queued-follow-news",
        hub: Some(news_queued_during_an_approval),
        frame: QUEUE_OVER_A_QUESTION,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "outline",
        hub: Some(|| chat_world(SessionStatus::Idle, long_chats::many_turns())),
        frame: OUTLINE,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id(Region::Outline.id()), shows: "outline-list" },
            Step::Click(long_chats::FOURTEENTH_PROMPT),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "outline-list",
        hub: Some(|| chat_world(SessionStatus::Idle, long_chats::many_turns())),
        frame: OUTLINE,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id(Region::Outline.id()), shows: "outline-list" },
            Step::Click(long_chats::FOURTEENTH_PROMPT),
            Step::MoveAway,
            Step::Hover { on: Target::Id(Region::Outline.id()), shows: "outline-list" },
        ],
    },
    Screen {
        name: "latest-button",
        hub: Some(|| chat_world(SessionStatus::Idle, long_chats::many_turns())),
        frame: Frame::Around(Part::Region(Region::LatestButton), &[Part::Region(Region::Composer)]),
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id(Region::Outline.id()), shows: "outline-list" },
            Step::Click(long_chats::FOURTEENTH_PROMPT),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "plan-mode",
        hub: Some(planning),
        frame: COMPOSER,
        steps: &[Step::Select(FOCUS), Step::Type("Plan how a workspace's row shows its pull request")],
    },
    Screen {
        name: "model-picker",
        hub: Some(super::worlds::with_all_agents),
        frame: Frame::Around(Part::Region(Region::Composer), &[Part::CodeBlock, Part::Region(Region::AgentPicker)]),
        steps: &[Step::Select(FOCUS), Step::Click("model-picker")],
    },
    Screen {
        name: "composer-menu",
        hub: Some(conversation),
        frame: COMPOSER_MENU,
        steps: &[Step::Select(FOCUS), Step::Click("add")],
    },
    Screen {
        name: "composer-menu-planning",
        hub: Some(planning),
        frame: COMPOSER_MENU,
        steps: &[Step::Select(FOCUS), Step::Click("add")],
    },
    Screen { name: "chat-tabs", hub: Some(chat_tabs), frame: TABS, steps: &[Step::Select(FOCUS), Step::HoverTab(1)] },
    Screen {
        name: "closed-chats",
        hub: Some(closed_chats),
        frame: TABS_MENU,
        steps: &[Step::Select(FOCUS), Step::Click("closed-chats"), Step::MoveAway],
    },
    Screen { name: "unread", hub: Some(|| with_lines(unread())), frame: SIDEBAR, steps: &[Step::Select(FOCUS)] },
    Screen { name: "unread-tab", hub: Some(unread), frame: TABS, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "sidebar-hidden",
        hub: Some(conversation),
        // The pointer is left on the workspace's name, which has nothing to show for it, rather than on the button.
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::Click("toggle-sidebar"), Step::Point("workspace-title")],
    },
    Screen {
        name: "home",
        hub: Some(|| with_lines(titled())),
        frame: Frame::Exactly(Part::Region(Region::Home), &[]),
        steps: &[Step::Select(FOCUS), Step::Click("home")],
    },
    Screen {
        name: "workspace-menu",
        hub: Some(unread_titled),
        // The screen's own workspace, the fourth, whose other chat has a reply nobody has read.
        frame: SIDEBAR_MENU,
        steps: &[Step::Select(FOCUS), Step::RightClick("workspace-ws-4")],
    },
    Screen {
        name: "chat-menu",
        hub: Some(unread),
        // The tab of the screen's other chat, the seventh made, which has a reply nobody has read.
        frame: TABS_MENU,
        steps: &[Step::Select(FOCUS), Step::RightClick("chat-chat-7")],
    },
    Screen {
        name: "archive-button",
        hub: Some(|| with_lines(conversation())),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Point("workspace-ws-1")],
    },
    Screen {
        name: "archiving",
        // Its record says it's being archived, which its row draws whichever app asked, with the pointer away from it.
        hub: Some(|| with_lines(archiving())),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "drafts",
        hub: Some(|| with_lines(conversation())),
        // Each workspace is shown to type in its composer, then left for the screen's workspace.
        frame: SIDEBAR,
        steps: &[
            Step::Select("alder"),
            Step::Type("Keep the badge at its own width"),
            Step::Select("birch"),
            Step::Type("And in Home"),
            Step::Select(FOCUS),
            Step::Point("workspace-ws-1"),
        ],
    },
    Screen {
        name: "rename",
        hub: Some(titled),
        // The screen's own workspace is the fourth.
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::RightClick("workspace-ws-4"), Step::ClickItem("Rename…")],
    },
    Screen {
        name: "regenerating-title",
        hub: Some(regenerating_title),
        frame: Frame::Exactly(Part::Region(Region::Header), &[]),
        steps: &[Step::Select(FOCUS), Step::Click("regenerate-title"), Step::MoveAway],
    },
    Screen {
        name: "new-workspace",
        hub: Some(|| super::worlds::with_opus_draft(titled())),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("new-in-repo-1")],
    },
    Screen {
        name: "new-workspace-link",
        hub: Some(|| super::worlds::with_opus_draft(titled())),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("new-in-repo-1"),
            Step::Type("Check roundhouse://workspace/ws-1 for tests we can reuse."),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "new-workspace-written",
        hub: Some(titled),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("new-in-repo-1"),
            Step::Click("new-workspace-model"),
            Step::ClickItem("Opus"),
            Step::Click("new-workspace-model"),
            Step::ClickItem("Extra high"),
            Step::PasteImage(badge_to_paste),
            Step::Type(NEW_WORKSPACE_PROMPT),
        ],
    },
    Screen {
        name: "new-workspace-planning",
        hub: Some(|| super::worlds::with_opus_draft(titled())),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("new-in-repo-1"),
            Step::Click("new-workspace-add"),
            Step::ClickItem("Plan mode"),
            Step::MoveAway,
            Step::Type("Plan how the sidebar shows a workspace's pull request"),
        ],
    },
    Screen {
        name: "settings",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings],
    },
    Screen {
        name: "settings-notifications",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, Step::Click("settings-page-notifications")],
    },
    Screen {
        name: "settings-permissions",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::Permissions(PERMISSIONS),
            Step::OpenSettings,
            Step::Click("settings-page-permissions"),
        ],
    },
];

fn conversation_past_midnight() -> TestHub {
    let hub = conversation();
    hub.last_turn_past_midnight();
    hub
}

fn regenerating_title() -> TestHub {
    let hub = titled();
    hub.wire().hold_forever(|req| matches!(req, ClientRequest::WorkspaceRegenerateTitle(_)));
    hub
}

fn badge_to_paste() -> Vec<u8> {
    pictures::badge(450, true)
}
