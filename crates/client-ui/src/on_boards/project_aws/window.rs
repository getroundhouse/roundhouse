use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, Styled as _, Window, div, px};
use look::{BarSize, ButtonKind, IconSize, IconSizing as _, Lined as _, RowSize, Space, Type, Typeset as _};

use super::local;
use super::page::{self, Service};
use super::parts::button;
use super::services::{self, AddressState};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AwsPage {
    /// A project's credentials, open on one service.
    Project(Service),
    Services(AddressState),
    /// The Local provider, open on whose logins it uses.
    Local,
}

/// Scenes give the sidebar above and below the services row, then what's beside what this draws, if anything.
#[derive(IntoElement)]
pub struct AwsWindow {
    scenes: Vec<AnyElement>,
    page: AwsPage,
}

pub fn aws_window(page: AwsPage) -> AwsWindow {
    AwsWindow { scenes: Vec::new(), page }
}

impl ParentElement for AwsWindow {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.scenes.extend(children);
    }
}

impl RenderOnce for AwsWindow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = look::colors(cx);
        let mut scenes = self.scenes.into_iter();
        let services = matches!(self.page, AwsPage::Services(_));
        let sidebar = v_flex()
            .flex_none()
            .w(px(290.0))
            .h_full()
            .overflow_hidden()
            .bg(colors.sidebar)
            .children(scenes.next().map(|top| cut(467.0, top)))
            .child(services_row(services, window, cx))
            .children(scenes.next());
        let beside = scenes.next();
        let frame = h_flex()
            .items_start()
            .w(px(1320.0))
            .h(px(860.0))
            .overflow_hidden()
            .bg(colors.pane)
            .text_color(colors.text)
            .typeset(Type::Body, window)
            .child(sidebar);
        let pane = div().flex_1().min_w_0().h_full().px(Space::XXLarge).pt(px(56.0));
        match self.page {
            AwsPage::Services(state) => frame.child(pane.child(services::page(state, window, cx).max_w(px(1063.0)))),
            AwsPage::Local => {
                let add = button("add-provider", ButtonKind::Main, "Add provider").icon(Lucide::Plus);
                let details = v_flex()
                    .gap(px(34.0))
                    .child(h_flex().pt(px(6.0)).justify_end().child(add))
                    .child(local::details(window, cx));
                frame.children(beside).child(pane.child(details))
            }
            AwsPage::Project(service) => {
                let content = page::page(service, window, cx);
                frame.child(project(window, cx)).child(pane.child(content))
            }
        }
    }
}

/// Leaves out the caption a board puts under a scene.
fn cut(height: f32, scene: AnyElement) -> Div {
    div().flex_none().h(px(height)).overflow_hidden().child(scene)
}

fn services_row(open: bool, window: &Window, cx: &App) -> Div {
    let row = look::list_row("services", RowSize::Regular)
        .listed("Roundhouse Link")
        .chosen(open)
        .child(Icon::new(Lucide::Globe).sized(IconSize::Large, window))
        .child(div().flex_1().child("Roundhouse Link"));
    v_flex().flex_none().h(px(40.0)).px(Space::Small).line_right(cx).child(row)
}

fn project(window: &Window, cx: &App) -> Div {
    let title = div()
        .px(Space::Large)
        .py(Space::Medium)
        .line_under(cx)
        .text_color(look::colors(cx).text_muted)
        .child("Project settings");
    let name = div().px(Space::Small).py(Space::Medium).typeset(Type::Heading, window).child("roundhouse");
    let row = |name: &'static str, icon: Lucide, open: bool| {
        look::list_row(name, RowSize::Regular)
            .listed(name)
            .chosen(open)
            .child(Icon::new(icon).sized(IconSize::Large, window))
            .child(div().flex_1().child(name))
    };
    let pages = v_flex()
        .p(Space::Small)
        .gap(Space::XSmall)
        .child(name)
        .child(row("General", Lucide::Settings2, false))
        .child(row("Repositories", Lucide::GitBranch, false))
        .child(row("Workspace scripts", Lucide::SquareTerminal, false))
        .child(row("Machines", Lucide::Cpu, false))
        .child(row("MCP servers", Lucide::Plug, false))
        .child(row("Credentials", Lucide::KeyRound, true));
    v_flex()
        .flex_none()
        .w(px(220.0))
        .h_full()
        .pt(BarSize::Regular.height(window))
        .line_right(cx)
        .child(title)
        .child(pages)
}
