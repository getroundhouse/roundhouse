//! An image that zooms and moves under the pointer, the wheel and the keys, in whatever room its host gives it.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::h_flex;
use gpui_kit::{
    App, AvailableSpace, Bounds, ContentMask, Context, Entity, Hitbox, HitboxBehavior, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, PinchEvent, Pixels, Point, Render,
    ScrollEvent, Styled, TestSupportExt as _, WeakEntity, Window, canvas, div, point, px, size,
};

use crate::keys::{KEY_CONTEXT, ZoomIn, ZoomOut, ZoomToActualSize, ZoomToFit};
use crate::picture::{Picture, PixelSize, edged};
use crate::zoom::{Laid, Ratio, Step, Zoom};

/// The room the image moves in, which hears the wheel.
pub const VIEW_ID: &str = "image-view";
/// The image with its edge, wherever in the room it's drawn.
pub const IMAGE_ID: &str = "image-view-image";
/// What a bar says the zoom is.
pub const ZOOM_SAID_ID: &str = "image-zoom-said";

/// Where the view last drew its image, in the window, and the screen's pixels to a point there.
type Room = Rc<Cell<Option<(Bounds<Pixels>, f32)>>>;

/// Its host lets go of the picture, since the host may draw it elsewhere too.
pub struct ImageView {
    shown: Option<Shown>,
    zoom: Zoom,
    /// Known once the image has been drawn, since only layout says how much room there is.
    room: Room,
    /// Where the pointer was last, while it's held down on the image.
    held_at: Option<Point<Pixels>>,
}

struct Shown {
    picture: Picture,
    size: PixelSize,
}

impl ImageView {
    /// Shows nothing until it's given a picture.
    pub fn new() -> Self {
        Self { shown: None, zoom: Zoom::default(), room: Room::default(), held_at: None }
    }

    /// Keeps the zoom and the part that shows, so an image read again shows what changed where it was being looked at.
    pub fn show(&mut self, picture: Picture, size: PixelSize, cx: &mut Context<Self>) {
        self.shown = Some(Shown { picture, size });
        cx.notify();
    }

    /// Shows nothing, and the next picture fitted.
    pub fn start_over(&mut self, cx: &mut Context<Self>) {
        *self = Self::new();
        cx.notify();
    }

    /// What a bar says of the zoom, as `50%`. `None` until the image has been drawn.
    pub fn zoom_said(&self) -> Option<String> {
        let (laid, _) = self.laid()?;
        Some(laid.ratio(self.zoom).said())
    }

    /// The zoom for a bar: what it is now, close beside the switch that changes it, so the two read as one thing and
    /// the number isn't taken for more of what the bar says of the file.
    pub fn zoom_control(view: &Entity<Self>, cx: &App) -> impl IntoElement + use<> {
        let muted = look::colors(cx).text_muted;
        let said = view.read(cx).zoom_said();
        let said = said.map(|said| div().id(ZOOM_SAID_ID).text_color(muted).child(said).test_support());
        h_flex().flex_none().gap(look::Space::Small).children(said).child(Self::zoom_switch(view, cx))
    }

    /// Fitted and at its own pixels, each a click away. Both are on for an image that fits the room at its own pixels.
    fn zoom_switch(view: &Entity<Self>, cx: &App) -> look::Switch {
        let this = view.read(cx);
        let actual = this.laid().is_some_and(|(laid, _)| laid.ratio(this.zoom).is(Ratio::ACTUAL));
        let (fits, shows) = (view.downgrade(), view.downgrade());
        look::switch(look::SwitchKind::Tracked)
            .words("image-fit", "Fit", this.zoom == Zoom::Fit, move |_, cx| {
                let _ = fits.update(cx, Self::fit);
            })
            .words("image-actual-size", Ratio::ACTUAL.said(), actual, move |_, cx| {
                let _ = shows.update(cx, Self::show_actual_size);
            })
    }

    /// Gives `root` the image's keys. `root` is whichever of the host's elements has the keyboard while the image
    /// shows.
    pub fn hearing_keys<E: InteractiveElement>(view: &Entity<Self>, root: E) -> E {
        let (zoom_in, zoom_out, fit, actual) = (view.clone(), view.clone(), view.clone(), view.clone());
        root.key_context(KEY_CONTEXT)
            .on_action(move |_: &ZoomIn, _, cx| zoom_in.update(cx, |t, cx| t.step(Step::In, cx)))
            .on_action(move |_: &ZoomOut, _, cx| zoom_out.update(cx, |t, cx| t.step(Step::Out, cx)))
            .on_action(move |_: &ZoomToFit, _, cx| fit.update(cx, Self::fit))
            .on_action(move |_: &ZoomToActualSize, _, cx| actual.update(cx, Self::show_actual_size))
    }

    /// The image that shows, in the room it was last drawn in. `None` until it's been drawn.
    fn laid(&self) -> Option<(Laid, Bounds<Pixels>)> {
        let image = self.shown.as_ref()?.size;
        let (room, scale_factor) = self.room.get()?;
        Some((Laid { image, room: room.size, scale_factor }, room))
    }

