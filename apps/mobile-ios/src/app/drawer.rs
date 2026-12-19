use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, BackGestureEvent, BackGesturePhase, Context, DispatchPhase, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Role, ScrollEvent, ScrollSource, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, TouchPhase, Window, canvas, div, px,
};
use look::motion::Sliding;

use super::{Followed, MobileApp, Open};
use crate::safe_area;

const TOP_GAP: Pixels = px(54.0);
const BOTTOM_GAP: Pixels = px(40.0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Chat,
    Drawer,
    Home,
}

pub(super) struct Drawer {
    place: Place,
    slide: Sliding,
}

impl Place {
    fn offset(self, width: Pixels) -> Pixels {
        match self {
            Self::Chat => px(0.0),
            Self::Drawer => width - (width * 0.185).clamp(px(44.0), px(74.0)),
            Self::Home => width,
        }
    }
}

impl Drawer {
    pub(super) fn opening(open: &Open, window: &Window, cx: &App) -> Self {
        let from =
            if open.searching { Place::Home } else { open.chat.as_ref().map_or(Place::Home, |open| open.drawer.place) };
        let mut slide = Sliding::at(f32::from(from.offset(safe_area::width(window, cx))));
        slide.go(0.0, cx);
        Self { place: Place::Chat, slide }
    }

    fn offset(&self, width: Pixels, dragging: bool, window: &mut Window, cx: &App) -> Pixels {
        if self.slide.moving(cx) || dragging { px(self.slide.draw(window, cx)) } else { self.place.offset(width) }
    }
}

pub(super) enum Pan {
    /// Touching during momentum stops it before the finger has moved.
    Waiting,
    Across {
        to: Place,
        distance: Pixels,
    },
    Pull(Pixels),
}

impl MobileApp {
    pub(super) fn drawer_open(&self) -> bool {
        !self.open.searching && self.open.chat.as_ref().is_some_and(|chat| chat.drawer.place == Place::Drawer)
    }

    pub(super) fn drawer_header(&self) -> bool {
        self.drawer_open() || matches!(self.open.pan, Some(Pan::Across { to: Place::Drawer, .. }))
    }

    pub(super) fn finish_dismissal(&mut self, cx: &App) {
        if self.open.chat.as_ref().is_some_and(|chat| chat.drawer.place == Place::Home && !chat.drawer.slide.moving(cx))
        {
            self.open.chat = None;
        }
    }

    pub(super) fn settle(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        self.open.pan = None;
        let Some(open) = self.open.chat.as_mut() else { return };
        let drawer = &mut open.drawer;
        if drawer.place != place {
            window.blur(cx);
            open.chat.update(cx, |chat, cx| chat.behind_drawer(place != Place::Chat, cx));
            drawer.place = place;
        }
        drawer.slide.go(f32::from(place.offset(safe_area::width(window, cx))), cx);
        if place == Place::Home {
            self.left_on(None);
        }
        cx.notify();
    }

    fn drag(&mut self, offset: Pixels, cx: &mut Context<Self>) {
        if !cx.reduce_motion()
            && let Some(open) = &mut self.open.chat
        {
            open.drawer.slide = Sliding::at(f32::from(offset));
            cx.notify();
        }
    }

    fn edge(&mut self, e: &BackGestureEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.phase {
            BackGesturePhase::Started => self.open.pan = Some(Pan::Across { to: Place::Drawer, distance: px(0.0) }),
            BackGesturePhase::Progressed => {
                let width = safe_area::width(window, cx);
                self.drag((window.viewport_size().width * e.progress).min(Place::Drawer.offset(width)), cx);
            }
            BackGesturePhase::Committed => self.settle(Place::Drawer, window, cx),
            BackGesturePhase::Cancelled => self.settle(Place::Chat, window, cx),
        }
    }

    fn start_pan(&self, e: &ScrollEvent, window: &Window, cx: &App) -> Option<Pan> {
        let delta = e.delta.pixel_delta(window.line_height());
        let drawer = self.drawer_open();
        if self.open.searching || self.open.chat.as_ref().is_some_and(|o| o.chat.read(cx).has_dictation_sheet(cx)) {
            return None;
        }
        if delta.x == px(0.0) && delta.y == px(0.0) {
            return Some(Pan::Waiting);
        }
        let strip = drawer && {
            let x = e.position.x - safe_area::insets(window, cx).safe_area.left;
            let width = safe_area::width(window, cx);
            (Place::Drawer.offset(width)..width).contains(&x)
        };
        if strip && !(TOP_GAP..window.viewport_size().height - BOTTOM_GAP).contains(&e.position.y) {
            return None;
        }
        if delta.y > px(0.0) && !strip && (drawer || self.open.chat.is_none()) && self.open.scroll.offset().y >= px(0.0)
        {
            return Some(Pan::Pull(px(0.0)));
        }
        let place = self.open.chat.as_ref()?.drawer.place;
        let to = match place {
            Place::Chat if delta.x > px(0.0) => Place::Drawer,
            Place::Drawer if delta.x < px(0.0) => Place::Chat,
            Place::Drawer if strip && delta.x > px(0.0) => Place::Home,
            Place::Chat | Place::Drawer | Place::Home => return None,
        };
        Some(Pan::Across { to, distance: px(0.0) })
    }

