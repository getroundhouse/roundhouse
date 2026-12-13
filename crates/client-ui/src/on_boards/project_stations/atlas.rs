use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div, px};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Side, Space, Type, Typeset as _};

use super::visits::{LAST, Sample, distance, station};
use super::{flat, globe};
use crate::stations::{Journey, back, station_card};

#[derive(Clone, Copy, PartialEq)]
pub enum Atlas {
    Hemispheres,
    Many,
    Connections,
    ManyConnections,
    Project,
    AcrossProjects,
    AllRoutes,
    Card,
}

pub fn atlas_entry() -> Undecided {
    Undecided::new(|window, cx| {
        let button = look::button("project-stations", ButtonKind::Quiet, ControlSize::Small, "Project stations")
            .icon(IconName::Globe)
            .stands_out(&[Side::Left]);
        let row = h_flex().justify_between().child(button).child(
            div()
                .typeset(Type::Detail, window)
                .text_color(look::colors(cx).text_muted)
                .child(format!("{} traveled", distance(Sample::Short).km)),
        );
        station_card(station(LAST), Journey::at(Journey::arrival()), back(), window, cx)
            .rule()
            .child(row)
            .into_any_element()
    })
}

pub fn atlas(kind: Atlas) -> Undecided {
    Undecided::new(move |window, cx| {
        if kind == Atlas::Card {
            card(window, cx).into_any_element()
        } else {
            page(kind, window, cx).into_any_element()
        }
    })
}

fn back_to_station() -> look::Button {
    look::button("station-details", ButtonKind::Quiet, ControlSize::Small, "Station details")
        .icon(IconName::ChevronLeft)
        .stands_out(&[Side::Left])
}

fn page(kind: Atlas, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let sample = match kind {
        Atlas::AllRoutes | Atlas::AcrossProjects | Atlas::Many => Sample::All,
        Atlas::Project | Atlas::ManyConnections => Sample::Project,
        Atlas::Hemispheres | Atlas::Connections | Atlas::Card => Sample::Short,
    };
    let counts = sample.counts();
    let title = if sample == Sample::All { "Stations across all projects" } else { "Stations in roundhouse" };
    let header = h_flex()
        .h(px(56.0))
        .px(Space::XLarge)
        .justify_between()
        .child(h_flex().w(px(220.0)).child(back_to_station()))
        .child(
            h_flex()
                .gap(Space::Small)
                .child(Icon::new(IconName::TrainFront).sized(IconSize::Large, window))
                .child(div().typeset(Type::Heading, window).child(title)),
        )
        .child(
            div().w(px(220.0)).text_right().typeset(Type::Detail, window).text_color(colors.text_muted).child(counts),
        );
    let picture = if matches!(kind, Atlas::Hemispheres | Atlas::Many) {
        globe::pair(window, cx, sample)
    } else {
        let focus = matches!(kind, Atlas::Project | Atlas::AcrossProjects);
        v_flex().h(px(542.0)).justify_center().child(flat::world(window, cx, sample, focus))
    };
    v_flex()
        .w(px(1120.0))
        .h(px(704.0))
        .overflow_hidden()
        .bg(colors.pane)
        .text_color(colors.text)
        .typeset(Type::Body, window)
        .child(header)
        .child(picture)
        .child(caption(sample, window, cx))
}

fn caption(sample: Sample, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let total = distance(sample);
    let rule = || div().w(px(60.0)).child(look::line());
    let comparison = format!("{} workspaces mapped   ·   {} times around Earth", total.count, total.laps);
    v_flex()
        .items_center()
        .gap(Space::XSmall)
        .pt(Space::Small)
        .child(div().typeset(Type::PageTitle, window).child(format!("{} traveled", total.km)))
        .child(
            h_flex()
                .gap(Space::Medium)
                .typeset(Type::Detail, window)
                .text_color(colors.text_muted)
                .child(rule())
                .child(comparison)
                .child(rule()),
        )
}

fn card(window: &mut Window, cx: &mut App) -> look::Card {
    let colors = look::colors(cx);
    let total = distance(Sample::Short);
    let fact = v_flex()
        .flex_1()
        .min_w_0()
        .whitespace_normal()
        .gap(Space::XSmall)
        .typeset(Type::Detail, window)
        .child(div().emphasis().child(format!("{} traveled", total.km)))
        .child(
            div()
                .text_color(colors.text_muted)
                .child(format!("The {} workspaces in roundhouse span {} trips around Earth.", total.count, total.laps)),
        );
    let inset = h_flex().gap(Space::Medium).child(flat::small(cx)).child(fact);
    station_card(station(LAST), Journey::at(Journey::arrival()), back(), window, cx).rule().child(inset)
}