    fn zoom_to(&mut self, zoom: impl FnOnce(&Laid, Zoom, Bounds<Pixels>) -> Zoom, cx: &mut Context<Self>) {
        let Some((laid, room)) = self.laid() else { return };
        let zoom = zoom(&laid, self.zoom, room);
        if zoom != self.zoom {
            self.zoom = zoom;
            cx.notify();
        }
    }

    fn step(&mut self, step: Step, cx: &mut Context<Self>) {
        self.zoom_to(|laid, zoom, _| laid.stepped(zoom, step), cx);
    }

    fn fit(&mut self, cx: &mut Context<Self>) {
        self.zoom_to(|_, _, _| Zoom::Fit, cx);
    }

    fn show_actual_size(&mut self, cx: &mut Context<Self>) {
        self.zoom_to(|laid, zoom, _| laid.actual(zoom), cx);
    }

    /// The wheel moves the image, and zooms it about the pointer with Cmd held, or Ctrl off the Mac.
    fn wheeled(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (turned, zooms) = (event.delta.pixel_delta(window.line_height()), event.modifiers.secondary(cx));
        self.zoom_to(
            |laid, zoom, room| {
                if zooms {
                    laid.wheeled(zoom, event.position - room.origin, turned.y)
                } else {
                    laid.moved(zoom, turned)
                }
            },
            cx,
        );
    }

    fn pinched(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        self.zoom_to(|laid, zoom, room| laid.pinched(zoom, event.position - room.origin, event.delta), cx);
    }

    fn pressed(&mut self, event: &MouseDownEvent, _: &mut Window, _: &mut Context<Self>) {
        self.held_at = Some(event.position);
    }

    /// The image follows the pointer while it's held, wherever in the window it goes.
    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(was) = self.held_at else { return };
        // A release the window never heard of, such as one outside it, ends the hold too.
        if event.pressed_button != Some(MouseButton::Left) {
            self.held_at = None;
            return;
        }
        self.held_at = Some(event.position);
        self.zoom_to(|laid, zoom, _| laid.moved(zoom, event.position - was), cx);
    }

    fn picture(&self, shown: &Shown, cx: &mut Context<Self>) -> impl IntoElement + Styled + use<> {
        let (zoom, known, view) = (self.zoom, self.room.clone(), cx.weak_entity());
        let (picture, its_size) = (shown.picture.clone(), shown.size);
        canvas(
            move |room, window, cx| {
                let scale_factor = window.scale_factor();
                // A bar says the zoom, which it can't work out until the room is known, so it's drawn again.
                if known.replace(Some((room, scale_factor))) != Some((room, scale_factor)) {
                    window.request_animation_frame();
                }
                let laid = Laid { image: its_size, room: room.size, scale_factor };
                let origin = room.origin + laid.origin(zoom) - point(look::EDGE, look::EDGE);
                // On a whole pixel of the screen, so an image at its own pixels has each on one of the screen's.
                let on_a_pixel = |at: Pixels| px((f32::from(at) * scale_factor).round() / scale_factor);
                let origin = point(on_a_pixel(origin.x), on_a_pixel(origin.y));
                let image = edged(picture.framed(its_size, laid.scale(zoom), cx), cx);
                let shown = div().id(IMAGE_ID).child(image).test_support();
                let (mut shown, as_big_as_it_is) = (shown.into_any_element(), AvailableSpace::MinContent);
                window.with_content_mask(Some(ContentMask { bounds: room }), |window| {
                    shown.prepaint_as_root(origin, size(as_big_as_it_is, as_big_as_it_is), window, cx);
                });
                (shown, window.insert_hitbox(room, HitboxBehavior::Normal))
            },
            move |room, (mut shown, over), window, cx| {
                window.with_content_mask(Some(ContentMask { bounds: room }), |window| shown.paint(window, cx));
                hear_the_pointer(view, over, window);
            },
        )
    }
}

impl Default for ImageView {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for ImageView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(VIEW_ID)
            .size_full()
            .on_scroll(cx.listener(Self::wheeled))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .children(self.shown.as_ref().map(|shown| self.picture(shown, cx).size_full()))
            .test_support()
    }
}

/// Hears what the image's own element can't: the pointer once it's left the image with its button held, and a pinch.
fn hear_the_pointer(view: WeakEntity<ImageView>, over: Hitbox, window: &mut Window) {
    let (moves, lets_go, pinches) = (view.clone(), view.clone(), view);
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase.bubble() {
            let _ = moves.update(cx, |t, cx| t.dragged(event, cx));
        }
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase.bubble() && event.button == MouseButton::Left {
            let _ = lets_go.update(cx, |t, _| t.held_at = None);
        }
    });
    // Whatever was pressed last, as the wheel is heard: an element hears a pinch only once the pointer has moved
    // since the last key, so one right after a key that zooms would do nothing.
    window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
        if phase.bubble() && over.should_handle_scroll(window) {
            let _ = pinches.update(cx, |t, cx| t.pinched(event, cx));
        }
    });
}
