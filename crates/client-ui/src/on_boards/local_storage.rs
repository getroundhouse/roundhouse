//! The states that would require a slow, read-only or disconnected drive in an app scene.
use gpui_kit::component::input::InputState;
use gpui_kit::{AnyElement, App, AppContext as _, IntoElement, RenderOnce, Styled as _, Window, px};
use look::{ButtonKind, ControlSize, Dialog};

use crate::local_storage::{FolderForm, FolderRow, action};

const DEFAULT: &str = "/Users/ada/roundhouse";
const EXTERNAL: &str = "/Volumes/Workshop/roundhouse";

#[derive(IntoElement)]
struct Missing;

pub fn unavailable_storage() -> impl IntoElement {
    Missing
}

impl RenderOnce for Missing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let retry = look::button("retry-folder", ButtonKind::Borderless, ControlSize::Small, "Retry");
        FolderRow {
            path: EXTERNAL.to_owned(),
            default: false,
            change: action("change-folder", ButtonKind::Outlined, "Change…"),
            warning: Some((format!("Reconnect the drive containing {EXTERNAL} or choose another folder."), retry)),
        }
        .draw(window, cx)
        .w(px(675.0))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FolderChange {
    Checking,
    Denied,
    Reset,
}

type ShowDialog = fn(Dialog, &Window, &App) -> AnyElement;

#[derive(IntoElement)]
struct Editor {
    change: FolderChange,
    show: ShowDialog,
}

pub fn storage_dialog(change: FolderChange, show: ShowDialog) -> impl IntoElement {
    Editor { change, show }
}

impl RenderOnce for Editor {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let path = match self.change {
            FolderChange::Checking => EXTERNAL,
            FolderChange::Denied => "/Volumes/Archive/roundhouse",
            FolderChange::Reset => DEFAULT,
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(path));
        let dialog = FolderForm {
            path: &input,
            machine: "Mac Studio",
            browse: None,
            reset: action("reset-folder", ButtonKind::Quiet, "Use default").off(self.change != FolderChange::Denied),
            checking: self.change == FolderChange::Checking,
            error: (self.change == FolderChange::Denied).then(|| {
                "Mac Studio can’t write to this folder. Check its permissions or choose another folder.".to_owned()
            }),
        }
        .dialog(window, cx);
        (self.show)(dialog, window, cx)
    }
}
