use desktop::dictating::{DELETE, DELETE_RECORDINGS, RETRY, STATUS};

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::conversation;

const VOICE: Step = Step::Click("settings-page-voice");

const DICTATION: Step = Step::Click("settings-dictation");
const ON: Step = Step::ClickItem("On");
const OFF: Step = Step::ClickItem("Off");

const RECORDINGS_BYTES: u64 = 2_640_000_000;

pub(crate) const SCREENS: &[Screen] = &[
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
