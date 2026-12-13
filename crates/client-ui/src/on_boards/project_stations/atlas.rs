use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement, ParentElement as _, Styled as _, Window, canvas, div, px};
use look::on_boards::Undecided;
use look::{
    ButtonKind, ControlSize, Corner, IconSize, IconSizing as _, Lined as _, RowSize, Shaped as _, Side, Space,
    Strength, Type, Typeset as _,
};

use super::drawing::{disc, segment, xy};
use super::flat;
use super::globe::Globe;
use super::visits::{LAST, VISITS, Visit, station};
use crate::stations::{Journey, back, country, station_card, wikipedia};

#[derive(Clone, Copy, PartialEq)]
pub enum Atlas {
    Globe,
    Map,
    Local,
    Replay,
}

pub fn atlas_entry() -> Undecided {
    Undecided::new(|window, cx| {
        let button = look::button("project-stations", ButtonKind::Quiet, ControlSize::Small, "Project stations")
            .icon(IconName::Globe)
            .stands_out(&[Side::Left]);
        let row = h_flex()
            .justify_between()
            .child(button)
            .child(div().typeset(Type::Detail, window).text_color(look::colors(cx).text_faint).child("8 visits"));
        station_card(station(LAST), Journey::at(Journey::arrival()), back(), window, cx)
            .rule()
            .child(row)
            .into_any_element()
    })
}

pub fn atlas(kind: Atlas) -> Undecided {
    Undecided::new(move |window, cx| page(kind, Visit::still(), window, cx).into_any_element())
}

fn page(kind: Atlas, visit: Visit, window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    let header = h_flex()
        .h(px(56.0))
        .px(Space::XLarge)
        .justify_between()
        .line_under(cx)
        .child(
            h_flex().w(px(220.0)).child(
                look::button("back", ButtonKind::Quiet, ControlSize::Regular, "Station details")
                    .icon(IconName::ChevronLeft)
                    .stands_out(&[Side::Left]),
            ),
        )
        .child(
            h_flex()
                .gap(Space::Small)
                .child(Icon::new(IconName::TrainFront).sized(IconSize::Large, window))
                .child(div().typeset(Type::Heading, window).child("Stations in roundhouse")),
        )
        .child(
            div()
                .w(px(220.0))
                .text_right()
                .typeset(Type::Detail, window)
                .text_color(c.text_muted)
                .child("8 visits   ·   7 countries"),
        );
    let body = match kind {
        Atlas::Globe => orbit(visit, window, cx),
        Atlas::Map => world(window, cx),
        Atlas::Local => nearby(window, cx),
        Atlas::Replay => replay(visit, window, cx),
    };
    v_flex()
        .w(px(1120.0))
        .h(px(704.0))
        .overflow_hidden()
        .bg(c.pane)
        .text_color(c.text)
        .typeset(Type::Body, window)
        .child(header)
        .child(body)
}

fn orbit(visit: Visit, window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    let top = h_flex().justify_between().child(div().typeset(Type::Heading, window).child("Visits")).child(
        look::button("play", ButtonKind::Quiet, ControlSize::Small, "Replay")
            .icon(IconName::Play)
            .stands_out(&[Side::Right]),
    );
    let list = v_flex().gap(Space::XSmall).children(VISITS.iter().enumerate().map(|(i, (workspace, _))| {
        let s = station(i);
        let active = visit.at() == i;
        let ink = if active { c.current } else { c.text_muted };
        h_flex()
            .w_full()
            .h(RowSize::Regular.height(window))
            .px(Space::Medium)
            .gap(Space::Medium)
            .corners(Corner::Control)
            .bg(if active { Strength::Soft.of(c.current) } else { c.pane })
            .child(
                div()
                    .typeset_code(window, cx)
                    .text_color(if active { ink } else { c.text_faint })
                    .child(format!("{:02}", i + 1)),
            )
            .child(div().child(s.flag()))
            .child(div().flex_1().text_color(if active { ink } else { c.text }).child(s.place))
            .child(div().typeset_code(window, cx).text_color(ink).child(*workspace))
    }));
    let right = v_flex()
        .w(px(362.0))
        .gap(Space::Large)
        .child(top)
        .child(list)
        .child(div().my(Space::XSmall).child(look::line()))
        .child(about(visit.at(), window, cx).h(px(134.0)));
    h_flex()
        .h(px(648.0))
        .gap(Space::XLarge)
        .child(div().w(px(680.0)).h_full().child(Globe::new(visit, false).picture(window, cx)))
        .child(right)
}

fn short(index: usize, window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    let s = station(index);
    let meta = h_flex()
        .gap(Space::Small)
        .typeset(Type::Detail, window)
        .text_color(c.text_muted)
        .child(country(s, window, cx))
        .child("·")
        .child("Train station");
    v_flex()
        .gap(Space::Small)
        .child(div().typeset(Type::PageTitle, window).line_height(Type::PageTitle.lines(1.2, window)).child(s.title()))
        .child(meta)
}

fn about(index: usize, window: &Window, cx: &App) -> Div {
    let s = station(index);
    let name = h_flex().items_start().justify_between().child(short(index, window, cx)).child(wikipedia(s, window));
    v_flex().gap(Space::Medium).child(name).child(div().text_color(look::colors(cx).text_muted).child(s.story))
}

fn steps(window: &Window, cx: &App) -> Div {
    h_flex()
        .gap(Space::Small)
        .child(look::icon_button("prev", ButtonKind::Outlined, ControlSize::Large, IconName::ChevronLeft))
        .child(div().typeset_code(window, cx).text_color(look::colors(cx).text_muted).px(Space::Small).child("8 / 8"))
        .child(look::icon_button("next", ButtonKind::Outlined, ControlSize::Large, IconName::ChevronRight).off(true))
}

