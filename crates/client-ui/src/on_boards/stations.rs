use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{ButtonKind, CardKind, CardWidth, ControlSize, IconSizing as _, Side, Type, Typeset as _};

use super::map::Map;

const STATION: &str = "Barcelona Sants";
const STORY: &str = "Every platform is underground. The hotel upstairs looks like a space station.";
const ARTICLE: &str = "https://en.wikipedia.org/wiki/Barcelona_Sants_railway_station";

pub(super) fn train() -> look::Button {
    look::icon_button("station", ButtonKind::Faint, ControlSize::Small, IconName::TrainFront)
        .accessibility_label("Show Barcelona Sants on the map")
}

pub(super) fn train_with_name(window: &Window) -> look::Button {
    let size = ControlSize::Small;
    look::button("station", ButtonKind::Quiet, size, STATION)
        .icon(IconName::TrainFront)
        .after(Icon::new(IconName::ChevronRight).sized(size.icon_with_words(), window))
        .accessibility_label("Show Barcelona Sants on the map")
}

#[derive(Clone, Copy)]
pub enum StationView {
    Approach,
    Arrival,
    Station,
}

pub fn station_view(view: StationView) -> Undecided {
    Undecided::new(move |window, cx| {
        match view {
            StationView::Approach => card(Map::new(0.0, 0.0), window, cx),
            // The eased positions 200 ms into the zoom and 50 ms into the pulse.
            StationView::Arrival => card(Map::new(0.963, 0.421), window, cx),
            StationView::Station => card(Map::new(1.0, 1.0), window, cx),
        }
        .into_any_element()
    })
}

fn card(map: Map, window: &Window, cx: &App) -> look::Card {
    let back = look::button("workspace", ButtonKind::Quiet, ControlSize::Small, "Workspace details")
        .icon(IconName::ChevronLeft)
        .stands_out(&[Side::Left]);
    let navigation = h_flex().justify_between().child(back).child(wikipedia(window));
    let title = div().typeset(Type::PageTitle, window).child(STATION);
    look::card(CardKind::Over, CardWidth::Regular)
        .child(navigation)
        .child(map.picture(window, cx))
        .child(v_flex().child(title).child(location(window, cx)))
        .child(story(cx))
}

fn wikipedia(window: &Window) -> look::Button {
    let size = ControlSize::Small;
    look::button("wikipedia", ButtonKind::Quiet, size, "Wikipedia")
        .after(Icon::new(IconName::ArrowUpRight).sized(size.icon_with_words(), window))
        .stands_out(&[Side::Right])
        .tooltip("Open Barcelona Sants on Wikipedia")
        .on_click(|_, _, cx| cx.open_url(ARTICLE))
}

fn location(window: &Window, cx: &App) -> Div {
    div().typeset_code(window, cx).text_color(look::colors(cx).current).child("Spain   ·   41.38° N   2.14° E")
}

fn story(cx: &App) -> Div {
    div().text_color(look::colors(cx).text_muted).child(STORY)
}
