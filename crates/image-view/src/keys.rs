use std::rc::Rc;

use gpui_kit::{Action, App, KeyBinding, KeyBindingContextPredicate, actions};

actions!(image_view, [ZoomIn, ZoomOut, ZoomToFit, ZoomToActualSize]);

/// On whatever has the keyboard while an image shows in a view, so the keys are another view's the rest of the time.
pub(crate) const KEY_CONTEXT: &str = "ImageView";

/// An image's zoom, on the keys a Mac's own apps have it on. Zooming in is on the key with both `=` and `+`, with
/// Shift or without.
pub fn bind_keys(cx: &mut App) {
    let on_an_image = Rc::new(KeyBindingContextPredicate::Identifier(KEY_CONTEXT.into()));
    let bindings: [(&str, Box<dyn Action>); 5] = [
        ("secondary-=", Box::new(ZoomIn)),
        ("secondary-+", Box::new(ZoomIn)),
        ("secondary--", Box::new(ZoomOut)),
        ("secondary-0", Box::new(ZoomToActualSize)),
        ("secondary-9", Box::new(ZoomToFit)),
    ];
    // GPUI reads `secondary` only in a binding it loads for the system it's running on.
    cx.bind_keys(bindings.map(|(keys, action)| {
        match KeyBinding::load(keys, action, Some(on_an_image.clone()), false, None, cx) {
            Ok(binding) => binding,
            Err(error) => panic!("the keys {keys:?} don't parse: {error}"),
        }
    }));
}
