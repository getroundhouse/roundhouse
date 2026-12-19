use look::Region;
use protocol::model::SessionStatus;
use spec_screens::{chats, mcp_output, question_chats, repeated_calls};

use super::browser_chats::{SCREENSHOT, browser_calls};
use super::frame::{CHAT, Frame, Part};
use super::image_chats::{
    AFTER_DRAWN, DIAGRAM_DRAWN, NOT_DRAWN_SHOWN, VIDEO_DRAWN, diagrammed, not_drawn, pointed, pointed_among_words,
    pointed_at_a_video, pointed_on_lines,
};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::{chat_with_a_server, chat_world, made_image, read_image, steered_thinking, thinking_streaming};
use super::{file_chats, tool_chats, typed_chats};

pub(crate) const TOOL_SCREENS: &[Screen] = &[
    Screen {
        name: "tool-repeated",
        hub: Some(|| chat_world(SessionStatus::Idle, repeated_calls::workspaces())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "tool-repeated-open",
        hub: Some(|| chat_world(SessionStatus::Idle, repeated_calls::workspaces())),
        frame: CHAT,
        steps: &[
            Step::Select(FOCUS),
            Step::Click(repeated_calls::GROUP),
            Step::Click(repeated_calls::MIDDLE),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "question-in-chat",
        hub: Some(|| chat_world(SessionStatus::Idle, question_chats::in_chat())),
        frame: Frame::Transcript(&[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "answered-in-chat",
        hub: Some(|| chat_world(SessionStatus::Idle, question_chats::answered_in_chat())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Click(question_chats::FAILED_CHECK), Step::MoveAway],
    },
    Screen {
        name: "questions-further-up",
        hub: Some(|| chat_world(SessionStatus::Running, question_chats::further_up())),
        frame: Frame::Transcript(&[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "question-answered",
        hub: Some(|| chat_world(SessionStatus::Idle, question_chats::answered())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "question-answered-opened",
        hub: Some(|| chat_world(SessionStatus::Idle, question_chats::answered())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open(question_chats::TWO_ASKED)],
    },
    Screen {
        name: "tool-commands",
        hub: Some(|| chat_world(SessionStatus::Idle, tool_chats::commands())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open(tool_chats::FORMAT_LINE), Step::Open(tool_chats::SEARCH_LINE)],
    },
    Screen {
        name: "tool-commands-ended",
        hub: Some(|| chat_world(SessionStatus::Idle, typed_chats::commands_that_ended())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open(typed_chats::BACKGROUND_LINE)],
    },
    Screen {
        name: "tool-files-typed",
        hub: Some(|| chat_world(SessionStatus::Idle, typed_chats::files_changed())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open(typed_chats::PATCH_LINE)],
    },
    Screen {
        name: "tool-patches",
        hub: Some(|| chat_world(SessionStatus::Idle, typed_chats::one_file_patches())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Click("calls/event/4/0"), Step::MoveAway],
    },
    Screen {
        name: "tool-search-typed",
        hub: Some(|| chat_world(SessionStatus::Idle, typed_chats::searched())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open(typed_chats::SEARCH_LINE), Step::Open(typed_chats::WEB_LINE)],
    },
    Screen {
        name: "finding",
        hub: Some(|| chat_world(SessionStatus::Idle, tool_chats::commands())),
        frame: Frame::Transcript(&[Part::Region(Region::FindBar)]),
        steps: &[Step::Select(FOCUS), Step::Find("fmt")],
    },
    Screen {
        name: "tool-mcp-matching",
        hub: Some(|| chat_world(SessionStatus::Idle, mcp_output::workspace())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Click(mcp_output::CALL), Step::MoveAway],
    },
    Screen {
        name: "tool-mcp-original",
        hub: Some(|| chat_world(SessionStatus::Idle, mcp_output::workspace())),
        frame: CHAT,
        steps: &[
            Step::Select(FOCUS),
            Step::Click(mcp_output::CALL),
            Step::Click("toggle-structured/event/3/0"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "tool-mcp-different",
        hub: Some(|| chat_world(SessionStatus::Idle, mcp_output::stations())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Click(mcp_output::CALL), Step::MoveAway],
    },
    Screen {
        name: "tool-mcp-folded",
        hub: Some(|| chat_world(SessionStatus::Idle, mcp_output::stations())),
        frame: CHAT,
        steps: &[
            Step::Select(FOCUS),
            Step::Click(mcp_output::CALL),
            Step::Click("toggle-structured/event/3/0"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "tool-any",
        hub: Some(|| chat_world(SessionStatus::Idle, tool_chats::any_tool())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Create issue")],
    },
    Screen {
        name: "tool-any-typed",
        hub: Some(|| chat_with_a_server(SessionStatus::Idle, typed_chats::mcp_tools())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Create issue")],
    },
    Screen {
        name: "tool-later-typed",
        hub: Some(|| chat_world(SessionStatus::Idle, typed_chats::later())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Schedule a prompt")],
    },
    Screen {
        name: "tool-files",
        hub: Some(|| chat_world(SessionStatus::Idle, file_chats::files())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Edit")],
    },
    Screen {
        name: "tool-edit-hovered",
        hub: Some(|| chat_world(SessionStatus::Idle, file_chats::files())),
        frame: Frame::Exactly(Part::Line("Edit"), &[]),
        steps: &[Step::Select(FOCUS), Step::Point("call/event/7/0")],
    },
    Screen {
        name: "tool-file-chip-hovered",
        hub: Some(|| chat_world(SessionStatus::Idle, file_chats::files())),
        frame: Frame::Around(Part::Line("Edit"), &[Part::Region(Region::EditPreview)]),
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id("call-file/event/7/0"), shows: Region::EditPreview.id() },
        ],
    },
    Screen {
        name: "tool-edit-preview",
        hub: Some(|| chat_world(SessionStatus::Idle, file_chats::files())),
        frame: Frame::Around(Part::Line("Edit"), &[Part::Region(Region::EditPreview)]),
        steps: &[Step::Select(FOCUS), Step::Hover { on: Target::Label("Edit"), shows: Region::EditPreview.id() }],
    },
    Screen {
        name: "tool-file-contents",
        hub: Some(|| chat_world(SessionStatus::Idle, file_chats::file_contents())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Read 10 lines"), Step::Open("Write 12 lines")],
    },
    Screen {
        name: "tool-read-image",
        hub: Some(read_image),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Read 1 image")],
    },
    Screen {
        name: "tool-made-image",
        hub: Some(made_image),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Make an image")],
    },
    Screen {
        name: "tool-search",
        hub: Some(|| chat_world(SessionStatus::Idle, file_chats::searches())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Search")],
    },
    Screen {
        name: "tool-failures",
        hub: Some(|| chat_world(SessionStatus::Idle, file_chats::failures())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Edit"), Step::Open("Search")],
    },
    Screen { name: "reply-image", hub: Some(pointed), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "reply-image-opened",
        hub: Some(pointed),
        frame: Frame::Dialog,
        // Once it's drawn from its tiles, which come from another thread.
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor(AFTER_DRAWN),
            Step::Click(AFTER_DRAWN),
            Step::WaitFor("opened-in-tiles"),
        ],
    },
    Screen {
        name: "reply-image-among-words",
        hub: Some(pointed_among_words),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen { name: "reply-images", hub: Some(pointed_on_lines), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "reply-video",
        hub: Some(pointed_at_a_video),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::WaitFor(VIDEO_DRAWN)],
    },
    Screen {
        name: "reply-diagram",
        hub: Some(diagrammed),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::WaitFor(DIAGRAM_DRAWN)],
    },
    Screen {
        name: "reply-diagram-not-drawn",
        hub: Some(not_drawn),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::WaitFor(NOT_DRAWN_SHOWN)],
    },
    Screen {
        name: "thinking",
        hub: Some(|| chat_world(SessionStatus::Idle, chats::thinking())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Thinking")],
    },
    Screen { name: "thinking-streaming", hub: Some(thinking_streaming), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen { name: "steered-thinking", hub: Some(steered_thinking), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "tool-web",
        hub: Some(|| chat_world(SessionStatus::Idle, tool_chats::web())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Search the web"), Step::Open("Fetch")],
    },
    Screen { name: "tool-browser", hub: Some(browser_calls), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "tool-browser-opened",
        hub: Some(browser_calls),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open(SCREENSHOT)],
    },
    Screen {
        name: "tool-advisor",
        hub: Some(|| chat_world(SessionStatus::Idle, tool_chats::advisor())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Ask the advisor")],
    },
];
