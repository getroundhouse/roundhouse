use gpui_kit::{EventEmitter, Window};
use protocol::model::WorkspaceId;

use super::WorkspacePane;

/// So replies from an unselected hub can't show a modal over another hub. The callback keeps a weak pane handle, since
/// its workspace may have gone meanwhile.
type Presentation = std::rc::Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>;

#[derive(Clone)]
pub enum PaneEvent {
    Error(String),
    Archive(WorkspaceId, bool),
    RegenerateTitle(WorkspaceId),
    /// So the chat being read may have, and what has focus should follow it in the pane on screen.
    Showing,
    Present(Presentation),
    OpenGit,
    GoToWorkspace(WorkspaceId),
}

impl EventEmitter<PaneEvent> for WorkspacePane {}
