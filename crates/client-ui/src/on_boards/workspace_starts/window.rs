use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Bounds, Div, IntoElement, ParentElement, Pixels, RenderOnce, Styled as _, Window, div, point, px,
    size,
};
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Lined as _, Signal, Space, Type, Typeset as _};

use super::writing::PROMPT;
use crate::sidebar::{ROW_SIZE, WorkspaceRow};
use crate::workspace_start::{Flight, SetupState, StartPane, feedback, progress, setup};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StartView {
    Blank,
    Simple,
    Narrow,
    Written,
    Files,
    Lifting,
    Creating,
    Setup,
    Empty,
    Refused,
    Unsent,
    Transfer,
}

#[derive(IntoElement)]
pub struct StartWindow {
    view: StartView,
    scenes: Vec<AnyElement>,
}

pub fn workspace_start(view: StartView) -> StartWindow {
    StartWindow { view, scenes: Vec::new() }
}

impl ParentElement for StartWindow {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.scenes.extend(children);
    }
}

impl RenderOnce for StartWindow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = look::colors(cx);
        let view = self.view;
        let narrow = view == StartView::Narrow;
        let width = if narrow { px(480.0) } else { px(990.0) };
        let side = view.sidebar(&mut self.scenes.into_iter(), window, cx);
        let main = view.pane(width, window, cx);
        h_flex()
            .w(if narrow { width } else { width + px(290.0) })
            .h(if narrow { px(640.0) } else { px(800.0) })
            .items_start()
            .overflow_hidden()
            .typeset(Type::Body, window)
            .bg(colors.pane)
            .text_color(colors.text)
            .when(!narrow, |row| row.child(side))
            .child(div().flex_1().min_w_0().h_full().child(main))
    }
}

impl StartView {
    fn in_chat(self) -> bool {
        matches!(self, Self::Lifting | Self::Creating | Self::Setup | Self::Empty | Self::Unsent | Self::Transfer)
    }

    fn has_prompt(self) -> bool {
        matches!(self, Self::Lifting | Self::Creating | Self::Setup)
    }

    fn title(self) -> &'static str {
        if self.has_prompt() { "Keep the PR badge visible" } else { "New chat" }
    }

    fn sidebar(self, parts: &mut impl Iterator<Item = AnyElement>, window: &Window, cx: &App) -> Div {
        let colors = look::colors(cx);
        let create = look::list_row("create", ROW_SIZE).button("Create").chosen(!self.in_chat()).child(
            h_flex()
                .gap(Space::Small)
                .text_color(colors.text_muted)
                .child(Icon::new(Glyph::Plus).sized(IconSize::Large, window))
                .child("Create"),
        );
        v_flex()
            .flex_none()
            .w(px(290.0))
            .h_full()
            .bg(colors.sidebar)
            .line_right(cx)
            .child(slice(parts.next(), 128.0))
            .child(div().px(Space::Small).child(create))
            .child(slice(parts.next(), 127.0))
            .when(self.in_chat(), |side| {
                let task = WorkspaceRow {
                    id: "draft".into(),
                    name: if self.has_prompt() { self.title() } else { "euston" }.into(),
                    project: None,
                    mark: (if self.has_prompt() { Signal::SettingUp } else { Signal::Idle }, look::Work::NoPr),
                    needs_a_look: false,
                    selected: true,
                    end: None,
                };
                side.child(div().px(Space::Small).py(px(2.0)).child(task.draw(&look::LineText::new(window, cx), cx)))
            })
            .child(slice(parts.next(), 308.0))
            .child(div().flex_1())
            .child(slice(parts.next(), 45.0))
    }

    fn pane(self, width: Pixels, window: &Window, cx: &App) -> Div {
        let mut pane = StartPane::new(self.composer(window, cx));
        if self.in_chat() {
            let elapsed = if self == Self::Lifting {
                look::motion::LIFT * 3 / 8
            } else {
                look::motion::LIFT + look::motion::OPENS
            };
            let flight = Flight::at(elapsed, false);
            let chat = self.chat(flight, width, window, cx);
            if self == Self::Lifting {
                pane = pane.destination(self.destination());
            }
            pane = pane.starting(flight, px(369.0), chat);
        } else {
            pane = pane.destination(self.destination());
        }
        let problem = match self {
            Self::Refused => Some(("Couldn’t create the workspace. Check repository access.", "Try again")),
            Self::Unsent => Some(("Couldn’t send your first prompt. Your workspace is ready.", "Try again")),
            Self::Transfer => Some(("Couldn’t copy all files. Nothing was sent.", "View draft")),
            Self::Blank
            | Self::Simple
            | Self::Narrow
            | Self::Written
            | Self::Files
            | Self::Creating
            | Self::Setup
            | Self::Lifting
            | Self::Empty => None,
        };
        if let Some((message, label)) = problem {
            let button = look::button("recover", ButtonKind::Borderless, ControlSize::Regular, label);
            pane = pane.notice(feedback(message, button, window, cx));
        }
        pane.draw(width, window)
    }

    fn bars(self, flight: Flight, window: &Window, cx: &App) -> Div {
        if matches!(self, Self::Lifting | Self::Creating) {
            return flight.bars(PROMPT, window, cx);
        }
        let signal = if self.has_prompt() { Signal::SettingUp } else { Signal::Idle };
        let header = strip(window, cx).px(Space::Large).child("euston").child(div().flex_1()).child(look::icon_button(
            "right",
            ButtonKind::Quiet,
            ControlSize::Small,
            Glyph::PanelRight,
        ));
        let tab = look::tab("chat", self.title(), look::TabWidth::Even)
            .mark(look::chat_mark(signal, look::Size::Inline, cx))
            .showing(true);
        let tab = tab.when(self == Self::Setup, |tab| tab.reserve_close(window));
        let tabs = strip(window, cx).pl(Space::XSmall).child(tab).when(!self.has_prompt(), |row| {
            row.child(look::icon_button("new-tab", ButtonKind::Borderless, ControlSize::Small, Glyph::Plus))
        });
        v_flex().w_full().child(header).child(tabs)
    }

    fn chat(self, flight: Flight, width: Pixels, window: &Window, cx: &App) -> Div {
        let chrome = self.bars(flight, window, cx);
        v_flex().w_full().h_full().items_center().child(chrome).when(self.has_prompt(), |pane| {
            let status = if self == Self::Setup {
                setup(SetupState::Running, None).into_any_element()
            } else {
                progress("Creating workspace…", window, cx).opacity(flight.progress()).into_any_element()
            };
            let first = bubble(flight, window, cx);
            pane.child(
                v_flex()
                    .w_full()
                    .max_w(crate::chat_column::width(width))
                    .pt(crate::chat_column::top(window))
                    .gap(crate::chat_column::ROW_GAP)
                    .child(h_flex().justify_end().child(first))
                    .child(status),
            )
        })
    }
}

fn bubble(flight: Flight, window: &Window, cx: &App) -> AnyElement {
    let sample = |x, y| Bounds::new(point(px(x), y), size(px(366.0), px(22.0)));
    flight.words(PROMPT, sample(148.0, px(386.0)), sample(537.0, Flight::text_top(window)), true, false, cx)
}

fn strip(window: &Window, cx: &App) -> Div {
    h_flex().flex_none().w_full().h(look::BarSize::Regular.height(window)).px(Space::Small).line_under(cx)
}

fn slice(scene: Option<AnyElement>, height: f32) -> Div {
    div().h(px(height)).flex_none().overflow_hidden().children(scene)
}
