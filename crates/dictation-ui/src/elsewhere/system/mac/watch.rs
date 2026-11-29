//! Hearing keys pressed in any app, through an event tap that only listens, so every key still reaches the app it was
//! pressed in. A Mac makes one only for an app the person has let monitor input. It runs on a thread of its own, with
//! a run loop, and stops itself at the first event after nobody hears it any more.

use std::cell::OnceCell;
use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_foundation::{CFMachPort, CFRetained, CFRunLoop, kCFRunLoopCommonModes};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy, CGEventType,
};

use crate::elsewhere::held::Key;
use crate::elsewhere::held::mac_event::{
    FLAGS_CHANGED, KEY_DOWN, LEFT_MOUSE_DOWN, OTHER_MOUSE_DOWN, RIGHT_MOUSE_DOWN, key,
};

/// What the tap's callback reaches, on the tap's own thread.
struct Tapping {
    keys: flume::Sender<Key>,
    /// The tap, which a Mac turns off when a callback takes too long, and the callback turns on again.
    port: OnceCell<CFRetained<CFMachPort>>,
}

/// Starts hearing keys pressed anywhere, until the receiver is dropped, or `None` where the system won't make the tap,
/// as for an app not let monitor input.
pub(crate) fn watch() -> Option<flume::Receiver<Key>> {
    let (keys, heard) = flume::unbounded();
    let (started, starts) = flume::bounded(1);
    let spawned = std::thread::Builder::new().name("keys-anywhere".to_string()).spawn(move || run(keys, &started));
    if let Err(error) = spawned {
        tracing::warn!(name: "dictation.elsewhere_unwatched", %error, "Couldn't start hearing keys in other apps");
        return None;
    }
    starts.recv().unwrap_or(false).then_some(heard)
}

/// Makes the tap and runs it on this thread, saying through `started` whether it could be made, until the tap stops
/// its run loop.
fn run(keys: flume::Sender<Key>, started: &flume::Sender<bool>) {
    let tapping = Box::into_raw(Box::new(Tapping { keys, port: OnceCell::new() }));
    let mask = [KEY_DOWN, FLAGS_CHANGED, LEFT_MOUSE_DOWN, RIGHT_MOUSE_DOWN, OTHER_MOUSE_DOWN]
        .into_iter()
        .fold(0_u64, |mask, kind| mask | 1 << kind);
    // SAFETY: `heard` is a callback of the signature a tap calls, and `tapping` stays alive until after the tap is
    // invalidated below, which is after the run loop that calls it has stopped.
    let port = unsafe {
        CGEvent::tap_create(
            CGEventTapLocation::SessionEventTap,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::ListenOnly,
            mask,
            Some(heard),
            tapping.cast(),
        )
    };
    let source = port.as_ref().and_then(|port| CFMachPort::new_run_loop_source(None, Some(port), 0));
    let (Some(port), Some(source), Some(run_loop)) = (port, source, CFRunLoop::current()) else {
        let _ = started.send(false);
        // SAFETY: Nothing else holds `tapping`, since no tap was made with it.
        drop(unsafe { Box::from_raw(tapping) });
        return;
    };
    // SAFETY: `tapping` is alive, and only this thread reaches it.
    let _ = unsafe { &*tapping }.port.set(port.clone());
    // SAFETY: `kCFRunLoopCommonModes` is a constant CoreFoundation defines.
    run_loop.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
    let _ = started.send(true);
    CFRunLoop::run();
    port.invalidate();
    // SAFETY: The tap is invalidated, so nothing calls back with `tapping` any more.
    drop(unsafe { Box::from_raw(tapping) });
}

/// Tells of each key the tap hears, and turns the tap on again when a Mac turned it off. Once nobody hears, it stops
/// the run loop it's called on, which ends the tap's thread.
unsafe extern "C-unwind" fn heard(
    _: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    tapping: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: The tap was made with a `Tapping`, which outlives it, and calls back only on the thread that made it.
    let tapping = unsafe { &*tapping.cast::<Tapping>() };
    if matches!(kind, CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput) {
        if let Some(port) = tapping.port.get() {
            CGEvent::tap_enable(port, true);
        }
        return event.as_ptr();
    }
    // SAFETY: A tap's event is valid for as long as its callback runs.
    let event_ref = unsafe { event.as_ref() };
    let code = CGEvent::integer_value_field(Some(event_ref), CGEventField::KeyboardEventKeycode);
    let flags = CGEvent::flags(Some(event_ref)).0;
    if let Some(key) = key(kind.0, code, flags)
        && tapping.keys.send(key).is_err()
        && let Some(run_loop) = CFRunLoop::current()
    {
        run_loop.stop();
    }
    event.as_ptr()
}
