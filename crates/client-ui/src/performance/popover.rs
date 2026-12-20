use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div, px};
use look::{ButtonKind, ControlSize, Corner, DrawnFor as _, Lined as _, Reach, Shaped as _, Space, Type, Typeset as _};

use super::card::{self, View};
use super::connection::Connection;
use super::history::COLUMNS;
use super::readings;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatsArea {
    #[default]
    Overview,
    Frames,
    Network,
    Requests,
    Connection,
}

impl StatsArea {
    const ALL: [Self; 5] = [Self::Overview, Self::Frames, Self::Network, Self::Requests, Self::Connection];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Frames => "Frames",
            Self::Network => "Network",
            Self::Requests => "Requests",
            Self::Connection => "Hub connection",
        }
    }

    fn title(self) -> &'static str {
        if self == Self::Overview { "Performance" } else { self.name() }
    }

    fn icon(self) -> Lucide {
        match self {
            Self::Overview => Lucide::LayoutGrid,
            Self::Frames => Lucide::ChartColumn,
            Self::Network => Lucide::Globe,
            Self::Requests => Lucide::ArrowLeftRight,
            Self::Connection => Lucide::Route,
        }
    }
}

pub(crate) fn draw(view: &View, connection: Option<Connection>, window: &mut Window, cx: &mut App) -> AnyElement {
    // Leave room for the full title and Resume on a 375-point phone.
    let phone_title = if view.area == StatsArea::Connection { Type::Detail } else { Type::Heading };
    let header = header(view, view.area.title(), phone_title, window, cx);
    let rail = rail(view, window, cx);
    // The phone's 44-point buttons already leave room between the icons.
    let rail = match Reach::of(window) {
        Reach::Desk => rail.gap(Space::Small),
        Reach::Handheld => rail,
    };
    let panel = move |view: &View, window: &Window, cx: &App| {
        let body = match view.area {
            StatsArea::Overview => overview(view, window, cx),
            StatsArea::Network => readings::network(view, window, cx),
            StatsArea::Frames => readings::frames(view, window, cx),
            StatsArea::Requests => readings::requests(view, window, cx),
            StatsArea::Connection => match connection {
                Some(hub) => hub.details(&view.plot.changes, view.selected, window, cx),
                None => v_flex().child("No hub selected"),
            },
        };
        // Reserve the overview's height so Pause stays in place when switching views.
        body.typeset(Type::Detail, window).min_h(px(246.0)).flex_grow(1.0).justify_between()
    };
    let card = look::over(cx)
        .flex()
        .flex_none()
        .whitespace_nowrap()
        .typeset(Type::Detail, window)
        .text_color(look::colors(cx).text_muted);
    let body = v_flex().flex_1().min_w_0().p(Space::Medium).gap(Space::Small);
    match Reach::of(window) {
        Reach::Desk => {
            card.w(px(408.0)).flex_row().child(rail).child(body.child(header).child(panel(view, window, cx)))
        }
        Reach::Handheld => {
            // Only the readings use desktop type. The header and tap targets keep their phone sizes.
            let compact = view.clone();
            let panel = Reach::Desk.around(move |window, cx| panel(&compact, window, cx));
            let body = body.child(panel);
            card.w_full()
                .flex_col()
                .child(header.px(Space::Medium).py(Space::Small).line_under(cx))
                .child(h_flex().items_stretch().child(rail).child(body))
        }
    }
    .into_any_element()
}

fn overview(view: &View, window: &Window, cx: &App) -> Div {
    let (cpu, memory) = process(view);
    let (down, up) = readings::rates(view);
    // Keep the headings in place as rates change. Both rates need room for a number and its unit.
    let metrics = [("CPU", cpu, 2.0), ("Memory", memory, 3.0), ("Download", down, 3.5), ("Upload", up, 3.5)];
    let summary = h_flex().px(Space::Small).gap(Space::XSmall).children(metrics.map(|(name, value, width)| {
        readings::column(name, value, look::colors(cx).text, window).flex_1().flex_grow(width)
    }));
    v_flex()
        .gap(Space::Small)
        .child(summary)
        .child(readings::overview_rows(view, window, cx).flex_1().justify_between())
}

fn process(view: &View) -> (Option<String>, Option<String>) {
    let usage = view.plot.frames.usage;
    let cpu = usage.cpu_percent.map(|n| format!("{n:.0}%"));
    let memory = usage.memory_bytes.map(|bytes| format!("{} MiB", bytes / 1_048_576));
    (cpu, memory)
}

fn header(view: &View, title: &'static str, phone_title: Type, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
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
            Reach::Handheld => {
                div().min_w_0().truncate().typeset(phone_title, window).emphasis().child(title).into_any_element()
            }
        })
        .child(time)
}

fn pages(view: &View, size: ControlSize) -> [look::Button; 5] {
    StatsArea::ALL.map(|page| {
        let kind = if page == view.area { ButtonKind::Borderless } else { ButtonKind::Quiet };
        look::icon_button(page.name(), kind, size, page.icon())
            .on(page == view.area)
            .accessibility_label(page.name())
            .tooltip(page.name())
            .on_click(view.open(page))
    })
}

fn rail(view: &View, window: &Window, cx: &App) -> Div {
    let size = match Reach::of(window) {
        Reach::Desk => ControlSize::Regular,
        Reach::Handheld => ControlSize::Large,
    };
    let close = look::icon_button("hide-performance-stats", ButtonKind::Quiet, size, IconName::Close)
        .accessibility_label("Hide Performance Stats")
        .tooltip("Hide Performance Stats")
        .on_click(|_, window, _| card::hide(window));
    v_flex()
        .line_right(cx)
        .px(Space::XSmall)
        .py(Space::Small)
        .children(pages(view, size))
        .child(div().flex_1())
        .child(close)
}
