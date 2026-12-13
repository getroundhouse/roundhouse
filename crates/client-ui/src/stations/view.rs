use std::f32::consts::TAU;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::base::animation::ease_out_cubic;
use gpui_kit::base::motion::{IterationCount, Timing};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    App, Div, GlyphId, LineLayout, ParentElement as _, SharedString, Styled as _, TextRun, Window, div, font,
};
use look::motion::SCROLL;
use look::{ButtonKind, CardKind, CardWidth, ControlSize, IconSizing as _, Region, Side, Space, Type, Typeset as _};

use super::Station;
use super::map::Map;

#[derive(Clone, Copy)]
pub(crate) struct Journey {
    zoom: f32,
    pulse: f32,
    rings: Rings,
}

#[derive(Clone, Copy)]
pub(super) struct Rings {
    pub(super) inner: f32,
    pub(super) outer: f32,
}

const BEAT: Duration = SCROLL.saturating_mul(8);

impl Journey {
    pub(crate) fn arrival() -> Duration {
        SCROLL + SCROLL / 2
    }

    pub(crate) fn at(elapsed: Duration) -> Self {
        let eased = |time: Duration| ease_out_cubic((time.as_secs_f32() / SCROLL.as_secs_f32()).min(1.0));
        let beat = Timing::new(BEAT).iterations(IterationCount::Infinite);
        let swell = |start| {
            let phase = TAU * beat.sample(elapsed.saturating_sub(start)).directed_progress;
            (1.0 - phase.cos()) * 0.5
        };
        let lag = SCROLL / 2;
        let arrival = Self::arrival();
        Self {
            zoom: eased(elapsed),
            pulse: eased(elapsed.saturating_sub(lag)),
            rings: Rings { inner: swell(arrival), outer: swell(arrival + lag) },
        }
    }
}

pub(crate) fn train(station: Station, reveal: f32, window: &Window) -> look::Button {
    let size = ControlSize::Small;
    let button = if reveal > 0.0 {
        look::button("station", ButtonKind::Quiet, size, station.title)
            .gives_way()
            .words_opacity(reveal)
            .after(Icon::new(IconName::TrainFront).sized(size.icon_with_words(), window))
    } else {
        look::icon_button("station", ButtonKind::Faint, size, IconName::TrainFront)
    };
    button.accessibility_label(format!("Show {} on the map", station.title))
}

pub(crate) fn back() -> look::Button {
    look::button("station-back", ButtonKind::Quiet, ControlSize::Small, "Workspace details")
        .icon(IconName::ChevronLeft)
        .stands_out(&[Side::Left])
}

pub(crate) fn station_card(
    station: Station,
    journey: Journey,
    back: look::Button,
    window: &mut Window,
    cx: &mut App,
) -> look::Card {
    // Keep the space around the name and the link's alignment with its first line when the name wraps.
    let row = Type::PageTitle.default_lines(window);
    let line = Type::PageTitle.lines(1.2, window);
    let title = div()
        .flex_1()
        .min_w_0()
        .typeset(Type::PageTitle, window)
        .line_height(line)
        .py((row - line) * 0.5)
        .child(station.title);
    let first_line = h_flex().h(row).child(wikipedia(station, window));
    let heading = h_flex().items_start().gap(Space::Small).child(title).child(first_line);
    let detail = h_flex()
        .gap(Space::Small)
        .typeset(Type::Detail, window)
        .text_color(look::colors(cx).text_muted)
        .child(country(station, window, cx))
        .child("·")
        .child("Train station");
    let map = Map::new(station, journey.zoom, journey.pulse);
    look::card(CardKind::Over, CardWidth::Regular)
        .region(Region::WorkspaceCard)
        .child(h_flex().child(back))
        .child(map.picture(journey.rings, window, cx))
        .child(v_flex().child(heading).child(detail))
        .child(div().text_color(look::colors(cx).text_muted).child(station.story))
}

