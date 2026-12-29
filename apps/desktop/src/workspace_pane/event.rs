use gpui_kit::{EventEmitter, Window};
use protocol::model::WorkspaceId;

use super::WorkspacePane;

/// A modal for the app to show on the pane's behalf, so replies from an unselected hub can't show one over another hub.
/// The callback keeps a weak pane handle, since its workspace may have gone meanwhile.
type Presentation = std::rc::Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>;

#[derive(Clone)]
pub enum PaneEvent {
    Error(String),
    /// Refresh the marker. Only a new failure outside the viewport also needs a toast.
    CommentRecovery {
        away: bool,
    },
    Archive(WorkspaceId, bool),
    RegenerateTitle(WorkspaceId),
    /// What's in front of the pane has changed, so the chat being read may have too, and what has focus should follow
    /// it in the pane on screen.
    Showing,
    Present(Presentation),
    OpenGit,
    ViewDraft(protocol::model::ProjectId),
    ManageModels(protocol::model::SessionId, Option<protocol::model_scale::ScaleLevelId>),
    GoTo(client_ui::Destination),
}

impl EventEmitter<PaneEvent> for WorkspacePane {}
