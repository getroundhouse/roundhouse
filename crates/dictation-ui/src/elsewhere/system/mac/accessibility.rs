//! Another app's focused field, through Accessibility, which a Mac lets only an app the person has trusted use: which
//! app is in front, whether its field is for a password, its text, and setting what's selected in it.

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_app_kit::{NSRunningApplication, NSWorkspace};
use objc2_application_services::{
    AXError, AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXUIElement, AXValue, AXValueType,
    kAXTrustedCheckOptionPrompt,
};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType, CGPoint, CGSize};

use super::displays::points;
use crate::elsewhere::other_apps::Target;
use crate::elsewhere::placing::Rect;

/// How long Accessibility waits for an app to answer, rather than its six seconds, since it's asked on the main thread
/// as a key is pressed and let go of, and an app that hangs mustn't hang this one with it.
const ANSWER_WITHIN_SECONDS: f32 = 0.25;

/// The subrole a Mac gives a field for a password, `kAXSecureTextFieldSubrole`.
const SECURE_TEXT_FIELD: &str = "AXSecureTextField";

/// A field another app has, as Accessibility knows it.
pub(super) type Field = CFRetained<AXUIElement>;

/// Whether the person has let the app use Accessibility. A Mac says only whether they have, not whether they've been
/// asked.
pub fn accessibility() -> bool {
    // SAFETY: It takes nothing, and only reads what the person allowed.
    unsafe { AXIsProcessTrusted() }
}

/// Has the system ask the person to let the app use Accessibility, unless it may already, which also lists the app in
/// System Settings, switched off, for the person to switch on.
pub fn ask_for_accessibility() {
    let prompt = CFDictionary::<CFString, CFBoolean>::from_slices(
        // SAFETY: `kAXTrustedCheckOptionPrompt` is a constant the framework defines.
        &[unsafe { kAXTrustedCheckOptionPrompt }],
        &[CFBoolean::new(true)],
    );
    // SAFETY: The options are a dictionary of the key it reads to the kind of value it takes.
    let _ = unsafe { AXIsProcessTrustedWithOptions(Some(prompt.as_opaque())) };
}

/// The app in front, which holding the key dictates into, unless it's this one, whose own fields dictate themselves,
/// or its field is for a password, or Accessibility isn't allowed, without which nothing could go in.
pub(crate) fn target() -> Option<Target> {
    if !accessibility() || NSRunningApplication::currentApplication().isActive() {
        return None;
    }
    let field = focused();
    if field.as_ref().is_some_and(|field| is_secure(field)) {
        return None;
    }
    let front = NSWorkspace::sharedWorkspace().frontmostApplication();
    let app = front.and_then(|app| app.localizedName()).map(|name| name.to_string());
    Some(Target { app, field: field.and_then(|field| bounds(&field)) })
}

/// Where `field` is, in points from the top left of the main display, if it says.
fn bounds(field: &AXUIElement) -> Option<Rect> {
    let mut at = CGPoint::default();
    let mut size = CGSize::default();
    let read = |name, kind, into: NonNull<c_void>| {
        let value = attribute(field, name)?.downcast::<AXValue>().ok()?;
        // SAFETY: `into` is somewhere to write a value of `kind`, which is what it's asked for.
        unsafe { value.value(kind, into) }.then_some(())
    };
    read("AXPosition", AXValueType::CGPoint, NonNull::from(&mut at).cast())?;
    read("AXSize", AXValueType::CGSize, NonNull::from(&mut size).cast())?;
    Some(Rect { x: points(at.x), y: points(at.y), width: points(size.width), height: points(size.height) })
}

/// The field that has focus, in whichever app, if Accessibility says.
pub(super) fn focused() -> Option<Field> {
    // SAFETY: It takes nothing, and gives an element that stands for every app.
    let everywhere = unsafe { AXUIElement::new_system_wide() };
    // SAFETY: `everywhere` is an element, and the time is positive. What it returns changes nothing that's read here.
    let _ = unsafe { everywhere.set_messaging_timeout(ANSWER_WITHIN_SECONDS) };
    attribute(&everywhere, "AXFocusedUIElement")?.downcast::<AXUIElement>().ok()
}

pub(super) fn is_secure(field: &AXUIElement) -> bool {
    text(field, "AXSubrole").as_deref() == Some(SECURE_TEXT_FIELD)
}

/// All the text in `field`, if it says.
pub(super) fn value(field: &AXUIElement) -> Option<String> {
    text(field, "AXValue")
}

/// Replaces what's selected in `field` with `text`. Whether the app said it did.
pub(super) fn set_selected_text(field: &AXUIElement, text: &str) -> bool {
    let (name, text) = (CFString::from_str("AXSelectedText"), CFString::from_str(text));
    // SAFETY: `AXSelectedText` takes a string, which `text` is.
    unsafe { field.set_attribute_value(&name, &text) == AXError::Success }
}

fn text(element: &AXUIElement, name: &str) -> Option<String> {
    attribute(element, name)?.downcast::<CFString>().ok().map(|text| text.to_string())
}

/// What `element` says its attribute `name` is, if it says.
fn attribute(element: &AXUIElement, name: &str) -> Option<CFRetained<CFType>> {
    let name = CFString::from_str(name);
    let mut value: *const CFType = std::ptr::null();
    // SAFETY: `value` is somewhere to write one pointer, which the call fills with a value it has retained, or leaves
    // null.
    let error = unsafe { element.copy_attribute_value(&name, NonNull::from(&mut value)) };
    let value = NonNull::new(value.cast_mut()).filter(|_| error == AXError::Success)?;
    // SAFETY: A value Accessibility copies is retained for the caller, who releases it, as `CFRetained` does.
    Some(unsafe { CFRetained::from_raw(value) })
}
