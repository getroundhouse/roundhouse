//! A moving mark asks for each frame from the view it's painted in, so one inside a cached view would draw all of that
//! view again on every frame, and one the cache painted would stop moving. So a cached view leaves room for its moving
//! marks, and the view around it, which isn't cached, paints them there.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{App, Bounds, ContentMask, IntoElement, Pixels, Styled, Window, canvas};

use crate::mark::{self, MarkBox, Signal, Size, Tall};
use crate::robot;
use crate::task_ring::{self, TaskRing};
use crate::work::Work;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Moving {
    /// A workspace's or a chat's mark, inline, as [`crate::mark`] draws it. A chat's work is [`Work::NoPr`].
    Mark(Signal, Work),
    TaskRing(TaskRing),
    Robot,
}

impl Moving {
    fn paint(self, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) -> bool {
        match self {
            Moving::Mark(signal, work) => mark::paint_mark(signal, work, bounds, window, cx),
            Moving::TaskRing(ring) => task_ring::paint_task_ring(ring, bounds, window, cx),
            Moving::Robot => robot::paint_robot(bounds, window, cx),
        }
    }

    fn sized<E: Styled + IntoElement + 'static>(self, room: E) -> MarkBox<E> {
        match self {
            Moving::Mark(..) => MarkBox::new(room, Size::Inline, Tall::AsTheFan),
            Moving::TaskRing(_) | Moving::Robot => task_ring::sized(room),
        }
    }
}

#[derive(Clone, Default)]
pub struct MovingMarks(Rc<RefCell<Vec<Room>>>);

struct Room {
    mark: Moving,
    bounds: Bounds<Pixels>,
    shown: ContentMask<Pixels>,
}

impl MovingMarks {
    /// Called as the cached view draws again. A view painted from its cache leaves room for none, so its marks stay
    /// where they were.
    pub fn draw_again(&self) {
        self.0.borrow_mut().clear();
    }

    pub fn room(&self, mark: Moving) -> impl IntoElement {
        let rooms = self.0.clone();
        let room = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                rooms.borrow_mut().push(Room { mark, bounds, shown: window.content_mask() });
            },
        );
        mark.sized(room)
    }

    /// Goes after the cached view, over the same place and as big as it is, in the view around it.
    pub fn over(&self) -> impl IntoElement {
        let rooms = self.0.clone();
        canvas(
            |_, _, _| {},
            move |_, (), window, cx| {
                let mut moves = false;
                for room in rooms.borrow().iter() {
                    let shown = Some(room.shown);
                    moves |= window.with_content_mask(shown, |window| room.mark.paint(room.bounds, window, cx));
                }
                if moves {
                    window.request_animation_frame();
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}
