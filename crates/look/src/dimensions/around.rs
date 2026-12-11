use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels,
    Style, Window,
};

/// What part of a window can be drawn for, whatever the window was given: a value of one dimension, such as
/// `Reach::Handheld`, or a [`crate::Combination`], which is one of each.
pub trait DrawnFor: Copy + 'static {
    /// Runs a step of drawing for this, so what asks the window finds it.
    fn drawing<R>(self, window: &mut Window, step: impl FnOnce(&mut Window) -> R) -> R;

    /// What `build` makes, drawn for this whatever the window's combination is, as a board draws a handheld's button
    /// beside a desk's. `build` runs as it's laid out, so what it asks the window finds this too.
    fn around<E: IntoElement>(self, build: impl FnOnce(&mut Window, &mut App) -> E + 'static) -> Around<Self> {
        Around {
            drawn_for: self,
            build: Some(Box::new(|window, cx| build(window, cx).into_any_element())),
            built: None,
        }
    }
}

type Build = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

/// What [`DrawnFor::around`] makes.
pub struct Around<D> {
    drawn_for: D,
    build: Option<Build>,
    built: Option<AnyElement>,
}

impl<D: DrawnFor> Element for Around<D> {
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
        let layout = self.drawn_for.drawing(window, |window| {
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
            self.drawn_for.drawing(window, |window| built.prepaint(window, cx));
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
            self.drawn_for.drawing(window, |window| built.paint(window, cx));
        }
    }
}
