use std::sync::atomic::{AtomicU8, Ordering};

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels,
    Style, Window,
};

/// Which device what's drawn is for. A window is given one as it opens, with [`Reach::give_to`], and a size asks the
/// window for it, with [`Reach::of`], so part of a window can be drawn for another, with [`Reach::around`].
///
/// A size that doesn't ask a window yet reads the one chosen for the whole process, with [`Reach::choose`], which is
/// `Desk` until then. So a window's reach is the process's: the desktop app and its tests `Desk`, and the iOS app and
/// its tests `Handheld`. *Unconfirmed.*
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    Desk,
    Handheld,
}

static CHOSEN: AtomicU8 = AtomicU8::new(Reach::Desk.code());

impl Reach {
    #[cfg(test)]
    pub(crate) const ALL: [Reach; 2] = [Reach::Desk, Reach::Handheld];

    /// The reach what's being drawn in `window` is for: the nearest [`Reach::around`]'s, or else the window's. A
    /// handler finds the window's, since it runs after the drawing.
    ///
    /// # Panics
    ///
    /// When the window was given none. A default would draw a desk's sizes on a handheld without saying so.
    #[expect(clippy::expect_used, reason = "whatever opens a window gives it its reach, and this says how")]
    pub fn of(window: &Window) -> Reach {
        *window.context::<Reach>().expect("the window has no reach: whatever opens it calls `Reach::give_to`")
    }

    /// Whatever opens a window calls it before the window's first frame.
    pub fn give_to(self, window: &mut Window) {
        window.set_context(self);
    }

    /// What `build` makes, drawn for this reach whatever the window's is, as a board draws a handheld's button beside
    /// a desk's. `build` runs as it's laid out, so a size it asks for is this reach's too.
    pub fn around<E: IntoElement>(self, build: impl FnOnce(&mut Window, &mut App) -> E + 'static) -> Around {
        Around { reach: self, build: Some(Box::new(|window, cx| build(window, cx).into_any_element())), built: None }
    }

    pub fn now() -> Reach {
        if CHOSEN.load(Ordering::Relaxed) == Reach::Handheld.code() { Reach::Handheld } else { Reach::Desk }
    }

    /// The app calls it once, before [`crate::apply`], which gives the kit's theme the reach's rem.
    pub fn choose(self) {
        CHOSEN.store(self.code(), Ordering::Relaxed);
    }

    const fn code(self) -> u8 {
        match self {
            Reach::Desk => 0,
            Reach::Handheld => 1,
        }
    }
}

type Build = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

/// What [`Reach::around`] makes.
pub struct Around {
    reach: Reach,
    build: Option<Build>,
    built: Option<AnyElement>,
}

impl Element for Around {
    type PrepaintState = ();
    type RequestLayoutState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout = window.with_context(self.reach, |window| {
            if let Some(build) = self.build.take() {
                self.built = Some(build(window, cx));
            }
            match &mut self.built {
                Some(built) => built.request_layout(window, cx),
                None => window.request_layout(Style::default(), [], cx),
            }
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(built) = &mut self.built {
            window.with_context(self.reach, |window| built.prepaint(window, cx));
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(built) = &mut self.built {
            window.with_context(self.reach, |window| built.paint(window, cx));
        }
    }
}
