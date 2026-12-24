use desktop::dictating::{DELETE, DELETE_RECORDINGS, RETRY, STATUS};
use protocol::fixtures::claude_default;
use protocol::model::AccountId;
use test_hub::{HOUR_MS, TestHub};

use super::frame::{Frame, SIDEBAR};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::{accounts, automatic, conversation, none_found, reserves, updates_itself};

const FIND: &str = "secondary-f";

const AGENTS: Step = Step::Click("settings-page-agents");

const VOICE: Step = Step::Click("settings-page-voice");

const DICTATION: Step = Step::Click("settings-dictation");
const ON: Step = Step::ClickItem("On");
const OFF: Step = Step::ClickItem("Off");

const RECORDINGS_BYTES: u64 = 2_640_000_000;

const TOKEN: &str = "a-made-up-token";

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "plan-menu",
        hub: Some(super::worlds::plan_login),
        frame: Frame::Layout,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("codex"),
            Step::WaitFor("preferences"),
        ],
    },
    Screen {
        name: "plan-connect",
        hub: Some(super::worlds::plan_login),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("codex"),
            Step::WaitFor("local-installation"),
            Step::Click("accounts-connect"),
            Step::WaitFor("accounts-panel"),
            Step::Point("settings-page-agents"),
        ],
    },
    Screen {
        name: "plan-connected",
        hub: Some(super::worlds::with_plan),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("codex"),
            Step::WaitFor("local-installation"),
        ],
    },
    Screen {
        name: "plan-options",
        hub: Some(super::worlds::with_plan),
        frame: Frame::Layout,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("codex"),
            Step::Click("preferences"),
            Step::WaitFor("codex-apps"),
        ],
    },
    Screen {
        name: "plan-renew",
        hub: Some(super::worlds::with_plan),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("codex"),
            Step::Click("renew"),
            Step::WaitFor("accounts-panel"),
            Step::Point("settings-page-agents"),
        ],
    },
    Screen {
        name: "plan-usage",
        hub: Some(super::worlds::plan_usage),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::Hover { on: Target::Id("context"), shows: "account" }],
    },
    Screen {
        name: "settings-sidebar-narrow",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[
            Step::Select(FOCUS),
            Step::LeftSidebarWidth(gpui_kit::px(220.0)),
            Step::OnAPairedHub("Studio"),
            Step::OpenSettings,
        ],
    },
    Screen {
        name: "settings-updates",
        hub: Some(super::worlds::scenarios::device),
        frame: Frame::Layout,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::Click("version"),
            Step::UpToDate,
            Step::UpdateChannel(desktop::updates::Channel::Stable, false),
            Step::WaitFor("release-channel"),
        ],
    },
    Screen {
        name: "settings-hub-updates",
        hub: Some(updates_itself),
        frame: Frame::Layout,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OnAPairedHub("Mac Studio"),
            Step::OpenSettings,
            Step::Click("settings-page-hub-updates"),
            Step::WaitFor("Update automatically"),
            Step::WaitFor("release-channel"),
        ],
    },
    Screen {
        name: "settings-hub-general",
        hub: Some(updates_itself),
        frame: Frame::Layout,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-hub-general"),
            Step::WaitFor("Keep computer awake while agents are working"),
        ],
    },
    Screen {
        name: "settings-search",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, Step::Press(FIND), Step::Type("sound")],
    },
    Screen {
        name: "settings-nothing-found",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, Step::Press(FIND), Step::Type("zebra")],
    },
    Screen {
        name: "settings-agents",
        hub: Some(accounts),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS],
    },
    Screen {
        name: "settings-agents-default-picker",
        hub: Some(accounts),
        frame: Frame::Layout,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("preferences"),
            Step::WaitFor("skip-checks"),
            Step::Click("account-default-claude"),
        ],
    },
    Screen {
        name: "settings-agents-automatic",
        hub: Some(automatic),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS],
    },
    Screen {
        name: "settings-agents-default-ended",
        hub: Some(default_ended),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS],
    },
    Screen {
        name: "settings-agents-none-found",
        hub: Some(none_found),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS],
    },
    Screen {
        name: "settings-agents-connecting",
        hub: Some(none_found),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("accounts-connect"),
            Step::Type(TOKEN),
            Step::Click("accounts-name"),
            Step::Type("Build machines"),
        ],
    },
    Screen {
        name: "settings-agents-menu",
        hub: Some(accounts),
        frame: Frame::Layout,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("preferences"),
            Step::WaitFor("skip-checks"),
        ],
    },
    Screen {
        name: "settings-agents-disconnect",
        hub: Some(accounts),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("account-claude-login-0002"),
            Step::Click("disconnect"),
            Step::WaitFor("disconnect-agent-account-act"),
        ],
    },
    Screen {
        name: "settings-agents-card",
        hub: Some(accounts),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS, Step::Click("account-claude-login-0001")],
    },
    Screen {
        name: "settings-agents-renewing",
        hub: Some(accounts),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("account-claude-login-0002"),
            Step::Click("renew"),
            Step::Type(TOKEN),
        ],
    },
    Screen {
        name: "settings-agents-reserving",
        hub: Some(reserves),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("account-claude-login-0001"),
            Step::Click("reserve"),
            Step::WaitFor("reserve-panel"),
        ],
    },
    Screen {
        name: "settings-agents-in-reserve",
        hub: Some(reserves),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS, Step::Click("account-claude-login-0002")],
    },
    Screen {
        name: "settings-voice",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, VOICE, Step::WaitFor("settings-speech-speed")],
    },
    Screen {
        name: "settings-voice-failed",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::FailVoiceDownload,
            Step::OpenSettings,
            VOICE,
            Step::ScrollToTheEnd("settings-body"),
            Step::WaitFor(desktop::conversing::SPEECH_RETRY),
        ],
    },
    Screen {
        name: "settings-dictation-downloading",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::StallDictationDownload,
            Step::OpenSettings,
            VOICE,
            DICTATION,
            ON,
            Step::WaitFor(STATUS),
        ],
    },
    Screen {
        name: "settings-dictation-kept",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::DictationModelHere,
            Step::OpenSettings,
            VOICE,
            DICTATION,
            OFF,
            Step::WaitFor(DELETE),
        ],
    },
    Screen {
        name: "settings-dictation-ready",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::DictationModelHere,
            Step::OpenSettings,
            VOICE,
            DICTATION,
            ON,
            Step::WaitFor(DELETE),
        ],
    },
    Screen {
        name: "settings-dictation-failed",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::FailDictationDownload,
            Step::OpenSettings,
            VOICE,
            DICTATION,
            ON,
            Step::WaitFor(RETRY),
        ],
    },
    Screen {
        name: "settings-recordings",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::KeepRecordings { taking_bytes: RECORDINGS_BYTES },
            Step::OpenSettings,
            VOICE,
            Step::ScrollToTheEnd("settings-body"),
            Step::WaitFor(DELETE_RECORDINGS),
        ],
    },
    Screen {
        name: "settings-recordings-deleting",
        hub: Some(conversation),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::KeepRecordings { taking_bytes: RECORDINGS_BYTES },
            Step::OpenSettings,
            VOICE,
            Step::ScrollToTheEnd("settings-body"),
            Step::Click(DELETE_RECORDINGS),
            Step::WaitFor("recordings-delete-act"),
        ],
    },
];

/// The side project was chosen four days ago, while its login worked, and its login ended a day after.
fn default_ended() -> TestHub {
    let hub = accounts();
    let now = hub.clock().now_ms();
    hub.clock().set(now - 4 * 24 * HOUR_MS);
    hub.accounts().set_default(&claude_default(&AccountId::from("claude-login-0003")));
    hub.clock().set(now);
    hub
}
