#![cfg(test)]

use std::sync::Arc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, PlatformTextSystem,
    Render, Styled as _, TestSupportExt as _, Window, div, px, rgb, size,
};
use look::{BadgeKind, CountKind, LinesKind, PillKind, Type, Typeset as _};

use super::capture::Picture;
use super::headless;
use super::places::{self, Places};

/// In `docs/spec/screens/`.
pub(crate) const PILLS: &str = "pill-kinds";
pub(crate) const BADGES: &str = "badge-kinds";
pub(crate) const COUNTS: &str = "count-kinds";
const NAME_WIDTH: f32 = 110.0;
const SAMPLE_WIDTH: f32 = 360.0;
const ROW: f32 = 44.0;
const MARGIN: f32 = 16.0;

fn row(name: String, sample: AnyElement, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    h_flex()
        .h(px(ROW))
        .border_b_1()
        .border_color(colors.edge)
        .child(
            div().w(px(NAME_WIDTH)).flex_none().typeset(Type::Detail, window).text_color(colors.text_muted).child(name),
        )
        .child(div().w(px(SAMPLE_WIDTH)).child(sample))
        .into_any_element()
}

/// The sample, whose place is found by `kind` and `name`.
fn placed(kind: &str, name: &str, sample: impl IntoElement) -> AnyElement {
    div().id(places::id(kind, name)).flex().child(sample).test_support().into_any_element()
}

/// The sample after `words`, whose place is found by `kind` and `name`.
fn in_a_line(
    kind: &str,
    name: &str,
    words: &'static str,
    sample: impl IntoElement,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    h_flex()
        .gap(look::Space::Small)
        .typeset(Type::Body, window)
        .child(div().flex_none().text_color(colors.text_muted).child(words))
        .child(placed(kind, name, sample))
        .into_any_element()
}

struct Pills;

impl Render for Pills {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = look::colors(cx);
        let rows: Vec<AnyElement> = PillKind::ALL
            .iter()
            .map(|&kind| {
                let [name] = kind.written();
                let value = match kind {
                    PillKind::Plain => "cargo test --workspace",
                    PillKind::Failure => "error: could not compile `look`",
                };
                let sample = h_flex().child(placed("look::PillKind", &name, look::pill(kind, value)));
                row(name, sample.into_any_element(), window, cx)
            })
            .collect();
        v_flex().size_full().bg(colors.pane).text_color(colors.text).p(px(MARGIN)).children(rows)
    }
}

/// The labels the sheet draws, in GitHub's colours: a pale one, a bright one, a cool one and a dark one.
const LABELS: [(&str, u32); 4] = [
    ("needs/owner", 0x00fb_ca04),
    ("kind/question", 0x00d8_76e3),
    ("area/sidebar", 0x00c5_def5),
    ("blocked", 0x00b6_0205),
];

struct Badges;

impl Render for Badges {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = look::colors(cx);
        let mut rows: Vec<AnyElement> = BadgeKind::ALL
            .iter()
            .map(|&kind| {
                let [name] = kind.written();
                let (words, badge) = match kind {
                    BadgeKind::Plain => ("Work account", "Default"),
                    BadgeKind::Warning => ("Personal account", "Ends in 3 days"),
                    BadgeKind::Failure => ("The request to the model failed", "Twice"),
                };
                let sample = in_a_line("look::BadgeKind", &name, words, look::badge(kind, badge), window, cx);
                row(name, sample, window, cx)
            })
            .collect();
        let labels = h_flex()
            .gap(look::Space::XSmall)
            .children(LABELS.map(|(words, color)| look::label(words, Hsla::from(rgb(color)), colors.pane)));
        rows.push(row("Labels".to_string(), labels.into_any_element(), window, cx));
        v_flex().size_full().bg(colors.pane).text_color(colors.text).p(px(MARGIN)).children(rows)
    }
}

struct Counts;