pub(crate) fn country(station: Station, window: &Window, cx: &App) -> Div {
    let text = div().typeset_code(window, cx).text_color(look::colors(cx).current).child(station.country);
    let flag = SharedString::from(station.flag());
    let run = TextRun { len: flag.len(), font: font(Type::Body.family(cx)), ..TextRun::default() };
    let line = window.text_system().layout_line(flag.clone(), Type::Body.size(window), &[run], None);
    if !single_emoji(&line) {
        return text;
    }
    h_flex().items_center().gap(Space::XSmall).child(div().typeset(Type::Body, window).child(flag)).child(text)
}

// Some fonts draw the two letters separately or substitute a missing glyph.
fn single_emoji(line: &LineLayout) -> bool {
    let [run] = line.runs.as_slice() else { return false };
    matches!(&*run.glyphs, [glyph] if glyph.is_emoji && glyph.id != GlyphId(0))
}

pub(crate) fn wikipedia(station: Station, window: &Window) -> look::Button {
    let size = ControlSize::Small;
    look::button("station-wikipedia", ButtonKind::Quiet, size, "Wikipedia")
        .after(Icon::new(IconName::ArrowUpRight).sized(size.icon_with_words(), window))
        .stands_out(&[Side::Right])
        .tooltip(format!("Open {} on Wikipedia", station.title))
        .on_click(move |_, _, cx| cx.open_url(&station.url()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_is_omitted_when_the_font_draws_letters_or_a_missing_glyph() {
        use gpui_kit::{FontId, Point, ShapedGlyph, ShapedRun};

        let glyph = ShapedGlyph { id: GlyphId(1), position: Point::default(), index: 0, is_emoji: true };
        let line = |glyphs: Vec<ShapedGlyph>| LineLayout {
            runs: vec![ShapedRun { font_id: FontId(0), glyphs: glyphs.into_iter().collect() }],
            ..LineLayout::default()
        };
        assert!(single_emoji(&line(vec![glyph.clone()])));
        assert!(!single_emoji(&line(vec![glyph.clone(), glyph.clone()])));
        assert!(!single_emoji(&line(vec![ShapedGlyph { id: GlyphId(0), ..glyph }])));
        assert!(!single_emoji(&line(vec![ShapedGlyph { is_emoji: false, ..glyph }])));
        assert!(!single_emoji(&LineLayout::default()));
    }

    #[test]
    fn the_pulse_starts_halfway_through_the_zoom_and_finishes_after_it() {
        let halfway = Journey::at(SCROLL / 2);
        assert!(halfway.zoom > 0.0 && halfway.zoom < 1.0);
        assert!(halfway.pulse.abs() < f32::EPSILON);
        let arrived = Journey::at(SCROLL);
        assert!((arrived.zoom - 1.0).abs() < f32::EPSILON);
        assert!(arrived.pulse > 0.0 && arrived.pulse < 1.0);
        assert!((Journey::at(SCROLL + SCROLL / 2).pulse - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn the_rings_keep_their_rhythm_after_the_map_arrives() {
        let arrival = Journey::arrival();
        let still = |rings: Rings| rings.inner.abs() < f32::EPSILON && rings.outer.abs() < f32::EPSILON;
        assert!(still(Journey::at(arrival).rings));
        let first = Journey::at(arrival + SCROLL / 2).rings;
        assert!(first.inner > 0.0 && first.outer.abs() < f32::EPSILON);
        for beat in [0, 1, 3, 100_000] {
            let start = arrival + BEAT * beat;
            let first_inside = Journey::at(start + SCROLL / 2).rings;
            assert!((first_inside.inner - first.inner).abs() < f32::EPSILON);
            assert!(first_inside.outer.abs() < f32::EPSILON);
            let peak = Journey::at(arrival + BEAT * beat + BEAT / 2);
            assert!((peak.zoom - 1.0).abs() < f32::EPSILON && (peak.pulse - 1.0).abs() < f32::EPSILON);
            assert!((peak.rings.inner - 1.0).abs() < f32::EPSILON);
            assert!(peak.rings.outer > 0.0 && peak.rings.outer < peak.rings.inner);
        }
    }
}
