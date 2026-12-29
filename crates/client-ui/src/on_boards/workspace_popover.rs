use gpui_kit::component::v_flex;
use gpui_kit::{AnyElement, AnyView, App, Div, IntoElement, ParentElement, RenderOnce, Styled as _, Window, div, px};
use look::Space;
use look::on_boards::Undecided;

use crate::stations::train;
use crate::{Station, WorkspaceDetails};

const ID: &str = "0b7f7c3e-5d2a-4f43-9d1e-2a4c7e9b1f00";

#[derive(Clone, Copy)]
pub enum WorkspaceView {
    Station,
    Custom,
    Moving,
    Missing,
}

impl WorkspaceView {
    fn details(self) -> WorkspaceDetails {
        let mut details = WorkspaceDetails {
            id: ID.into(),
            name: "sants-4".into(),
            path: Some("/Users/developer/roundhouse/workspaces/roundhouse/sants-4".into()),
            version: None,
            moving_to: None,
            runs_on: "This Mac".into(),
            ports: Some("4030–4039".into()),
        };
        match self {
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
        details
    }

    pub(super) fn card(self, warnings: impl IntoIterator<Item = AnyElement>, window: &Window, cx: &App) -> AnyElement {
        let details = self.details();
        let station = Station::for_workspace(&details.name).map(|station| train(station, 0.0, window));
        details.card(warnings, station, window, cx).into_any_element()
    }
}

pub fn workspace_popover(view: WorkspaceView) -> Undecided {
    Undecided::new(move |window, cx| view.card([], window, cx))
}

type ShowTip = fn(&'static str, Option<&'static str>, &mut Window, &mut App) -> AnyView;

pub fn workspace_link_hover(show: ShowTip) -> Undecided {
    Undecided::new(move |window, cx| {
        v_flex()
            .items_end()
            .child(workspace_popover(WorkspaceView::Station))
            .child(div().pr(Space::Medium).child(show(ID, None, window, cx)))
            .into_any_element()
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
