#![cfg(test)]

use look::Region;
use protocol::model::SessionStatus;

use super::frame::{CHAT, Frame, Part};
use super::image_chats::{
    AFTER_DRAWN, DIAGRAM_DRAWN, NOT_DRAWN_SHOWN, VIDEO_DRAWN, diagrammed, not_drawn, pointed, pointed_among_words,
    pointed_at_a_video, pointed_on_lines,
};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::typed_chats;
use super::worlds::{chat_with_a_server, chat_world, made_image, read_image, steered_thinking, thinking_streaming};
use super::{file_chats, tool_chats};
use spec_screens::{chats, question_chats};

pub(crate) const TOOL_SCREENS: &[Screen] = &[
    Screen {
        name: "question-answered",
        spec: "chats.md",
        world: Some(|| chat_world(SessionStatus::Idle, question_chats::answered())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "question-answered-opened",
        spec: "chats.md",
        world: Some(|| chat_world(SessionStatus::Idle, question_chats::answered())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open(question_chats::TWO_ASKED)],
    },
    Screen {
        name: "tool-commands",
        spec: "chats/tool-calls/commands.md, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, tool_chats::commands())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open(tool_chats::FORMAT_LINE), Step::Open(tool_chats::SEARCH_LINE)],
    },
    Screen {
        name: "tool-commands-ended",
        spec: "chats/tool-calls/commands.md#only-commands, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, typed_chats::commands_that_ended())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open(typed_chats::BACKGROUND_LINE)],
    },
    Screen {
        name: "tool-files-typed",
        spec: "chats/tool-calls.md#a-call-shows-what-the-agent-did-even-when-it-used-a-command-to-do-it, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, typed_chats::files_changed())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open(typed_chats::PATCH_LINE)],
    },
    Screen {
        name: "tool-patches",
        spec: "chats/tool-calls/file-calls.md#on-its-line, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, typed_chats::one_file_patches())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "tool-search-typed",
        spec: "chats/tool-calls.md#a-call-never-shows-what-roundhouse-doesn-t-know, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, typed_chats::searched())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open(typed_chats::SEARCH_LINE), Step::Open(typed_chats::WEB_LINE)],
    },
    Screen {
        name: "finding",
        spec: "chats.md",
        world: Some(|| chat_world(SessionStatus::Idle, tool_chats::commands())),
        frame: Frame::Transcript(&[Part::Region(Region::FindBar)]),
        steps: &[Step::Select(FOCUS), Step::Find("fmt")],
    },
    Screen {
        name: "tool-any",
        spec: "chats/tool-calls/other-tools.md, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, tool_chats::any_tool())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Create issue")],
    },
    Screen {
        name: "tool-any-typed",
        spec: "chats/tool-calls/other-tools.md#only-these-calls, unconfirmed",
        world: Some(|| chat_with_a_server(SessionStatus::Idle, typed_chats::mcp_tools())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Create issue")],
    },
    Screen {
        name: "tool-later-typed",
        spec: "chats/tool-calls/other-tools.md#only-these-calls, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, typed_chats::later())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Schedule a prompt")],
    },
    Screen {
        name: "tool-files",
        spec: "chats/tool-calls/file-calls.md, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, file_chats::files())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Edit")],
    },
    Screen {
        name: "tool-edit-preview",
        spec: "chats/tool-calls/file-calls.md, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, file_chats::files())),
        // The preview reaches past the chat, over the sidebar of changes.
        frame: Frame::Around(Part::Line("Edit"), &[Part::Region(Region::EditPreview)]),
        steps: &[Step::Select(FOCUS), Step::Hover { on: Target::Label("Edit"), shows: Region::EditPreview.id() }],
    },
    Screen {
        name: "tool-file-contents",
        spec: "chats/tool-calls/file-calls.md#opened, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, file_chats::file_contents())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Read 10 lines"), Step::Open("Write 12 lines")],
    },
    Screen {
        name: "tool-read-image",
        spec: "chats/tool-calls/image-calls.md#opened, unconfirmed",
        world: Some(read_image),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Read 1 image")],
    },
    Screen {
        name: "tool-made-image",
        spec: "chats/tool-calls/image-calls.md, unconfirmed",
        world: Some(made_image),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Make an image")],
    },
    Screen {
        name: "tool-search",
        spec: "chats/tool-calls/searches.md, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, file_chats::searches())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Search")],
    },
    Screen {
        name: "tool-failures",
        spec: "chats/tool-calls.md, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, file_chats::failures())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Edit"), Step::Open("Search")],
    },
    Screen { name: "reply-image", spec: "chats.md", world: Some(pointed), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "reply-image-opened",
        spec: "chats.md",
        world: Some(pointed),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::WaitFor(AFTER_DRAWN), Step::Click(AFTER_DRAWN)],
    },
    Screen {
        name: "reply-image-among-words",
        spec: "chats.md",
        world: Some(pointed_among_words),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "reply-images",
        spec: "chats.md",
        world: Some(pointed_on_lines),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "reply-video",
        spec: "chats.md",
        world: Some(pointed_at_a_video),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::WaitFor(VIDEO_DRAWN)],
    },
    Screen {
        name: "reply-diagram",
        spec: "chats.md",
        world: Some(diagrammed),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::WaitFor(DIAGRAM_DRAWN)],
    },
    Screen {
        name: "reply-diagram-not-drawn",
        spec: "chats.md",
        world: Some(not_drawn),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::WaitFor(NOT_DRAWN_SHOWN)],
    },
    Screen {
        name: "thinking",
        spec: "chats/thinking.md, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, chats::thinking())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Thinking")],
    },
    Screen {
        name: "thinking-streaming",
        spec: "chats.md",
        world: Some(thinking_streaming),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "steered-thinking",
        spec: "chats.md",
        world: Some(steered_thinking),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "tool-web",
        spec: "chats/tool-calls/web-calls.md, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, tool_chats::web())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Search the web"), Step::Open("Fetch")],
    },
    Screen {
        name: "tool-advisor",
        spec: "chats/tool-calls/advisor-calls.md, unconfirmed",
        world: Some(|| chat_world(SessionStatus::Idle, tool_chats::advisor())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Ask the advisor")],
    },
];