impl Render for Counts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = look::colors(cx);
        let line_text = look::LineText::new(window, cx);
        let mut rows: Vec<AnyElement> = CountKind::ALL
            .iter()
            .map(|&kind| {
                let [name] = kind.written();
                let (words, how_many) = match kind {
                    CountKind::NeedsALook => ("signal-box", 3),
                    CountKind::HowMany => ("Changes", 12),
                };
                let sample = in_a_line("look::CountKind", &name, words, look::count(kind, how_many), window, cx);
                row(name, sample, window, cx)
            })
            .collect();
        rows.extend(LinesKind::ALL.iter().map(|&kind| {
            let [name] = kind.written();
            // A workspace's counts are shortened, and the last of them as last read, rather than kept current.
            let samples: [(usize, usize, &str, bool); 3] = match kind {
                LinesKind::Plain => {
                    [(12, 3, "model.rs", false), (40, 0, "Cargo.toml", false), (0, 120, "legacy.rs", false)]
                }
                LinesKind::Workspace => {
                    [(37_412, 1_250, "alder", false), (48, 0, "birch", false), (12, 3, "cedar", true)]
                }
            };
            let lines =
                h_flex().gap(look::Space::Large).typeset(Type::Body, window).text_color(colors.text_muted).children(
                    samples.map(|(added, removed, words, as_last_read)| {
                        let lines = look::lines_changed(kind, added, removed).as_last_read(as_last_read);
                        let lines = match kind {
                            LinesKind::Plain => lines,
                            LinesKind::Workspace => lines.written_as(written_counts::shortened),
                        };
                        let lines = lines.placed(&line_text.code);
                        h_flex().gap(look::Space::Small).child(line_text.body.set(div().child(words))).child(lines)
                    }),
                );
            let sample = div().id(places::id("look::LinesKind", &name)).flex().child(lines).test_support();
            row(name, sample.into_any_element(), window, cx)
        }));
        v_flex().size_full().bg(colors.pane).text_color(colors.text).p(px(MARGIN)).children(rows)
    }
}

#[expect(clippy::cast_precision_loss, reason = "a handful of rows")]
fn tall(rows: usize) -> gpui_kit::Pixels {
    px(MARGIN * 2.0 + rows as f32 * ROW)
}

fn wide() -> gpui_kit::Pixels {
    px(MARGIN * 2.0 + NAME_WIDTH + SAMPLE_WIDTH)
}

pub(crate) fn pills(text_system: &Arc<dyn PlatformTextSystem>) -> (Picture, Places) {
    let mut cx = headless::app(text_system);
    let names: Vec<String> = PillKind::ALL.iter().map(|each| each.written()[0].clone()).collect();
    let size = size(wide(), tall(PillKind::ALL.len()));
    headless::draw_and_measure(
        &mut cx,
        size,
        None,
        |_| Pills,
        |window| Places::of(window, &[("look::PillKind", &names)]),
    )
}

pub(crate) fn badges(text_system: &Arc<dyn PlatformTextSystem>) -> (Picture, Places) {
    let mut cx = headless::app(text_system);
    let names: Vec<String> = BadgeKind::ALL.iter().map(|each| each.written()[0].clone()).collect();
    let size = size(wide(), tall(BadgeKind::ALL.len() + 1));
    headless::draw_and_measure(
        &mut cx,
        size,
        None,
        |_| Badges,
        |window| Places::of(window, &[("look::BadgeKind", &names)]),
    )
}

pub(crate) fn counts(text_system: &Arc<dyn PlatformTextSystem>) -> (Picture, Places) {
    let mut cx = headless::app(text_system);
    let names: Vec<String> = CountKind::ALL.iter().map(|each| each.written()[0].clone()).collect();
    let lines: Vec<String> = LinesKind::ALL.iter().map(|each| each.written()[0].clone()).collect();
    let size = size(wide(), tall(CountKind::ALL.len() + LinesKind::ALL.len()));
    headless::draw_and_measure(
        &mut cx,
        size,
        None,
        |_| Counts,
        |window| Places::of(window, &[("look::CountKind", &names), ("look::LinesKind", &lines)]),
    )
}
