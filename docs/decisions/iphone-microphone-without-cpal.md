# An iPhone's microphone is heard through an audio unit the app sets up, not through CPAL

**Status:** Decided.
**First recorded:** 2026-12-19, for #4146.

On an iPhone or iPad, `sound` records through the system's input and output unit. It makes, sets up and starts the unit with Apple's calls, through the `objc2` bindings. The app's audio session chooses the physical input, as it did before. The microphone on a Mac, Windows and Linux stays on CPAL, and so do the speakers on every platform.

**CPAL's start on iOS can hang, and nothing outside it frees it.** CPAL 0.18.2 records through `coreaudio-rs` 0.14.2 there. Its input callback reads a property of the unit whenever a buffer's frame count changes, and that read deadlocks with a start still in progress, as `docs/reference/bluetooth-audio.md` says. AirPods coming over from another device change the frame count just then. Every such start hung, Stop did nothing, and dictation stayed dead until the app was relaunched.

**CPAL ends recordings that could go on.** It ends a stream that hears a route change with any of three reasons, one of which activation itself posts. Each start had to wait for that change before building a stream, for up to a second.

**CPAL chose nothing on iOS.** It exposes one logical input there. The app's session code already picked the microphone, watched the route and handled interruptions, so CPAL was a layer between two things the app manages.

**What the app needs from the unit is small.** It needs one unit, one format and one callback, in about 150 lines. The calls are part of iOS, and the bindings are generated from Apple's SDK.

## Chosen over

- **A copy of `coreaudio-rs` with the callback changed,** beside GPUI's parts in `third_party/`. A trial of it recorded on the phone through the AirPods' arrival. But:
  - `coreaudio-rs` last released in April 2026, and the same change has waited there unreviewed since November 2026, as its pull request 157.
  - The copy would be carried across every CPAL update.
  - CPAL would still end streams on route changes, so the wait at each start would stay.
- **Another crate.** None of those looked at was both independent of CPAL and fit to ship:
  - `decibri` and `moq-audio` are built on CPAL, and `interflow` on `coreaudio-rs`.
  - `sys-voice` records only in voice-chat mode.
  - `cubeb`'s Rust backend for Apple is for the Mac alone.
  - `miniaudio`'s bindings were last released in 2020.
  - `aloe-ios-audio` is under GPL-3.0.
- **Taking the Mac off CPAL as well.** CPAL lists the Mac's devices and opens a stream on each, which the app would have to write. Nothing here has seen this deadlock on a Mac.