    fn pan(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if e.source != ScrollSource::Touch {
            return;
        }
        // Choose a single destination when the finger first moves. Only a new touch can go further.
        if e.touch_phase == TouchPhase::Started || matches!(self.open.pan, Some(Pan::Waiting)) {
            self.open.pan = self.start_pan(e, window, cx);
        }
        let Some(pan) = self.open.pan.take() else { return };
        cx.stop_propagation();
        let delta = e.delta.pixel_delta(window.line_height());
        let ends = matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
        match pan {
            Pan::Waiting => {
                if !ends {
                    self.open.pan = Some(Pan::Waiting);
                }
            }
            Pan::Pull(previous) => {
                let distance = previous + delta.y;
                if !ends {
                    self.open.pan = Some(Pan::Pull(distance));
                } else if e.touch_phase == TouchPhase::Ended && distance >= px(48.0) {
                    self.focus_search(window, cx);
                }
            }
            Pan::Across { to, distance } => {
                let Some(open) = &self.open.chat else { return };
                let from = open.drawer.place;
                let width = safe_area::width(window, cx);
                let start = from.offset(width);
                let end = to.offset(width);
                let distance = distance + delta.x;
                let x = (start + distance).clamp(start.min(end), start.max(end));
                if ends {
                    let enough = (x - start).abs() >= ((end - start).abs() * 0.35).min(px(64.0));
                    self.settle(if enough && e.touch_phase == TouchPhase::Ended { to } else { from }, window, cx);
                } else {
                    self.open.pan = Some(Pan::Across { to, distance });
                    self.drag(x, cx);
                }
            }
        }
    }

    /// A scrollable transcript takes even a motionless finger lift. Observe the boundaries
    /// before it does, but leave the first movement to anything that scrolls sideways.
    fn boundaries(cx: &Context<Self>) -> impl IntoElement + use<> {
        let listen = cx.listener(|app, e: &ScrollEvent, window, cx| match e.touch_phase {
            TouchPhase::Started => {
                app.open.pan = None;
                if e.delta.pixel_delta(window.line_height()) == gpui_kit::Point::default() {
                    app.open.pan = Some(Pan::Waiting);
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => match app.open.pan {
                Some(Pan::Across { .. }) => app.pan(e, window, cx),
                Some(Pan::Waiting) => app.open.pan = None,
                Some(Pan::Pull(_)) | None => {}
            },
            TouchPhase::Moved => {}
        });
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && event.source == ScrollSource::Touch {
                        listen(event, window, cx);
                    }
                });
            },
        )
        .absolute()
    }

    pub(super) fn navigation(&self, followed: &Followed, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let base = safe_area::screen(window, cx).on_scroll(cx.listener(Self::pan));
        let Some(open) = self.open.chat.as_ref().filter(|_| !self.open.searching) else {
            return base.child(self.workspaces_screen(followed, window, cx)).into_any_element();
        };
        // A screen above the chat takes the whole window and handles its own edge swipe.
        if !open.chat.read(cx).can_reveal_drawer() {
            return open.chat.clone().into_any_element();
        }
        let width = safe_area::width(window, cx);
        let drawer = &open.drawer;
        let dragging = matches!(self.open.pan, Some(Pan::Across { .. }));
        let offset = drawer.offset(width, dragging, window, cx);
        let list = (offset > px(0.0) || self.drawer_open()).then(|| {
            let room = offset.max(Place::Drawer.offset(width)).min(width);
            div().absolute().top_0().left_0().w(room).h_full().child(self.workspaces_screen(followed, window, cx))
        });
        let swipe = drawer.place == Place::Chat && !open.chat.read(cx).has_dictation_sheet(cx);
        // Keep the card raised all the way off screen during the second swipe.
        let progress = (offset / Place::Drawer.offset(width)).clamp(0.0, 1.0);
        let depth = progress * progress * (3.0 - 2.0 * progress);
        let top = TOP_GAP * depth;
        let bottom = BOTTOM_GAP * depth;
        let radius = (px(54.0) - top * 0.4).min(offset);
        // Part of the gap above the card already clears the status bar. Take it out of
        // the header's empty space, keeping the controls below the rounded corner.
        let clear = safe_area::insets(window, cx).safe_area.top;
        let consumed = bottom.min(clear);
        let content = div().absolute().top(-consumed).bottom_0().w_full().child(open.chat.clone());
        let chat =
            look::sliding_panel(content, radius, depth, cx).absolute().top(top).bottom(bottom).left(offset).w(width);
        let strip = (drawer.place == Place::Drawer).then(|| {
            div()
                .id("return-to-chat")
                .absolute()
                .top(top)
                .bottom(bottom)
                .left(offset)
                .right_0()
                .occlude()
                .role(Role::Button)
                .aria_label("Return to chat")
                .test_support()
                .on_scroll(cx.listener(Self::pan))
                .on_click(cx.listener(|app, _, window, cx| app.settle(Place::Chat, window, cx)))
        });
        let panels = div().relative().size_full().overflow_hidden().children(list).child(chat).children(strip);
        base.when(swipe, |root| root.on_back_gesture(cx.listener(Self::edge)))
            .child(Self::boundaries(cx))
            .child(panels)
            .into_any_element()
    }
}
