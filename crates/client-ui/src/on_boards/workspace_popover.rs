use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, Styled as _, Window, div, px};
use look::on_boards::Undecided;
use look::{CardKind, CardWidth, Space, Type, Typeset as _};

use super::stations::{train, train_with_name};

// The widest label on the workspace card is "Runs on".
const LABEL: gpui_kit::Pixels = px(56.0);

#[derive(Clone, Copy)]
pub enum WorkspaceView {
    Station,
    Revealed,
    Custom,
    Moving,
    Missing,
}

pub fn workspace_popover(view: WorkspaceView) -> Undecided {
    Undecided::new(move |window, cx| {
        let station = Details {
            name: "sants-4",
            path: Some("/Users/developer/roundhouse/workspaces/roundhouse/sants-4"),
            station: Some(train()),
            moving: None,
            ports: Some("4030–4039"),
        };
        let details = match view {
            WorkspaceView::Station => station,
            WorkspaceView::Revealed => Details { station: Some(train_with_name(window)), ..station },
            WorkspaceView::Custom => Details {
                name: "login",
                path: Some("/Users/developer/roundhouse/workspaces/roundhouse/login"),
                station: None,
                ..station
            },
            WorkspaceView::Moving => Details { moving: Some(("0.9.0", "1.0.0")), ..station },
            WorkspaceView::Missing => Details { path: None, ports: None, ..station },
        };
        details.card(window, cx).into_any_element()
    })
}

struct Details {
    name: &'static str,
    path: Option<&'static str>,
    station: Option<look::Button>,
    moving: Option<(&'static str, &'static str)>,
    ports: Option<&'static str>,
}

impl Details {
    fn card(self, window: &Window, cx: &App) -> look::Card {
        let colors = look::colors(cx);
        let row = |label| {
            h_flex()
                .gap(Space::Small)
                .typeset(Type::Detail, window)
                .text_color(colors.text_muted)
                .child(div().flex_none().w(LABEL).text_color(colors.text_faint).child(label))
        };
        let name = div().min_w_0().truncate().typeset_code(window, cx).emphasis().text_color(colors.text);
        let name = row("Name")
            .child(name.child(self.name))
            .children(self.station)
            .child(div().flex_1())
            .child(look::copy_button("copy-name", self.name, "Copy workspace name", window, cx));
        let path = self.path.map(|path| {
            let folder = div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis_start();
            let copy = look::copy_button("copy-path", path, "Copy path", window, cx);
            row("Path").child(folder.typeset_code(window, cx).child(path)).child(copy)
        });
        let version = self.moving.map(|(from, to)| {
            let next =
                div().text_color(colors.text_faint).child(format!("Moves to {to} once nothing in it is at work"));
            row("Version").items_start().child(v_flex().flex_1().min_w_0().child(from).child(next))
        });
        let runs_on = row("Runs on").child("This Mac");
        let ports = self.ports.map(|ports| row("Ports").child(ports));
        let group = || v_flex().gap(Space::XSmall);
        look::card(CardKind::Over, CardWidth::Regular)
            .child(group().child(name).children(path))
            .rule()
            .child(group().children(version).child(runs_on).children(ports))
    }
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