fn world(window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    let s = station(LAST);
    let under = h_flex()
        .h(px(136.0))
        .line_over(cx)
        .px(Space::XXLarge)
        .justify_between()
        .child(short(LAST, window, cx))
        .child(
            v_flex()
                .w(px(348.0))
                .gap(Space::XSmall)
                .child(div().text_color(c.text_muted).child(s.story))
                .child(h_flex().child(wikipedia(s, window).stands_out(&[Side::Left]))),
        )
        .child(
            v_flex()
                .gap(Space::XSmall)
                .child(div().typeset_code(window, cx).child("sants-2"))
                .child(div().typeset(Type::Detail, window).text_color(c.text_muted).child("Dec 12")),
        )
        .child(steps(window, cx));
    v_flex().h(px(648.0)).child(div().w_full().h(px(512.0)).child(flat::world(window, cx))).child(under)
}

fn nearby(window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    let title = h_flex()
        .justify_between()
        .child(div().typeset(Type::Heading, window).child("Workspaces"))
        .child(div().typeset(Type::Detail, window).text_color(c.text_faint).child("Oldest first"));
    let left = v_flex()
        .w(px(380.0))
        .h_full()
        .line_right(cx)
        .p(Space::XXLarge)
        .gap(Space::XLarge)
        .child(title)
        .child(v_flex().children((0..=LAST).map(|i| timetable(i, window, cx))));
    let right = v_flex()
        .flex_1()
        .h_full()
        .p(Space::XXLarge)
        .gap(Space::XLarge)
        .child(div().w_full().h(px(408.0)).child(flat::regional(window, cx)))
        .child(v_flex().gap(Space::Medium).child(about(LAST, window, cx)).child(
            div().typeset(Type::Detail, window).text_color(c.current).child("First visit on Nov 27   ·   sants"),
        ));
    h_flex().h(px(648.0)).items_start().child(left).child(right)
}

fn timetable(i: usize, window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    let s = station(i);
    let active = i == LAST;
    let ink = if active { c.current } else { c.text_muted };
    let stop = canvas(
        |_, _, _| {},
        move |bounds, (), w, cx| {
            let c = look::colors(cx);
            let p = bounds.center();
            let leg = xy(0.0, 32.0);
            if i > 0 {
                segment(w, p - leg, p, 2.0, c.brand);
            }
            if !active {
                segment(w, p, p + leg, 2.0, c.brand);
            }
            if active {
                disc(w, p, 10.0, Strength::Strong.of(c.brand));
            }
            disc(w, p, 5.0, c.current);
            disc(w, p, 3.0, c.pane);
        },
    )
    .w(px(24.0))
    .h_full();
    let (name, date) = VISITS[i];
    h_flex()
        .gap(Space::Small)
        .h(px(64.0))
        .child(div().typeset_code(window, cx).w(px(52.0)).text_color(ink).child(date))
        .child(stop)
        .child(
            h_flex()
                .flex_1()
                .px(Space::Medium)
                .h(px(56.0))
                .justify_between()
                .corners(Corner::Control)
                .bg(if active { Strength::Soft.of(c.current) } else { c.pane })
                .child(
                    v_flex()
                        .child(div().emphasis().text_color(if active { ink } else { c.text }).child(s.title()))
                        .child(div().typeset_code(window, cx).text_color(ink).child(name)),
                )
                .child(s.flag()),
        )
}

fn replay(visit: Visit, window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    let i = visit.at();
    let (name, date) = VISITS[i];
    let waypoint = v_flex()
        .absolute()
        .left(px(60.0))
        .top(px(148.0))
        .w(px(315.0))
        .gap(Space::XLarge)
        .child(
            h_flex()
                .gap(Space::Small)
                .typeset_code(window, cx)
                .text_color(c.current)
                .child(format!("{date}   ·   {name}")),
        )
        .child(about(i, window, cx))
        .child(h_flex().gap(Space::Medium).child(
            look::button("replay", ButtonKind::Outlined, ControlSize::Large, "Replay journey").icon(IconName::Play),
        ));
    let scene =
        div().relative().w_full().h(px(528.0)).child(Globe::new(visit, true).picture(window, cx)).child(waypoint);
    let line = h_flex().h(px(120.0)).px(Space::XLarge).line_over(cx).children(VISITS.iter().enumerate().map(
        |(n, (_, date))| {
            let active = n == i;
            let ink = if active { c.current } else { c.text_muted };
            v_flex()
                .flex_1()
                .items_center()
                .gap(Space::XSmall)
                .child(
                    div()
                        .typeset_code(window, cx)
                        .text_color(if active { c.current } else { c.text_faint })
                        .child(*date),
                )
                .child(track(n, i))
                .child(div().text_color(ink).emphasis().child(station(n).place))
        },
    ));
    v_flex().h(px(648.0)).child(scene).child(line)
}

fn track(index: usize, selected: usize) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), w, cx| {
            let c = look::colors(cx);
            let p = bounds.center();
            let half = xy(f32::from(bounds.size.width) * 0.5 + 0.1, 0.0);
            let line = |i| if i > selected { c.control_edge } else { c.brand };
            if index != 0 {
                segment(w, p - half, p, 1.5, line(index));
            }
            if index != LAST {
                segment(w, p, p + half, 1.5, line(index + 1));
            }
            if index == selected {
                disc(w, p, 10.0, Strength::Strong.of(c.brand));
            }
            disc(w, p, 5.0, if index > selected { c.text_faint } else { c.current });
            disc(w, p, 3.0, c.pane);
        },
    )
    .h(px(24.0))
    .w_full()
}
