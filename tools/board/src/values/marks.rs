use gpui_kit::component::h_flex;
use gpui_kit::{AnyElement, App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, px};
use look::{AppIconSize, AppIconStyle, Signal, Size, Space};

use super::table::Columns;

const COLUMNS: Columns = Columns { name: 180.0, sample: 1180.0, written: 240.0, row: 0.0 };
/// Room above and below the tallest sample in a row.
const ROOM: f32 = 32.0;

/// The mark at work and at rest, then the app icon at every size macOS keeps, at rest, and on an iPhone, each at its
/// true size.
pub(super) fn drawn(window: &Window, cx: &App) -> Div {
    let sample = |samples: Vec<AnyElement>| {
        h_flex().w(px(COLUMNS.sample)).flex_none().items_end().gap(Space::XLarge).children(samples)
    };
    let tall = |points: f32| points + ROOM * 2.0;
    let icon = |style, size: AppIconSize| look::app_icon(style, size, cx).into_any_element();
    let at_work = AppIconSize::ALL.iter().map(|&size| icon(AppIconStyle::Working, size)).collect();
    let largest = f32::from(AppIconSize::Px1024.pixels()) / 2.0;
    let resting = f32::from(AppIconSize::Px256.pixels()) / 2.0;
    COLUMNS.of(
        [
            COLUMNS.row_as_tall_as(
                tall(Size::Row.width(window) / px(1.0)),
                "The mark",
                sample(vec![
                    look::chat_mark(Signal::Working, Size::Row, cx).into_any_element(),
                    look::chat_mark(Signal::Idle, Size::Row, cx).into_any_element(),
                ]),
                "At work, with the agent's light, and at rest",
                window,
                cx,
            ),
            COLUMNS.row_as_tall_as(
                tall(largest),
                "The app icon",
                sample(at_work),
                "At work, at each size macOS keeps, from 16 to 1024 pixels",
                window,
                cx,
            ),
            COLUMNS.row_as_tall_as(
                tall(resting),
                "At rest",
                sample(vec![icon(AppIconStyle::Idle, AppIconSize::Px256)]),
                "The second style, without the light",
                window,
                cx,
            ),
            COLUMNS.row_as_tall_as(
                tall(largest),
                "On an iPhone",
                sample(vec![look::phone_icon(cx).into_any_element()]),
                "The tile fills the icon, which iOS rounds",
                window,
                cx,
            ),
        ],
        cx,
    )
}

pub(super) fn tasks(_window: &Window, cx: &App) -> Div {
    let row = || h_flex().gap(Space::Medium);
    gpui_kit::component::v_flex()
        .gap(Space::Medium)
        .child(row().child(look::task_ring(look::TaskRing::Running, cx)).child("A background task running"))
        .child(row().child(look::task_ring(look::TaskRing::Watching, cx)).child("A monitor watching"))
        .child(row().child(look::robot_at_work(cx)).child("A subagent at work"))
}
