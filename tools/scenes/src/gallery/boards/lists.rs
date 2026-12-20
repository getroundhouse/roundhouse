use super::super::frame::{CHANGES, SIDEBAR};
use super::super::palette_screens::searchable;
use super::super::sidebar_screens::{DRAFT, expiring};
use super::super::worktree;
use super::common::SELECT;
use super::{Frame, Screen, Step, worlds};

const DRAFTED: Step = Step::Type(DRAFT);
const ALDER: Step = Step::Select("alder");
const ASPEN: Step = Step::Point("workspace-ws-4");
const CRATES: Step = Step::Click("all-folder-crates");
const PROTOCOL: Step = Step::Click("all-folder-crates/protocol");
const SRC: Step = Step::Click("all-folder-crates/protocol/src");
const MODEL: Step = Step::ViewFile(worktree::OPENED);
const PALETTE: Step = Step::Press("secondary-k");
const COMMANDS: Step = Step::Type("> new");
const QUERY: Step = Step::Type("sidebar");
const DOWN: Step = Step::Press("down");
const TRANSCRIPTS: Step = Step::Press("secondary-enter");
const PREVIEW: Step = Step::WaitFor("go-to-message");
const NEXT: Step = Step::Press("secondary-g");

const fn sidebar(name: &'static str, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(expiring), frame: SIDEBAR, steps }
}

const fn files(name: &'static str, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(worlds::diff), frame: CHANGES, steps }
}

const fn palette(name: &'static str, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(searchable), frame: Frame::Dialog, steps }
}

pub(super) const EXAMPLES: &[Screen] = &[
    super::common::page(
        "table-server-menu",
        super::worlds::tool_servers,
        &[
            SELECT,
            super::common::OPEN,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("settings-page-mcp"),
            Step::Point("mcp-more-linear"),
        ],
    ),
    sidebar("list-alder", &[SELECT, DRAFTED, ALDER, Step::MoveAway]),
    sidebar("list-archive", &[SELECT, DRAFTED, ALDER, ASPEN, Step::Point("archive-ws-4")]),
    sidebar("list-fold-project", &[SELECT, DRAFTED, ALDER, Step::Click("project-repo-1"), Step::MoveAway]),
    files("list-file", &[SELECT, Step::AllFiles, CRATES, PROTOCOL, SRC, MODEL, Step::MoveAway]),
    files(
        "list-file-hover",
        &[SELECT, Step::AllFiles, CRATES, PROTOCOL, SRC, MODEL, Step::Point("all-file-crates/protocol/src/client.rs")],
    ),
    files("list-folder-closed", &[SELECT, Step::AllFiles, CRATES, PROTOCOL, SRC, MODEL, SRC, Step::MoveAway]),
    files("list-change", &[SELECT, Step::Click("changes-layout"), Step::OpenFile(worktree::OPENED), Step::MoveAway]),
    palette("list-second-command", &[SELECT, PALETTE, COMMANDS, DOWN]),
    palette("list-next-group", &[SELECT, PALETTE, COMMANDS, DOWN, DOWN]),
    palette("list-search-action", &[SELECT, PALETTE, QUERY, Step::Press("up")]),
    palette("list-next-match", &[Step::ClientSeven, SELECT, PALETTE, QUERY, TRANSCRIPTS, PREVIEW, NEXT, PREVIEW]),
    palette("list-next-workspace", &[Step::ClientSeven, SELECT, PALETTE, QUERY, TRANSCRIPTS, PREVIEW, DOWN, PREVIEW]),
    palette(
        "list-next-workspace-match",
        &[Step::ClientSeven, SELECT, PALETTE, QUERY, TRANSCRIPTS, PREVIEW, DOWN, PREVIEW, NEXT, PREVIEW],
    ),
];
