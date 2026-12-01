use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSPasteboard, NSPasteboardContentsOptions, NSPasteboardItem, NSPasteboardTypeString, NSPasteboardWriting,
};
use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventTapLocation, CGKeyCode};
use objc2_foundation::{NSArray, NSData, NSString};

use crate::elsewhere::inserting::{Changes, Held};

/// `kVK_ANSI_V`, which with Command pastes, on the keyboard's layout as a Mac reads it for its shortcuts.
const V: CGKeyCode = 0x09;
/// The type that tells clipboard managers what's on the clipboard is there for a moment, and not to keep it, as
/// nspasteboard.org has it.
const TRANSIENT: &str = "org.nspasteboard.TransientType";

pub(super) fn held() -> Held {
    let clipboard = NSPasteboard::generalPasteboard();
    let items = clipboard.pasteboardItems().map_or_else(Vec::new, |items| {
        let data = |item: Retained<NSPasteboardItem>| {
            let types = item.types().iter().collect::<Vec<_>>();
            types.into_iter().filter_map(|kind| Some((kind.to_string(), item.dataForType(&kind)?.to_vec()))).collect()
        };
        items.iter().map(data).collect()
    });
    Held { items }
}

/// Puts `text` on the clipboard for this Mac only, so Universal Clipboard doesn't send it to the person's other
/// devices, and marked as there for a moment, so a clipboard manager doesn't keep it.
pub(super) fn put(text: &str) -> Option<Changes> {
    let clipboard = NSPasteboard::generalPasteboard();
    clipboard.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
    // SAFETY: `NSPasteboardTypeString` is a constant AppKit defines.
    let put = clipboard.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString })
        && clipboard.setData_forType(Some(&NSData::new()), &NSString::from_str(TRANSIENT));
    put.then(|| Changes(clipboard.changeCount()))
}

pub(super) fn changes() -> Changes {
    Changes(NSPasteboard::generalPasteboard().changeCount())
}

pub(super) fn put_again(held: &Held) {
    let clipboard = NSPasteboard::generalPasteboard();
    clipboard.clearContents();
    let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = held
        .items
        .iter()
        .map(|data| {
            let item = NSPasteboardItem::new();
            for (kind, bytes) in data {
                item.setData_forType(&NSData::with_bytes(bytes), &NSString::from_str(kind));
            }
            ProtocolObject::from_retained(item)
        })
        .collect();
    if !items.is_empty() {
        clipboard.writeObjects(&NSArray::from_retained_slice(&items));
    }
}

/// A Mac does this only for an app the person lets use Accessibility. Whether both could be made.
pub(super) fn paste() -> bool {
    [true, false].into_iter().all(|down| {
        let Some(key) = CGEvent::new_keyboard_event(None, V, down) else { return false };
        // Command alone, whatever is held now, so it pastes rather than doing what V does with other modifiers.
        CGEvent::set_flags(Some(&key), CGEventFlags::MaskCommand);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&key));
        true
    })
}
