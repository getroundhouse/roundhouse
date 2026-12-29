use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    Anchor, AnchoredPositionMode, AnyView, App, Div, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement, Styled as _, TestSupportExt as _, Window, anchored, deferred, div,
};

use crate::dimensions::Input;

/// Tooltips for what isn't one of `look`'s components, which say theirs themselves.
pub trait Tooltipped: StatefulInteractiveElement + Sized {
    /// Under touch it says nothing, since nothing rests on it, and GPUI would show it on a long press, which opens a
    /// menu there.
    #[must_use]
    fn says(self, words: impl Into<SharedString>, window: &Window) -> Self {
        match Input::of(window) {
            Input::Pointer => self.tooltip(tooltip(words)),
            Input::Touch => self,
        }
    }

    /// The key is resolved where the pointer rests, so the tooltip follows changes in focus.
    #[must_use]
    fn says_with_action(self, words: SharedString, action: Box<dyn gpui_kit::Action>, window: &Window) -> Self {
        match Input::of(window) {
            Input::Pointer => self
                .tooltip(move |window, cx| Tooltip::new(words.clone()).action(action.as_ref(), None).build(window, cx)),
            Input::Touch => self,
        }
    }
}

impl<T: StatefulInteractiveElement> Tooltipped for T {}

/// The words to give one of the kit's components, which takes its words rather than a tooltip: `words` with a pointer,
/// and nothing under touch.
pub fn tooltip_words(words: impl Into<SharedString>, window: &Window) -> Option<SharedString> {
    (Input::of(window) == Input::Pointer).then(|| words.into())
}

/// A test finds what it says as `tooltip-words`, since only one tooltip shows at a time.
pub(crate) fn tooltip(words: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let words = words.into();
    move |window, cx| {
        let words = words.clone();
        Tooltip::element(move |_, _| {
            div().id("tooltip-words").aria_label(words.clone()).child(words.clone()).test_support()
        })
        .build(window, cx)
    }
}

/// An explanation beside an activated control, without waiting for hover.
pub fn shown_beside(words: SharedString, window: &mut Window, cx: &mut App) -> Div {
    let tip = anchored().position_mode(AnchoredPositionMode::Local).child(tooltip(words)(window, cx));
    div().absolute().top_0().left(crate::Space::XLarge).child(deferred(tip))
}

/// Over whatever's around what it's a child of, for what was reached with the keyboard, which has no pointer resting on
/// it.
pub(crate) fn shown_above(words: SharedString, window: &mut Window, cx: &mut App) -> Div {
    let tip = anchored()
        .position_mode(AnchoredPositionMode::Local)
        .anchor(Anchor::BottomLeft)
        .child(tooltip(words)(window, cx));
    div().absolute().top_0().child(deferred(tip))
}

#[cfg(any(test, feature = "testing"))]
pub fn shown_tooltip(words: &'static str, binding: Option<&'static str>, window: &mut Window, cx: &mut App) -> AnyView {
    Tooltip::new(words).key_binding(binding.and_then(crate::keys::kit_key)).build(window, cx)
}
