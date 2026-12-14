use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div, px};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, Corner, DrawnFor as _, Lined as _, Reach, Shaped as _, Space, Type, Typeset as _};

use super::readings;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatsArea {
    Overview,
    Frames,
    Network,
    Requests,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatsTime {
    Live,
    Paused,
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

pub fn performance_stats(area: StatsArea, time: StatsTime) -> Undecided {
    Undecided::new(move |window, cx| {
        let paused = time == StatsTime::Paused;
        let header = header(area, paused, window, cx);
        let card = look::over(cx)
            .flex()
            .whitespace_nowrap()
            .typeset(Type::Detail, window)
            .text_color(look::colors(cx).text_muted);
        let body = v_flex().flex_1().min_w_0().p(Space::Medium).gap(Space::Small);
        match Reach::of(window) {
            Reach::Desk => card
                .w(px(320.0))
                .flex_row()
                .child(rail(area, ControlSize::Regular, cx))
                .child(body.child(header).child(readings::panel(area, paused, window, cx)).child(process(cx))),
            Reach::Handheld => {
                // Only the readings use desktop type. The header, tap targets and footer keep their phone sizes.
                let panel = Reach::Desk.around(move |window, cx| readings::panel(area, paused, window, cx));
                let body = body.child(panel).child(process(cx));
                let close =
                    look::icon_button("hide-performance-stats", ButtonKind::Quiet, ControlSize::Large, IconName::Close)
                        .accessibility_label("Hide Performance Stats");
                let navigation = rail(area, ControlSize::Large, cx).child(div().flex_1()).child(close);
                card.w_full()
                    .flex_col()
                    .child(header.px(Space::Medium).py(Space::Small).line_under(cx))
                    .child(h_flex().items_stretch().child(navigation).child(body))
            }
        }
        .into_any_element()
    })
}

fn process(cx: &App) -> Div {
    h_flex()
        .line_over(cx)
        .justify_between()
        .pt(Space::Small)
        .child(readings::value("CPU", "23%", cx))
        .child(readings::value("Memory", "284 MiB", cx))
}

fn header(area: StatsArea, paused: bool, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let title = if area == StatsArea::Overview { "Performance" } else { area.name() };
    let (clock, ink, action, icon) = if paused {
        ("2 s ago", colors.current, "Resume", IconName::Play)
    } else {
        ("Last 5 s", colors.text_muted, "Pause", IconName::Pause)
    };
    // Keep the divider and the button in the same place when the label changes.
    let (clock_width, action_width, size) = match Reach::of(window) {
        Reach::Desk => (px(62.0), px(80.0), ControlSize::Small),
        Reach::Handheld => (px(72.0), px(132.0), ControlSize::Large),
    };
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
        .child(look::button("playback", ButtonKind::Borderless, size, action).icon(icon).width(action_width));
    h_flex()
        .justify_between()
        .child(div().typeset(Type::Heading, window).emphasis().text_color(colors.text).child(title))
        .child(time)
}

fn rail(area: StatsArea, size: ControlSize, cx: &App) -> Div {
    v_flex().line_right(cx).gap(Space::Small).px(Space::XSmall).py(Space::Small).children(StatsArea::ALL.map(|page| {
        let kind = if page == area { ButtonKind::Borderless } else { ButtonKind::Quiet };
        look::icon_button(page.name(), kind, size, page.icon())
            .on(page == area)
            .accessibility_label(page.name())
            .tooltip(page.name())
    }))
}
