use client_core::OlderSide;
use desktop::updates::{Download, Kind};
use gpui_kit::Pixels;
use protocol::client::startup::StartupFailure;
use test_hub::TestHub;

use super::frame::Frame;
use crate::support::Cells;

pub(crate) struct Screen {
    /// A scene name. The app gallery also uses it for the file name when it checks the picture.
    pub(crate) name: &'static str,
    /// `None` is no hub at all.
    pub(crate) hub: Option<fn() -> TestHub>,
    pub(crate) frame: Frame,
    pub(crate) steps: &'static [Step],
}

/// Each is done once the one before it has finished.
pub enum Step {
    WindowWidth(Pixels),
    LeftSidebarWidth(Pixels),
    /// Waits for its chat, its diff and its pull request to load.
    Select(&'static str),
    /// Opens this file from the sidebar of changes, and waits for the file tab to show it.
    OpenFile(&'static str),
    /// Starts a comment on this line of the open file's new side, as the line's add button would.
    StartComment(u32),
    SelectSource(std::ops::RangeInclusive<u32>),
    CommentLines {
        from: (protocol::model::DiffSide, u32),
        to: (protocol::model::DiffSide, u32),
        dragging: bool,
    },
    /// Waits for All files to list them.
    AllFiles,
    /// Opens this file from All files, and waits as `FileShown` does.
    ViewFile(&'static str),
    /// Waits for the file tab to show this file as the worktree has it: its lines, its image or its video. An edit's
    /// filename leads there only once its diff is found to have nothing in it.
    FileShown(&'static str),
    /// Such as what's in a folder that's read when it opens.
    WaitFor(&'static str),
    /// Scrolls the element with this ID to its end, for what's below the window's bottom. Waits for its scrollbar to
    /// fade.
    ScrollToTheEnd(&'static str),
    /// Turns the wheel this far down over the element with this ID, for what moves under it without a scrollbar,
    /// such as an image.
    WheelDown(&'static str, Pixels),
    OpenSetupLog,
    /// Opens the menu beside the most recent image available for rollback.
    OpenBuildActions,
    OpenProvider(&'static str),
    Click(&'static str),
    AddProject,
    PickFolder(&'static str),
    /// Supply a folder check or an intermediate reply without doing any filesystem work.
    Project(
        fn(
            &mut client_core::add_project::AddProject,
            &mut std::collections::HashMap<String, protocol::client::records::ProjectFolder>,
        ),
    ),
    CloneFolder {
        managed: bool,
        path: &'static str,
    },
    RestPointer(&'static str),
    /// Clicks a file chip at the start of a reply.
    FollowFile(&'static str),
    /// Changes the live hub. Use `WaitFor` to wait for the change to reach the window.
    ChangeHub(fn(&TestHub)),
    /// Revises the shown proposal live on the hub, so the proposal tab updates over the real hub feed.
    ProposalRevised(fn(&TestHub)),
    /// Moves the pointer away, so the picture shows what's open rather than what's under the pointer.
    MoveAway,
    /// Moves the pointer over the tab of the open chat at this position in the workspace showing, and leaves it there.
    HoverTab(usize),
    /// Moves the pointer over the element with this ID, and leaves it there, for what shows only under the pointer.
    Point(&'static str),
    /// Presses the element with this ID and drags it this far down from where it was pressed, and holds it there, as
    /// partway through a drag.
    Drag(&'static str, Pixels),
    Type(&'static str),
    /// Such as Add project's search.
    FinishLift,
    WaitOutTyping,
    /// Shows the app as if on a paired hub, for what it offers on one.
    OnAPairedHub(&'static str),
    /// Presses these keys, written as GPUI writes them, such as `secondary-f` for `Cmd-F` on a Mac.
    Press(&'static str),
    /// Waits for the element with the ID `shows`, such as its tooltip.
    Hover {
        on: Target,
        shows: &'static str,
    },
    /// Dictates `said` through its real recording attachment, and waits for `shows`.
    Dictate {
        with: DictateWith,
        said: &'static str,
        shows: &'static str,
    },
    /// Half of a made-up model is here, and the server sends none of the rest, so the download gets no further.
    StallDictationDownload,
    /// All of a made-up model is here, so dictation is ready at once.
    DictationModelHere,
    /// The first microphone is the system default.
    Microphones(&'static [&'static str]),
    /// Turns Keep recordings on, with recordings kept that take this many bytes.
    KeepRecordings {
        taking_bytes: u64,
    },
    /// The server doesn't have the model, so turning dictation on fails.
    FailDictationDownload,
    /// Readies conversation mode with stand-ins for the model and the voice, so it starts at once.
    ConversationReady,
    /// Readies speech with a voice that says nothing, so what's read aloud is still being read when the picture's
    /// taken.
    SpeechReadySilently,
    /// The server sends 40% of the voice's files and then nothing more.
    StallVoiceDownload,
    /// The server doesn't have the voice's files.
    FailVoiceDownload,
    /// Waits for the composer to take it.
    PasteImage(fn() -> Vec<u8>),
    /// Pastes a file with this name and text. Waits for the composer to take it.
    PasteFile(&'static str, &'static str),
    /// Waits for what it asks.
    AskToFinish,
    RightClick(&'static str),
    ClickItem(&'static str),
    /// Moves the pointer over the item with this label in the menu that's open, and leaves it there.
    PointItem(&'static str),
    /// Shows this version as ready, as if an update had come.
    UpdateReady(&'static str),
    UpdateChannel(desktop::updates::Channel, bool),
    PreparingRestart,
    /// Keep the app in the menu bar without adding an item to the machine running the gallery.
    KeepInMenuBar,
    QuitFromMenuBar,
    Quit,
    Connecting(desktop::app::ConnectionStage, Option<&'static str>),
    /// The hub says its update has got to this percentage, which is 0 before it knows, after an app update that
    /// installed this version.
    HubUpdated(u8, Option<&'static str>),
    HubDidntStart(fn() -> StartupFailure),
    Offline,
    /// Shows an update problem of this kind, with this detail for when the pointer rests on it.
    UpdateProblem(Kind, &'static str),
    UpdateChecking,
    UpdateDownload(Download),
    UpToDate,
    /// A paired hub shares no protocol version with the app, with which side is older.
    AcrossABreak(fn() -> OlderSide),
    /// The hub is stopped as Stop Hub leaves it, and the app tries it again without starting it.
    HubStopped,
    /// The hub's service is installed and stopped, as Try again finds it once someone has installed one.
    ServiceStopped,
    /// The system's credential store didn't give the app its key, saying this, so it can't reach this computer's hub.
    NoKey(&'static str),
    /// Chooses About Roundhouse, as from the Help menu.
    About,
    OpenSettings,
    /// The app reads them again as it does when its window comes in front, which a headless window can't.
    Permissions(&'static [(desktop::Permission, desktop::Standing)]),
    /// Clicks the line in the chat with this label, the first if there are several, then has the chat go back to its
    /// end and moves the pointer away, so the picture shows what it opened to.
    Open(&'static str),
    /// Finds in the chat, or in the file's lines while they show, and waits for every match to be counted and the
    /// first to be shown.
    Find(&'static str),
    /// The agent writes the file at this path whole, as this, and the file tab reads it again, as at a turn's end.
    FileChanged(&'static str, fn() -> String),
    /// The file at this path can't be written to, so a save of it is refused.
    FileReadOnly(&'static str),
    /// Waits for what it selected to show.
    SelectInTerminal {
        from: Cells,
        to: Cells,
    },
    /// Names of paired remote hubs written to `settings.json` before the window opens.
    SavedHubs(&'static [&'static str]),
    /// A local build with the note given at launch.
    Checkout(&'static str),
}

pub enum DictateWith {
    Microphone,
    Keys,
}

/// A line in the chat is found by the label it gives assistive apps, since its ID is made from data the screen can't
/// know.
#[derive(Clone, Copy)]
pub enum Target {
    Id(&'static str),
    Label(&'static str),
}

/// Frames a second, as a display draws them.
pub const FPS: u32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Frames(pub u32);

/// Made ready as a screen is.
pub struct Clip {
    /// The clip's name, which is also its folder's name.
    pub name: &'static str,
    pub hub: fn() -> TestHub,
    pub steps: &'static [Step],
    pub shots: &'static [Shot],
}

/// Something that happens in a clip. What's done between two frames shows first in the frame after, so a clip holds
/// for a frame or more after each.
pub enum Shot {
    /// This many frames, with nothing done.
    Hold(Frames),
    /// Down between two frames, and up a few frames later, as a person's keys are. A clip that ends sooner ends with
    /// them down.
    Press(&'static str),
    /// A click in the middle of what's drawn as this, between two frames: the pointer moves there, and its button goes
    /// down and comes up, as a quick click does.
    Click(Target),
    /// The pointer moved onto the middle of what's drawn as this, between two frames, and left there.
    Point(Target),
    /// Down this far, or up for less than nothing, a share in each of these frames, as a trackpad's swipe does.
    Scroll { over: Target, down: Pixels, frames: Frames },
    /// This typed where focus is, a character every few frames, as a quick typist does.
    Type(&'static str),
}
