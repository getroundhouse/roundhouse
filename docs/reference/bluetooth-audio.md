# Bluetooth audio on Mac, iPhone and iPad

## Mac

Music can resume through AirPods before macOS switches them back to high-quality playback. [Apple describes the two Bluetooth modes](https://support.apple.com/en-us/102217). Opening the AirPods microphone changes how the Mac sends sound to the headphones, even if the app only records.

### What Core Audio reports

On macOS 27.3 with AirPods Pro, the Mac played music at 48 kHz over the Advanced Audio Distribution Profile (A2DP). Opening the microphone switched the output to the Hands-Free Profile (HFP) with a 24 kHz encoder.

Core Audio listed both output rates with two channels and only one input format, a single channel at 24 kHz. A [property listener](https://developer.apple.com/documentation/coreaudio/audioobjectaddpropertylistenerblock%28_%3A_%3A_%3A_%3A%29) on the output device's `kAudioDevicePropertyNominalSampleRate` received a notification when the rate returned to 48 kHz. The channel count alone couldn't distinguish the modes.

Apple offers [high-quality Bluetooth recording](https://developer.apple.com/documentation/avfaudio/avaudiosession/categoryoptions-swift.struct/bluetoothhighqualityrecording) on iOS and iPadOS. The macOS 27.3 SDK marks both that option and its [capture session equivalent](https://developer.apple.com/documentation/avfoundation/avcapturesession/configuresapplicationaudiosessionforbluetoothhighqualityrecording) unavailable on macOS.

When the microphone stopped, Core Audio scheduled the switch back to A2DP for two seconds later. Music reopened its output stream on HFP in the meantime. Opening the microphone again within that interval could keep HFP active. Applications can't rely on that delay across devices and system versions.

The Mac's system log shows the order of events under process `coreaudiod`, category `BTAudio`. Look for `BTAudioInputShimDevice: StopIO`, the player's `BluetoothHALPlugIn_StartIO` and `UpdateCurrentBTAudioDeviceFromSampleRate A2DP`. The timestamps alone can't establish the cause of an audible glitch.

### When Roundhouse resumes playback

With **Pause media while dictating** on, Roundhouse checks the Mac’s default output after dictation. For Bluetooth outputs it treats a rate below 44.1 kHz as a sign that the headset may still be in voice mode. The playback thread waits for the rate to recover or the output to change. It gives up after three seconds because another app can keep the microphone open. If it can’t read the rate or listen for changes, it resumes right away.

Starting dictation again during the wait keeps the same pause. Quitting ends the wait. **Mute sound while dictating** works independently and releases the mute as soon as dictation stops.

### Choosing the input separately

On macOS, `cpal` 0.18.2 reads `kAudioHardwarePropertyDefaultInputDevice` when asked for the default microphone. It binds the input stream to the device it opens. An app can open the Mac's built-in microphone while the AirPods play music, leaving the system defaults alone.

To isolate the switch, keep the AirPods as output and choose the built-in microphone in Roundhouse under **Settings › Voice**. Roundhouse saves the device ID on this computer and resolves it again for each recording. A new device with the same name gets no recordings unless the person chooses it. Close Sound settings before comparing playback. The Input pane itself uses the selected microphone.

## iPhone and iPad

iOS chooses a microphone from the inputs the app's audio session allows. The session also determines whether music from another app can keep playing. Choosing the phone's microphone alone doesn't settle what happens to the music.

### The system picker

From iOS and iPadOS 26, [`AVInputPickerInteraction`](https://developer.apple.com/documentation/avkit/avinputpickerinteraction) presents the system's input menu. [Apple's example](https://developer.apple.com/videos/play/wwdc2025/251/?time=102) shows **Same as System**, the phone microphone and AirPods, with a level meter and microphone mode. The system remembers the choice for the next activation.

Configure `AVAudioSession` for recording before presenting the picker. On the main thread, attach the interaction to a `UIView` and call `present()`. GPUI exposes its iOS view through `UiKitWindowHandle`. A Rust caller targeting iOS 18 can guard the lookup with `objc2::available!(ios = 26.0)`.

In the iOS 27.2 Simulator, the picker opened without an explicit `setActive(true)` and before the app asked for microphone permission. It also opened with permission denied. Showing the menu doesn't establish permission to record. Dismissing it leaves the configured session category in place.

In the same Simulator, the picker blurred text behind its header but left it legible through the lower controls, even over a plain UIKit label. Changing the host view's tint had no visible effect. Blurring the underlying view hid the text.

### Listing and choosing microphones without the system picker

[`availableInputs`](https://developer.apple.com/documentation/avfaudio/avaudiosession/availableinputs) lists the ports the session's category and mode allow. Each port has a name for display and a UID for matching. Since iOS 26, [a notification](https://developer.apple.com/documentation/avfaudio/avaudiosession/availableinputschangenotification) tells the app when to read the list again.

On iOS 27.3, the order of the first reads mattered with music playing through AirPods. Reading the inputs and route before configuring the session returned only the built-in microphone. The list stayed that way after configuration.

In fresh launches, configuring the session before reading the inputs and route returned both microphones with names and UIDs. The session used `playAndRecord` in default mode with `mixWithOthers`, `allowBluetoothA2DP`, `allowBluetoothHFP` and `bluetoothHighQualityRecording`. Saving the previous category, mode and options first also worked.

The app neither activated the session nor requested microphone permission. At each check, the output was A2DP and iOS reported other audio playing. Restoring the previous category left both microphones on the list. The list alone can't confirm that a port is usable.

Apple requires the app to configure and activate the session before [requesting an input](https://developer.apple.com/documentation/avfaudio/avaudiosession/setpreferredinput%28_%3A%29). Find the port again in `availableInputs` at that point. Passing `nil` clears the preference. Check `currentRoute.inputs` to see which microphone iOS actually chose.

On iOS, an app's audio unit hears one logical input, whichever the session routes to. Read the active session's `currentRoute.inputs` to identify the hardware. A route change notification says that the input changed. It can't tell an app which input was selected before a new recording.

### AirPods that switch over as a recording starts

AirPods connected to another device, such as a Mac, come over to the phone when the app starts its audio unit, not when it activates the session. On iOS 27.3, a `playAndRecord` session activated on the phone's speaker and microphone and stayed there through a four-second pause. The AirPods arrived 0.3 to 1.7 s after `AudioOutputUnitStart` was called, as a route change with the reason `NewDeviceAvailable`.

The I/O buffer changes with the route. It was 23 ms on the phone's microphone and 10 ms once the AirPods arrived, both at 48 kHz, so the first callback can bring a different frame count from the one the session reported when the stream was built.

`AudioOutputUnitStart` holds the audio unit's lock while it waits for the audio thread. Calling `AudioUnitGetProperty` from the input callback during a start deadlocks the two. Activating or deactivating the session from another thread succeeds and doesn't free them. `coreaudio-rs` 0.14.2, which `cpal` 0.18.2 records through on iOS, makes that call whenever the frame count changes.

With the built-in microphone preferred, the AirPods arrive as the output over A2DP and the phone's microphone stays the input. With no preference and `allowBluetoothHFP`, they become both.

### A route that changes during a recording

An audio unit that's running keeps delivering in the format the app set when the route changes. On iOS 27.3, a recording started on the phone's microphone carried on through AirPods arriving and leaving, with no error from `AudioUnitRender`. Each callback's frame count followed the session's I/O buffer.

Without `bluetoothHighQualityRecording`, the AirPods recorded over HFP at 24 kHz, and the session's sample rate changed with the route. The unit still delivered at the 48 kHz it was started with. Each switch cost a silence while the Bluetooth mode changed: 0.3 to 0.6 s in most runs, and over 2 s once.

How AirPods leave depends on whether they're the preferred input:

- **With no preferred input,** taking them out of the ears moved the route to the phone's microphone, with the reason `OldDeviceUnavailable`. Putting them back in moved it to the AirPods, with `NewDeviceAvailable`.
- **As the preferred input,** they stayed the input out of the ears, and for more than 30 s in their case with the lid shut. Turning Bluetooth off moved the route to the phone's microphone at once, and turning it on brought the AirPods back.

AirPods out of their case but not worn appear in `availableInputs`, and iOS doesn't route to them unless they're preferred. A Mac can't take AirPods from a phone that's recording through them.

### The reason iOS gives activation's route change

On iOS 27.3, activating the session posted one route change, 1 to 20 ms either side of `setActive` returning. Its reason was `CategoryChange` when the route started on the phone's speaker or moved to the AirPods' microphone. It was `RouteConfigurationChange` when the AirPods were already the output over A2DP and the phone's microphone joined them. `cpal` 0.18.2 ends a stream that hears either, or `Override`, with `StreamInvalidated`.

### High-quality recording

[High-quality Bluetooth recording](https://developer.apple.com/documentation/avfaudio/avaudiosession/categoryoptions-swift.struct/bluetoothhighqualityrecording) requires the default session mode. Apple lists [compatible AirPods and firmware](https://support.apple.com/en-us/106340), warns of added input latency and excludes the European Union.

The iOS 27.3 SDK describes full-bandwidth audio with a category supporting both input and output. The Simulator accepts `bluetoothHighQualityRecording` with both `record` and `playAndRecord`. Acceptance alone says nothing about the Bluetooth link.

On hardware, inspect the current input's `bluetoothMicrophoneExtension.highQualityRecording` after activation and after route changes. `isSupported` describes the port. `isEnabled` says whether the session is using the feature. The session sample rate alone can't establish either.

With the high-quality option alone, iOS ignores the request on unsupported routes. Adding `allowBluetoothHFP` also permits the hands-free profile as a fallback. That changes which microphones can become active.

### What the phone reports with AirPods

On iOS 27.3, the AirPods input appeared as `BluetoothHFP` even with high-quality recording enabled. A request to use the AirPods could succeed while the built-in mic stayed active.

With music playing from the phone, a `playAndRecord` session in default mode played silence without opening a microphone stream. Each configuration requested `bluetoothHighQualityRecording` and `mixWithOthers`. These were the routes after selection.

| Other options | Preferred mic | Active input | Output |
|---|---|---|---|
| `allowBluetoothA2DP` | AirPods | Phone | AirPods over A2DP |
| `allowBluetoothA2DP` and `allowBluetoothHFP` | AirPods | AirPods, high quality enabled | AirPods, high quality enabled |
| `allowBluetoothHFP` | AirPods | AirPods, high quality enabled | AirPods, high quality enabled |
| `allowBluetoothA2DP` and `allowBluetoothHFP` | Phone | Phone | AirPods, high quality enabled |

All four reported 48 kHz. These observations describe one sequence of route changes. They don't establish that every headset needs `allowBluetoothHFP` or that the system picks the same input when starting a recording.

### Playback

[`record`](https://developer.apple.com/documentation/avfaudio/avaudiosession/category-swift.struct/record) silences playback. [`playAndRecord`](https://developer.apple.com/documentation/avfaudio/avaudiosession/category-swift.struct/playandrecord) also interrupts other nonmixable sessions by default. [`mixWithOthers`](https://developer.apple.com/documentation/avfaudio/avaudiosession/categoryoptions-swift.struct/mixwithothers) permits background music.

Roundhouse uses `playAndRecord` and sets `mixWithOthers` unless **Pause media while dictating** is on. When dictation stops, [`notifyOthersOnDeactivation`](https://developer.apple.com/documentation/avfaudio/avaudiosession/setactiveoptions/notifyothersondeactivation) lets interrupted apps [decide whether to resume](https://developer.apple.com/documentation/avfaudio/handling-audio-interruptions). Opening a microphone menu never activates the session.

With `playAndRecord`, [`allowBluetoothA2DP`](https://developer.apple.com/documentation/avfaudio/avaudiosession/categoryoptions-swift.struct/allowbluetootha2dp) permits stereo Bluetooth playback with a separate input. If the same device offers both A2DP and hands-free audio and the session allows both, iOS gives hands-free audio priority.

On the phone, [`isOtherAudioPlaying`](https://developer.apple.com/documentation/avfaudio/avaudiosession/isotheraudioplaying) read false during route changes and true with high-quality AirPods input and output active. This establishes that another app could play audio in that state. It doesn't measure gaps or audible quality.

Check interruptions on hardware. In the iOS 27.2 Simulator, a second app's silent player kept advancing even when the first activated a `record` session. Neither app opened a microphone stream.
