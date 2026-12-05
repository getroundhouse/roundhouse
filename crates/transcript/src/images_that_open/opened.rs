//! Opened, an image is over the window, as big as it is up to what fits, so the chat doesn't move under it however far
//! from the bottom its row is. It's in the view an image zooms and moves in wherever it's opened.

use std::sync::Arc;

use gpui_kit::component::v_flex;
use gpui_kit::{
    App, AppContext as _, ClickEvent, Context, Entity, FocusHandle, Image, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, RenderImage, StatefulInteractiveElement as _, Styled as _, Task,
    TestSupportExt as _, Window, div, px,
};
use image_view::{ImageView, Tiled};
use look::{Hand as _, Shaped as _};

use super::held::{Decoded, Held};
use super::room::room;

/// How far the pointer moves between pressing and letting go before it has dragged the image rather than clicked it.
const A_DRAG: Pixels = px(4.);

pub(super) fn open(image: Held, covers: (u32, u32), window: &mut Window, cx: &mut App) {
    let opened = cx.new(|cx| Opened::new(image, covers, window, cx));
    let focus = opened.read(cx).focus.clone();
    look::open_plain_dialog(window, cx, move |window, _| {
        // Sized again as the window is resized, so it always fits.
        look::plain_dialog(opened.clone(), room(window).width).centered()
    });
    // After opening, which focuses the dialog itself, so the image's keys reach the view.
    focus.focus(window, cx);
}

struct Opened {
    view: Entity<ImageView>,
    focus: FocusHandle,
    /// The tiles the image was cut into as it opened, which the GPU lets go of as it closes.
    cut: Option<Tiled>,
    _cutting: Task<()>,
}

/// What an opened image's tiles are cut from.
enum From {
    /// Its pixels, which were already decoded to draw it in the column.
    Drawn(Arc<RenderImage>),
    /// Its bytes, when the column draws a smaller copy, or hasn't drawn it.
    Read(Arc<Image>),
}

impl From {
    /// `None` if it can't be decoded, or it plays, since its tiles would hold only its first frame.
    fn cut(&self) -> Option<Tiled> {
        match self {
            From::Drawn(drawn) => (drawn.frame_count() == 1).then(|| Tiled::cut_drawn(drawn)).flatten(),
            From::Read(image) => {
                let format = image::guess_format(image.bytes()).ok()?;
                image_view::decoded(format, image.bytes()).map(Tiled::cut)
            }
        }
    }
}

impl Opened {
    /// Shows at once what the column drew, and then the image cut into tiles, which takes a while for a big one: only
    /// tiles draw one too big to be one picture, and only their smaller copies keep thin lines whole zoomed out.
    fn new(image: Held, covers: (u32, u32), window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (now, from) = match image {
            Held::Carried(image) => match image.clone().get_render_image(window, cx) {
                Some(drawn) => (Some(drawn.clone()), From::Drawn(drawn)),
                None => (None, From::Read(image)),
            },
            Held::Decoded(Decoded { drawn, whole: Some(whole) }) => (Some(drawn), From::Read(whole)),
            Held::Decoded(Decoded { drawn, whole: None }) => (Some(drawn.clone()), From::Drawn(drawn)),
        };
        let view = cx.new(|cx| {
            let mut view = ImageView::new();
            if let Some(now) = now {
                view.show(Tiled::whole(now), covers, cx);
            }
            view
        });
        let cutting = cx.spawn(async move |this, cx| {
            let Some(cut) = cx.background_spawn(async move { from.cut() }).await else { return };
            let _ = this.update(cx, |this, cx| {
                this.view.update(cx, |view, cx| view.show(cut.clone(), covers, cx));
                this.cut = Some(cut);
            });
        });
        cx.on_release(|this, cx| {
            if let Some(cut) = &this.cut {
                cut.release(cx);
            }
        })
        .detach();
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        Self { view, focus: cx.focus_handle(), cut: None, _cutting: cutting }
    }
}

impl Render for Opened {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (colors, room) = (look::colors(cx), room(window));
        let said =
            self.view.read(cx).zoom_said().map(|said| div().flex_none().text_color(colors.text_muted).child(said));
        let zoom = gpui_kit::component::h_flex()
            .gap(look::Space::Large)
            .children(said)
            .child(ImageView::zoom_switch(&self.view, cx));
        let bar = look::bar(look::BarKind::Words, look::BarSize::Regular).end(zoom);
        // A click closes it, as Escape does, unless the pointer dragged the image on the way.
        let picture = div().id("opened-image").flex_1().min_h_0().w_full().hand().child(self.view.clone()).on_click(
            |click: &ClickEvent, window, cx| {
                if !dragged(click) {
                    look::close_dialog(window, cx);
                }
            },
        );
        ImageView::hearing_keys(&self.view, v_flex().id("opened-picture").track_focus(&self.focus))
            .w(room.width)
            .h(room.height)
            .bg(colors.inset)
            .border(look::EDGE)
            .border_color(colors.edge)
            .corners(look::Corner::Card)
            .overflow_hidden()
            .child(bar)
            .child(picture)
            // Nothing a person sees says the tiles have come, which they do from another thread, so a test that
            // looks at what they draw waits for this.
            .children(self.cut.is_some().then(|| div().id("opened-in-tiles").absolute().size_0().test_support()))
            .test_support()
    }
}

fn dragged(click: &ClickEvent) -> bool {
    match click {
        ClickEvent::Mouse(click) => {
            let moved = click.up.position - click.down.position;
            moved.x.abs() > A_DRAG || moved.y.abs() > A_DRAG
        }
        ClickEvent::Keyboard(_) | ClickEvent::Touch(_) => false,
    }
}
