use std::time::Duration;

use gpui_kit::IntoElement as _;
use look::motion::SCROLL;
use look::on_boards::Undecided;

use crate::Station;
use crate::stations::{Journey, back, station_card};

#[derive(Clone, Copy)]
pub enum StationView {
    Approach,
    Arrival,
    Station,
}

#[expect(clippy::expect_used, reason = "this board needs the Barcelona Sants fixture")]
pub fn station_view(view: StationView) -> Undecided {
    Undecided::new(move |window, cx| {
        let frame = match view {
            StationView::Approach => Journey::at(Duration::ZERO),
            StationView::Arrival => Journey::at(SCROLL * 2 / 3),
            StationView::Station => Journey::at(Journey::arrival()),
        };
        let station = Station::for_workspace("sants-4").expect("Barcelona Sants");
        station_card(station, frame, back(), window, cx).into_any_element()
    })
}
