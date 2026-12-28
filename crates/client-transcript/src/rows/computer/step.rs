//! A command on another computer, as a chat shows it once the agent has asked for it.

use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, App, Div, ParentElement as _, SharedString, Window};

use crate::rows::block;

pub(crate) const COMMAND_ICON: IconName = IconName::Terminal;

/// How a command stands with the person, while they're being asked about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Review {
    /// Its request has the card.
    Now,
    /// Its request comes after another one.
    Next,
}

/// What a command's line opens to.
pub(crate) struct Opened {
    /// Once its computer has said where it runs.
    pub(crate) folder: Option<SharedString>,
    pub(crate) command: AnyElement,
    /// Under what it's called.
    pub(crate) output: Option<(&'static str, AnyElement)>,
    pub(crate) access: Option<AnyElement>,
}

impl Opened {
    pub(crate) fn draw(self, window: &Window, cx: &App) -> Div {
        let Self { folder, command, output, access } = self;
        let command_in = folder.map_or_else(|| "Command".to_owned(), |folder| format!("Command in {folder}"));
        let mut frame = block::frame(cx).child(block::label(command_in, window, cx)).child(command);
        if let Some((called, output)) = output {
            frame = frame.child(block::separator()).child(block::label(called, window, cx)).child(output);
        }
        frame.children(access)
    }
}
