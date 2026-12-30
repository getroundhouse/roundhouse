use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Sizable as _, Size};
use gpui_kit::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};

use crate::dimensions::{DrawnFor as _, Reach};
use crate::hand::Off as _;

type Flip = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// The place that holds the setting draws it again from what it holds.
pub fn toggle(id: impl Into<ElementId>, on: bool) -> Toggle {
    Toggle { id: id.into(), on, off: false, label: None, flip: None }
}

#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    on: bool,
    off: bool,
    label: Option<SharedString>,
    flip: Option<Flip>,
}

impl Toggle {
    #[must_use]
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Whether it's on still shows.
    #[must_use]
    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }

    #[must_use]
    pub fn on_flip(mut self, flip: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.flip = Some(Box::new(flip));
        self
    }

    pub(super) fn drawn(self) -> Switch {
        let switch = Switch::new(self.id).checked(self.on).off_while(self.off);
        let switch = match self.label {
            Some(label) => switch.accessibility_label(label),
            None => switch,
        };
        match self.flip {
            Some(flip) => switch.on_click(move |on: &bool, window, cx| flip(on, window, cx)),
            None => switch,
        }
    }
}

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = kit_size(Reach::of(window));
        let switch = self.drawn().with_size(size).color(crate::surfaces(cx).checked).fade_disabled_thumb(false);
        // The kit measures its track in rems. The larger size already accounts for the handheld's larger text.
        Reach::Desk.around(move |_, _| switch)
    }
}

/// The kit's size whose track is 36 by 20 at a desk, and 44 by 24 on a handheld, larger by as much as the text beside
/// it is.
pub(super) const fn kit_size(reach: Reach) -> Size {
    match reach {
        Reach::Desk => Size::Medium,
        Reach::Handheld => Size::Large,
    }
}
