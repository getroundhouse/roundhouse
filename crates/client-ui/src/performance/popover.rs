use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div, px};
use look::{ButtonKind, ControlSize, Corner, DrawnFor as _, Lined as _, Reach, Shaped as _, Space, Type, Typeset as _};

use super::card::{self, View};
use super::history::COLUMNS;
use super::readings;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatsArea {
    #[default]
    Overview,
    Frames,
    Network,
    Requests,
}

impl StatsArea {
    const ALL: [Self; 4] = [Self::Overview, Self::Frames, Self::Network, Self::Requests];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Frames => "Frames",
            Self::Network => "Network",
            Self::Requests => "Requests",
        }
    }

    fn icon(self) -> Lucide {
        match self {
            Self::Overview => Lucide::LayoutGrid,
            Self::Frames => Lucide::ChartColumn,
            Self::Network => Lucide::Globe,
            Self::Requests => Lucide::ArrowLeftRight,
        }
    }
}

pub(crate) fn draw(view: &View, window: &mut Window, cx: &mut App) -> AnyElement {
    let header = header(view, window, cx);
    let card = look::over(cx)
        .flex()
        .flex_none()
        .whitespace_nowrap()
        .typeset(Type::Detail, window)
        .text_color(look::colors(cx).text_muted);
    let body = v_flex().flex_1().min_w_0().p(Space::Medium).gap(Space::Small);
    match Reach::of(window) {
        Reach::Desk => card
            .w(px(320.0))
            .flex_row()
            .child(rail(view, ControlSize::Regular, cx))
            .child(body.child(header).child(readings::panel(view, window, cx)).child(process(view, cx))),
        Reach::Handheld => {
            // Only the readings use desktop type. The header, tap targets and footer keep their phone sizes.
            let compact = view.clone();
            let panel = Reach::Desk.around(move |window, cx| readings::panel(&compact, window, cx));
            let body = body.child(panel).child(process(view, cx));
            let close =
                look::icon_button("hide-performance-stats", ButtonKind::Quiet, ControlSize::Large, IconName::Close)
                    .accessibility_label("Hide Performance Stats")
                    .on_click(|_, window, _| {
                        window.set_frame_history(std::time::Duration::ZERO);
                        window.refresh();
                    });
            let navigation = rail(view, ControlSize::Large, cx).child(div().flex_1()).child(close);
            card.w_full()
                .flex_col()
                .child(header.px(Space::Medium).py(Space::Small).line_under(cx))
                .child(h_flex().items_stretch().child(navigation).child(body))
        }
    }
    .into_any_element()
}

fn process(view: &View, cx: &App) -> Div {
    let usage = view.plot.frames.usage;
    let cpu = usage.cpu_percent.map(|n| format!("{n:.0}%"));
    let memory = usage.memory_bytes.map(|bytes| format!("{} MiB", bytes / 1_048_576));
    h_flex()
        .line_over(cx)
        .justify_between()
        .pt(Space::Small)
        .child(readings::value("CPU", cpu, cx))
        .child(readings::value("Memory", memory, cx))
}

fn header(view: &View, window: &Window, cx: &App) -> Div {
    let area = view.area;
    let colors = look::colors(cx);
    let title = if area == StatsArea::Overview { "Performance" } else { area.name() };
    let (clock, ink, action, icon) = if let Some(i) = view.selected {
        let tenths = usize::from(COLUMNS) - 1 - i;
        let label = if tenths == 0 {
            "Now".to_owned()
        } else if tenths.is_multiple_of(10) {
            format!("{} s ago", tenths / 10)
        } else {
            format!("{}.{} s ago", tenths / 10, tenths % 10)
        };
        (label, colors.current, "Resume", IconName::Play)
    } else {
        ("Last 5 s".to_owned(), colors.text_muted, "Pause", IconName::Pause)
    };
    // Keep the divider and the button in the same place when the label changes.
    let (clock_width, action_width, size) = match Reach::of(window) {
        Reach::Desk => (px(62.0), px(80.0), ControlSize::Small),
        Reach::Handheld => (px(72.0), px(132.0), ControlSize::Large),
    };
    let control = view.clone();
    let time = h_flex()
        .flex_none()
        .corners(Corner::Control)
        .bg(colors.raised)
        .child(
            div()
                .w(clock_width)
                .text_center()
                .line_right(cx)
                .border_color(colors.control_edge)
                .text_color(ink)
                .child(clock),
        )
        .child(look::button("playback", ButtonKind::Borderless, size, action).icon(icon).width(action_width).on_click(
            move |_, _, cx| {
                if control.selected.is_some() {
                    control.select(None, cx);
                } else {
                    control.pause(cx);
                }
            },
        ));
    h_flex()
        .justify_between()
        .text_color(colors.text)
        .child(match Reach::of(window) {
            Reach::Desk => card::heading(view, title, window).into_any_element(),
            Reach::Handheld => div().typeset(Type::Heading, window).emphasis().child(title).into_any_element(),
        })
        .child(time)
}

fn rail(view: &View, size: ControlSize, cx: &App) -> Div {
    let area = view.area;
    v_flex().line_right(cx).gap(Space::Small).px(Space::XSmall).py(Space::Small).children(StatsArea::ALL.map(|page| {
        let kind = if page == area { ButtonKind::Borderless } else { ButtonKind::Quiet };
        look::icon_button(page.name(), kind, size, page.icon())
            .on(page == area)
            .accessibility_label(page.name())
            .tooltip(page.name())
            .on_click(view.open(page))
    }))
}
