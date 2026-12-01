//! What a gallery screen is: what the hub holds, and the steps to take in the app before its picture is taken. And
//! what a clip is: the same, and then what happens in it, a frame at a time.

#![cfg(test)]

use desktop::updates::Kind;
use gpui_kit::Pixels;

use super::frame::Frame;
use crate::support::Cells;
use client_core::OlderSide;
use client_core::fake_hub::World;

pub(crate) struct Screen {
    /// Also the image's file name.
    pub(crate) name: &'static str,
    /// The spec's file for the area it's about, in `docs/spec/`, which shows it beside the rules it goes with.
    pub(crate) spec: &'static str,
    /// What the hub holds. `None` is no hub at all.
    pub(crate) world: Option<fn() -> World>,
    /// What part of the window its picture shows.
    pub(crate) frame: Frame,
    pub(crate) steps: &'static [Step],
}

/// Something to do in the app once it has connected, each done once the one before it has finished.
pub(crate) enum Step {
    /// Selects the workspace with this name, and waits for its chat, its diff and its pull request to load.
    Select(&'static str),
    /// Clicks this file in the sidebar of changes, and waits for the file tab to show it.
    OpenFile(&'static str),
    /// Starts a comment on this line of the open file's new side, as the line's add button would.
    StartComment(u32),
    /// Shows All files in the sidebar of changes, and waits for it to list them.
    AllFiles,
    /// Clicks this file in All files, and waits for the file tab to show its lines, or its image.
    ViewFile(&'static str),
    /// Waits for the element with this ID to be drawn, such as what's in a folder that's read when it opens.
    WaitFor(&'static str),
    /// Scrolls the element with this ID as far down as it goes, for what's below the window's bottom, and waits for its
    /// scrollbar to fade.
    ScrollToTheEnd(&'static str),
    OpenSetupLog,
    /// Presses a button, such as one that opens a menu.
    Click(&'static str),
    /// Gives the proposal tab its proposal's record as this world holds it, as the hub's feed would once the agent had
    /// revised it, since a screen's hub holds one world from start to finish.
    ProposalRevised(fn() -> World),
    /// Moves the pointer somewhere with no hover of its own, so the picture shows what's open rather than what's
    /// under the pointer.
    MoveAway,
    /// Moves the pointer over the tab of the open chat at this position in the workspace showing, and leaves it there.
    HoverTab(usize),
    /// Moves the pointer over the element with this ID, and leaves it there, for what shows only under the pointer.
    Point(&'static str),
    /// Presses the element with this ID and drags it this far down from where it was pressed, and holds it there, as
    /// partway through a drag.
    Drag(&'static str, Pixels),
    /// Types this where focus is, such as the composer.
    Type(&'static str),
    /// Lets the pause pass after which what's typed in a search is asked of the hub, such as Add project's.
    WaitOutTyping,
    /// Has the app take the hub it's connected to as a paired hub, on another machine, for what it offers on one.
    OnAPairedHub,
    /// Presses these keys where focus is, as GPUI writes them, such as `secondary-f` for `Cmd-F` on a Mac.
    Press(&'static str),
    /// Rests the pointer on an element, and waits for the one with the ID `shows`, such as its tooltip.
    Hover {
        on: Target,
        shows: &'static str,
    },
    /// Dictates into the field whose input is focused, through its real recording attachment, starting as `with` says.
    Dictate {
        with: DictateWith,
        said: &'static str,
        shows: &'static str,
    },
    /// Gives dictation a made-up model, half of it here, and the rest from a server that sends none of it, so turning
    /// dictation on shows a download under way that gets no further.
    StallDictationDownload,
    /// Gives dictation a made-up model that's all here, so turning dictation on has it ready at once.
    DictationModelHere,
    /// Turns Keep recordings on, with recordings kept that take this many bytes.
    KeepRecordings {
        taking_bytes: u64,
    },
    /// Gives dictation a made-up model from a server that doesn't have it, so turning dictation on fails.
    FailDictationDownload,
    /// Has dictation ready, with a stand-in for its model, and speech on, with the voice's files here, so conversation
    /// mode starts at once.
    ConversationReady,
    /// Turns speech on, with the voice fetching its files from a server that sends 40% of them and then nothing more,
    /// so how speech stands shows them being fetched, getting no further.
    StallVoiceDownload,
    /// Turns speech on, with the voice fetching its files from a server that doesn't have them, so how speech stands
    /// shows why they couldn't be fetched.
    FailVoiceDownload,
    /// Pastes an image where focus is, and waits for the composer to take it.
    PasteImage(fn() -> Vec<u8>),
    /// Pastes a copied file with this name and text, and waits for the composer to take it.
    PasteFile(&'static str, &'static str),
    /// Presses Restart now in the update's card, and waits for what it asks.
    AskToFinish,
    /// Right-clicks something by its ID, which opens its menu.
    RightClick(&'static str),
    /// Picks the item with this label in the menu that's open.
    ClickItem(&'static str),
    /// Has the app show this version as downloaded, as if an update had come.
    UpdateReady(&'static str),
    /// Has the app show this problem updating, with this detail for when the pointer rests on it.
    UpdateProblem(Kind, &'static str),
    /// Has the app show a check for updates under way, as Check for Updates… starts one.
    UpdateChecking,
    /// Has the app show a check as having found nothing newer.
    UpToDate,
    /// Has the app show a paired hub as across a protocol break, with which side is older.
    AcrossABreak(fn() -> OlderSide),
    /// Has the app's own hub be stopped, as Stop Hub leaves it, and the app try the hub again, which it then doesn't
    /// start.
    HubStopped,
    /// Has the app find a service installed to run its hub, stopped, as Try again does once someone has installed one.
    ServiceStopped,
    /// Chooses About Roundhouse, as from the Help menu.
    About,
    /// Opens Settings, as its menu item does.
    OpenSettings,
    /// Has the system say each permission stands as given, and the app read them again, as it does when its window
    /// comes in front, which a headless window can't be sent from.
    Permissions(&'static [(desktop::Permission, desktop::Standing)]),
    /// Clicks the transcript's line with this label, such as a tool call, to open it, has the chat go back to its end,
    /// and moves the pointer away, so the picture shows what it opened to rather than the line hovered. The first, if
    /// there are several.
    Open(&'static str),
    /// Opens the bar for finding text in the chat, as `Cmd-F` does, looks for this, and waits for every match to be
    /// counted and the first to be shown.
    Find(&'static str),
    /// Drags across the terminal in front, from one place to another, and waits for what it selected to show.
    SelectInTerminal {
        from: Cells,
        to: Cells,
    },
}

/// How dictating starts: from the microphone beside Send, or from the keys, which every field dictated into has.
pub(crate) enum DictateWith {
    Microphone,
    Keys,
}

/// An element in the app, by its ID, or a line in the chat, by the label it gives assistive apps, for one whose ID is
/// made from data the screen can't know, such as a tool call's line.
#[derive(Clone, Copy)]
pub(crate) enum Target {
    Id(&'static str),
    Label(&'static str),
}

/// A clip's frames a second, as a display draws them.
pub(crate) const FPS: u32 = 60;

/// A number of a clip's frames, each a 60th of a second.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Frames(pub(crate) u32);

/// A short video: the app on a world, made ready as a screen is, and then what happens in it, from its first frame.
pub(crate) struct Clip {
    /// Also its folder's name.
    pub(crate) name: &'static str,
    /// What the hub holds.
    pub(crate) world: fn() -> World,
    /// What's done before it starts, each once the one before has finished.
    pub(crate) steps: &'static [Step],
    /// What happens in it, in order.
    pub(crate) shots: &'static [Shot],
}

/// Something that happens in a clip. What's done between two frames shows first in the frame after, so a clip holds
/// for a frame or more after each.
pub(crate) enum Shot {
    /// This many frames, with nothing done.
    Hold(Frames),
    /// These keys, as GPUI writes them, such as `alt-up` for `Option-Up`: down between two frames, and up a few frames
    /// later, as a person's are. A clip that ends sooner ends with them down.
    Press(&'static str),
    /// A click in the middle of what's drawn as this, between two frames: the pointer moves there, and its button goes
    /// down and comes up, as a quick click does.
    Click(Target),
    /// The pointer moved onto the middle of what's drawn as this, between two frames, and left there.
    Point(Target),
    /// The wheel turned over what's drawn as this, scrolling it this far down, or up for less than nothing, a share in
    /// each of these frames, as a trackpad's swipe does.
    Scroll { over: Target, down: Pixels, frames: Frames },
    /// This typed where focus is, a character every few frames, as a quick typist does.
    Type(&'static str),
}
