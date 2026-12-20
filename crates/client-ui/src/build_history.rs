//! Build history keeps the status and actions in place as the pane narrows.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{Anchor, App, Div, ElementId, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Lined as _, Menu, Space, Type, Typeset as _};
use protocol::model::ImageState;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Columns,
    Narrow,
}

pub struct Build {
    pub reason: String,
    pub started: String,
    pub revisions: Vec<String>,
    pub state: ImageState,
    pub duration: Option<String>,
    pub on_disk: Option<String>,
}

fn line() -> Div {
    h_flex().w_full().gap(Space::Large)
}

fn status() -> Div {
    div().flex_none().w(px(104.0))
}

fn figure() -> Div {
    div().flex_none().w(px(80.0)).text_right()
}

fn actions() -> Div {
    h_flex().flex_none().justify_end().w(px(28.0))
}

impl Layout {
    pub fn for_width(width: Pixels) -> Self {
        // The fixed columns and their gaps take 356 points. Leave room for a reason and a repository revision.
        if width < px(620.0) { Self::Narrow } else { Self::Columns }
    }

    pub fn headings(self, window: &Window, cx: &App) -> Option<Div> {
        (self == Self::Columns).then(|| {
            line()
                .py(Space::Small)
                .line_under(cx)
                .typeset(Type::Detail, window)
                .text_color(look::colors(cx).text_muted)
                .child(div().flex_1().child("Build"))
                .child(status().child("Status"))
                .child(figure().child("Build duration"))
                .child(figure().child("On disk"))
                .child(actions())
        })
    }

    pub fn row(self, build: Build, menu: look::MenuButton, window: &Window, cx: &App) -> Div {
        let muted = look::colors(cx).text_muted;
        let detail = |text: String| div().typeset(Type::Detail, window).text_color(muted).child(text);
        let mut label = v_flex().flex_1().min_w_0().gap(Space::XSmall).child(div().emphasis().child(build.reason));
        let mut details = vec![build.started];
        let mut figures = Vec::new();
        match self {
            Self::Columns => {
                details.extend(build.revisions);
                figures.push(figure().text_color(muted).child(build.duration.unwrap_or_else(|| "—".into())));
                figures.push(figure().child(build.on_disk.unwrap_or_else(|| "—".into())));
            }
            Self::Narrow => {
                if !build.revisions.is_empty() {
                    label = label.child(detail(build.revisions.join("  ·  ")));
                }
                details.extend(build.duration);
                details.extend(build.on_disk.map(|size| format!("{size} on disk")));
            }
        }
        line()
            .py(Space::Medium)
            .child(label.child(detail(details.join("  ·  "))))
            .child(status().child(state(build.state, window, cx)))
            .children(figures)
            .child(actions().child(menu))
    }
}

fn state(image: ImageState, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let (label, icon, ink) = match image {
        ImageState::Failed => ("Failed", Lucide::CircleX, colors.stopped),
        ImageState::Current => ("In use", Lucide::CircleCheck, colors.done),
        ImageState::Available => ("Available", Lucide::CircleCheck, colors.text_muted),
        ImageState::Removed => ("Removed", Lucide::Archive, colors.text_faint),
        ImageState::Building => ("Building", Lucide::LoaderCircle, colors.text_muted),
        ImageState::RemovalPending => ("Removal pending", Lucide::TriangleAlert, colors.warning),
        ImageState::Unknown => ("Unknown", Lucide::CircleAlert, colors.text_faint),
    };
    let muted = matches!(image, ImageState::Available | ImageState::Removed | ImageState::Unknown);
    h_flex()
        .gap(Space::Small)
        .text_color(if muted { colors.text_muted } else { colors.text })
        .child(Icon::new(icon).sized(IconSize::Regular, window).text_color(ink))
        .child(div().min_w_0().child(label))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    ToggleLog,
    RollBack,
    Delete,
}

impl Action {
    fn for_image(state: ImageState) -> &'static [Self] {
        match state {
            ImageState::Available => &[Self::ToggleLog, Self::RollBack, Self::Delete],
            ImageState::Current | ImageState::RemovalPending => &[Self::ToggleLog, Self::Delete],
            ImageState::Building | ImageState::Failed | ImageState::Removed | ImageState::Unknown => &[Self::ToggleLog],
        }
    }
}

#[derive(Clone, Copy)]
pub struct Actions {
    pub state: ImageState,
    pub log_open: bool,
    pub busy: bool,
    pub offline: bool,
}

impl Actions {
    pub fn button(
        self,
        id: impl Into<ElementId>,
        label: String,
        choose: impl Fn(Action, &mut Window, &mut App) + Clone + 'static,
    ) -> look::MenuButton {
        look::icon_button(id, ButtonKind::Borderless, ControlSize::Small, Lucide::Ellipsis)
            .accessibility_label(label)
            .tooltip("Build actions")
            .off(self.offline)
            .menu(Anchor::TopRight, move |menu, _, _| self.menu(menu, choose.clone()))
    }

    pub fn menu(self, mut menu: Menu, choose: impl Fn(Action, &mut Window, &mut App) + Clone + 'static) -> Menu {
        for &action in Action::for_image(self.state) {
            let item = match action {
                Action::ToggleLog => look::menu_row(if self.log_open { "Close log" } else { "View build log" }),
                Action::RollBack => look::menu_row("Roll back…").off(self.busy),
                Action::Delete => {
                    menu = menu.separator();
                    let label =
                        if self.state == ImageState::RemovalPending { "Retry deletion…" } else { "Delete image…" };
                    look::menu_row(label).removes().off(self.busy)
                }
            };
            let choose = choose.clone();
            menu = menu.row(item.on_choose(move |window, cx| choose(action, window, cx)));
        }
        menu
    }
}

#[cfg(test)]
mod tests {
    use protocol::model::ImageState;

    use super::Action;

    #[test]
    fn only_a_retained_image_can_be_deleted_and_only_an_available_one_can_take_over() {
        use ImageState::{Available, Building, Current, Failed, RemovalPending, Removed, Unknown};

        for state in [Building, Failed, Removed, Unknown] {
            assert_eq!(Action::for_image(state), [Action::ToggleLog]);
        }
        for state in [Current, RemovalPending] {
            assert_eq!(Action::for_image(state), [Action::ToggleLog, Action::Delete]);
        }
        assert_eq!(Action::for_image(Available), [Action::ToggleLog, Action::RollBack, Action::Delete]);
    }
}
