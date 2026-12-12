use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, Styled as _, Window, div, px};
use look::on_boards::Undecided;

use crate::stations::train;
use crate::{Station, WorkspaceDetails};

#[derive(Clone, Copy)]
pub enum WorkspaceView {
    Station,
    Custom,
    Moving,
    Missing,
}

pub fn workspace_popover(view: WorkspaceView) -> Undecided {
    Undecided::new(move |window, cx| {
        let mut details = WorkspaceDetails {
            name: "sants-4".into(),
            path: Some("/Users/developer/roundhouse/workspaces/roundhouse/sants-4".into()),
            version: None,
            moving_to: None,
            runs_on: "This Mac".into(),
            ports: Some("4030–4039".into()),
        };
        match view {
            WorkspaceView::Station => {}
            WorkspaceView::Custom => {
                details.name = "login".into();
                details.path = Some("/Users/developer/roundhouse/workspaces/roundhouse/login".into());
            }
            WorkspaceView::Moving => {
                details.version = Some("0.9.0".into());
                details.moving_to = Some("1.0.0".into());
            }
            WorkspaceView::Missing => {
                details.path = None;
                details.ports = None;
            }
        }
        let station = Station::for_workspace(&details.name).map(|station| train(station, 0.0, window));
        details.card([], station, window, cx).into_any_element()
    })
}

/// Holds the window behind the card, including the gallery's edge and caption.
#[derive(IntoElement)]
pub struct OverWorkspace {
    workspace: Div,
}

pub fn over_workspace() -> OverWorkspace {
    OverWorkspace { workspace: div().col_start(1).row_start(1) }
}

impl ParentElement for OverWorkspace {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.workspace.extend(children);
    }
}

impl RenderOnce for OverWorkspace {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // The title opens the card at (306, 35) inside the window's two-point edge. Both layers size the
        // same cell so the card still has a frame when the gallery leaves out the window.
        let placed = div().col_start(1).row_start(1).pl(px(308.0)).pt(px(37.0));
        div()
            .grid()
            .grid_cols(1)
            .grid_rows(1)
            .child(self.workspace)
            .child(placed.child(workspace_popover(WorkspaceView::Station)))
    }
}
