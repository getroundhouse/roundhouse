use gpui_kit::{Pixels, px};

use super::{BarSize, RowSize};
use crate::ControlSize;
use crate::dimensions::Reach;

/// The least room a button has above and below it, so it doesn't touch the edges of what it's set in.
const ROOM: Pixels = px(2.0);

#[test]
fn every_bar_and_row_holds_its_buttons_with_room_above_and_below() {
    for reach in Reach::ALL {
        let held = |height: Pixels, button: ControlSize| height - button.height_at(reach) >= ROOM * 2.0;

        for &size in BarSize::ALL {
            let button = match size {
                BarSize::Small => ControlSize::Small,
                BarSize::Regular => ControlSize::Regular,
            };
            let room = size.height_at(reach) - crate::EDGE;
            assert!(held(room, button), "a {size:?} bar holds a {button:?} button at {reach:?}");
        }
        for &size in RowSize::ALL {
            assert!(
                held(size.height_at(reach), ControlSize::Small),
                "a {size:?} row holds a small button at {reach:?}"
            );
        }
    }
}
