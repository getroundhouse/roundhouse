# The iPhone app

The app runs on an iPad too, with the phone's screens at the iPad's size. It's a Rust binary, `roundhouse-ios`, drawn with GPUI's iOS backend and the same kit, theme and transcript as the desktop app. `docs/decisions/zed-ios-backend.md` says why. Everything but the start-up in `src/main.rs` also builds on the Mac, which is where its tests run.

## Testing

```sh
cargo test -p mobile-ios                                    # The app in a phone-sized window, against a real hub with the fake agent
cargo test -p mobile-ios --test ui gallery                  # iPhone and iPad scenes and handheld component sheets
cargo test -p desktop --test ui the_phone_icon              # The app icon, against the asset catalog's
IPHONEOS_DEPLOYMENT_TARGET=18.0 cargo clippy -p mobile-ios --target aarch64-apple-ios -- -D warnings   # What only builds for the phone
```

The UI tests tap what someone would tap. The app pairs and connects as it does on a phone, over TLS, to a hub that listens only on loopback, so no firewall asks. What only runs on a phone, such as the Keychain and the Camera app opening a link, is checked by hand.

To check the camera on a phone, tap **+**, then **Take Photo**. Check that declining access leaves the draft intact. Allow camera access in Settings and try again. Retake a photo, accept it and check that it appears in the draft. Under **Choose Photos**, check that the system picker offers only the remaining places, that cancelling leaves the draft intact and that selecting several photos keeps their order.

To check the iOS pasteboard, copy two photos in Photos, touch and hold the message field and tap **Paste**. Check that both appear once, in order. Copy a screenshot and tap the photo suggestion above the keyboard. Send the three images without typing and check that they appear in the chat.

The gallery draws scenes from `tools/mobile-scenes/src/phone/` with the device's size and safe area. It compares those drawings and the component sheets with approved pictures in `docs/spec/screens/phone/`. See `.context/gallery/phone/` for the latest drawings.

On an iPhone Duo the status bar can run down one side. With the phone closed and upright, the iOS 27.2 Simulator gives the app 466 by 678 points and reserves 84 on the right, 34 at the bottom and none at the top. Use the window's current safe area for layout. A swipe back still starts at the edge of the display.

### When dictation misses words

Use the hub the phone showed when the recording started. Ask an agent there to find the recording by time in `client_logs`. It can look up the events with `get_telemetry_schema` and run the following SQL with `query_telemetry` while the hub is running. To investigate offline, stop the hub and open its [telemetry database](../../docs/guide/reference/where-data-is-kept.md) with DuckDB.

```sql
SELECT device, producer, to_timestamp(observed_ns / 1e9) AS started,
       hex(trace_id) AS trace, attributes
FROM client_logs
WHERE event_name = 'dictation.started'
ORDER BY observed_ns DESC LIMIT 10;
```

Follow the same device, producer and trace ID in `client_logs` and `client_spans`. Compare the span times with `dictation.progress` every two seconds and at the end. Even when a span never ends, the progress events can show where work stopped. Order by observation time. The phone may have delivered the recording later.

Look for `dictation.stalled` to see which stage stopped advancing. The hub can keep the warning and progress logs for a week even when the trace expires after a day.

| What changes between snapshots | What to check |
|---|---|
| `audio_ms` stops increasing | Check microphone events, `audio_age_ms`, route changes and whether the app went into the background |
| Audio keeps coming but `peak_percent` stays near zero | The microphone is delivering quiet buffers. The peak is the highest meter level since the last snapshot |
| `backlog_ms` grows | Compare `processed_ms` and `decoded_through_ms` with the audio received. Check `dictation.inference.duration` in `client_metrics` for that interval |
| Decoding advances but `previews` stays flat | Check for final sentences and empty results. Silence can also leave the preview unchanged |
| `updates` rises faster than `received` | The field is behind. It can skip older previews, so `applied` can trail `received` even after it catches up. `inserted` counts final insertions |

Metrics describe a process by time. After an hour, look in `client_metric_summaries`.

#### When diagnostics are missing

Open the recording's hub on the phone to let the queue drain. The app keeps unsent batches for up to a day across launches. If the queue was unavailable when you forgot a hub, pairing with it again before cleanup can deliver older batches.

In `client_batches`, `missed` counts the sequence numbers skipped when the hub received `first_batch` for that device, producer and signal. A late batch can fill a gap. A new launch starts a new sequence, so the hub can miss a discard at the end of a launch. Check the phone’s private log for `telemetry.expired`, `telemetry.evicted`, `telemetry.overflow` or `telemetry.rejected`.

For connection and delivery failures, copy the private log from a connected development device. Use the identifiers from [Running it on a phone](#running-it-on-a-phone). Access depends on signing and the Mac's pairing with the device.

```sh
mkdir -p .context/research/dictation
xcrun devicectl device copy from --device "$DEVICE" --domain-type appDataContainer \
    --domain-identifier "$BUNDLE_ID" --source "Library/Application Support/app.log" \
    --destination .context/research/dictation/
```

Look for `app.connection_failed` if the phone never connected. If the app couldn’t read its paired hubs or prepare private storage, it logs `app.telemetry_unavailable` and leaves the queue closed until the next launch. For delivery, look for `telemetry.queue_failed`, `telemetry.stalled` and `telemetry.resumed`. If no recording started, check for `dictation.microphone_denied`. The previous log can be in `app.log.1`. Remove private copies after investigating.

#### Replay what the model heard

The log can show that audio arrived even when dictation returned no words. To check the sound itself, turn on **Settings › Voice › Keep recordings** before trying again. It starts off. Stop, Cancel and a recognition failure all leave the audio the microphone supplied to dictation.

On the phone, `Library/Application Support/recordings/<recording_id>/` matches the `recording_id` on `dictation.started` in `client_logs`. The folder holds `audio.wav` (16 kHz mono floats) and `recording.json`. The JSON gives the build, model revision, language, hints, live and final words and how dictation ended. The parent folder also holds what was sent.

These files can contain private speech, typed text and chat history. With the person's permission, copy the relevant recording folder into a private directory on the Mac. Pass that parent directory to the replay tool. [Replay the recordings](../../docs/reference/commands.md) with `speech-eval kept hear` and compare the results with `kept compare`. Remove the copies when done. The app excludes recordings from iCloud backups. Turning the setting off leaves earlier recordings on the phone until you choose **Delete recordings**.

#### When dictation takes a while to become available

`dictation.model.time_to_ready` in `client_metrics` measures the wait in milliseconds until dictation is ready. The clock starts when the app sets up dictation at launch or returns to the foreground. Leaving the app discards the wait. Only a successful preparation while the app is visible contributes a sample.

If someone turns dictation on later, retries manually or waits for Wi-Fi, the clock starts when preparation begins. It includes any download and automatic retry.

Each `dictation.model.load` span in `client_spans` covers the load and its automatic retry, if any. The span can include time iOS suspended the app. To compare uninterrupted loads, look for `dictation.started_in_front` set to true and no `app.visibility_changed` events in `client_span_events`. Each event's `in_front` says which way the app moved.

Check `dictation.model_load_retried` in `client_logs` for the first failure and `dictation.unready` for a failure the app showed. The retry log carries the load's trace and span IDs.

#### Checking iOS audio

On iPhone and iPad, look for `microphone.input_route` in the recording's trace in `client_logs` at capture start and after route changes. The input can change mid-recording. Dictation keeps the same audio unit until the next recording.

- For the built-in microphone, check that `built_in`, `voice_chat` and `voice_unit` are true. Voice Processing I/O handles echo cancellation and microphone selection. In `microphone.voice_processing`, expect `bypass=false`, `agc=true` for automatic gain control and fixed minimum ducking (`advanced=false`, `ducking=10`).
- For an external microphone, expect all three route flags to be false. Remote I/O in default mode supports high-quality Bluetooth recording. With AirPods, check `high_quality` when iOS reports it. Hearing playback through the AirPods doesn't tell you which microphone is active.

With **Pause media while dictating** off, check for `mixing=true`. Voice processing can still lower playback volume and cause a [brief gap at each end](../../docs/reference/ios-echo-cancellation.md#playback-when-recording-starts-and-stops). With the setting on, expect `mixing=false`.

On an open iPhone Duo, a hand over a microphone can leave steady rumbling and little speech even while audio keeps arriving. Replaying a file directly into recognition skips the microphone processing under test. Start dictation with the built-in microphone and play this sentence through a nearby Mac's speakers.

```sh
say "Please bring the blue jacket and six clean shirts."
```

Try once with the phone resting still and again at the same distance and volume with the open phone upright in the right hand. Settle the grip before playback. Check that live text advances and **Finish dictation** leaves all nine words in order, ignoring case and punctuation. Repeat with different speech playing through the phone's speaker. Check that the two voices overlap and only the Mac's words appear.

Check whether the microphone stopped when the words did. In the phone's system log, look under `roundhouse-ios` for the audio unit starting and stopping and any `AVAudioSessionInterruptionNotification` in between. A single stop can log several times.

If the unit never started, check for `AVAudioSessionMediaServicesWereLostNotification`. When the system audio service (`audiomxd`) restarts, setting the session category can fail with `!ses` until the app receives `AVAudioSessionMediaServicesWereResetNotification`. Each app can receive the reset at a different time.

Under `audiomxd`, `[System AudioInput]` names the input iOS chose. On an iPhone Duo running iOS 27.3, `RTAID` entries for `Built-In Microphone` reported levels every ten seconds and at the end of dictation. `PreDSP` gave the root mean square (`rms`) and peak levels for four channels before processing. `PostDSP` gave them for the single channel after processing. These entries can be absent after a service restart.

Compare recordings with the phone resting still. A brief noise from picking it up can dominate a whole interval. Even if one channel reaches full scale while the others stay over 40 dB below it, the levels alone can't tell you whether speech came through. [Apple's Voice Memos check](https://support.apple.com/en-us/101600) lets you listen for distortion outside the app. Voice Memos can use spatial capture, so its microphone processing can differ from dictation's.

## Running it on a phone

It needs Xcode, [XcodeGen](https://github.com/yonaskolb/XcodeGen), the iOS target (`rustup target add aarch64-apple-ios`), and a phone with Developer Mode on, connected to this Mac by cable or on its network. `tools/iphone` builds, signs, installs and uploads the app, and `--help` lists what each of its commands takes.

```sh
TEAM_ID=<team> BUNDLE_ID=<id> DEVICE=<udid> cargo run -p iphone -- install
```

`TEAM_ID` is the Apple Developer team that signs it, `BUNDLE_ID` the app's identifier in that team, and `DEVICE` the phone's identifier from `xcrun devicectl list devices`. Each can be an option instead, such as `--team-id`. The script has no default for any of them, since the product's name, domains and accounts are kept privately. It builds the binary in release, has Xcode sign it, and installs and opens it. Xcode manages the signing, so the first build can register the phone and the identifier in that team's account. A locked phone gets the app but doesn't open it. An iPad installs the same way, by its own identifier.

It builds in release because the first layout of a debug build overflows the 1 MB stack iOS gives the main thread. `--debug` builds one anyway, and `--no-install` stops once it's signed.

## Uploading it to TestFlight

CI uploads the app from `main` to TestFlight every four hours, when what it's built from has changed, and whenever `.github/workflows/testflight.yml` is run by hand, as `docs/decisions/testflight-every-four-hours.md` says. The workflow's header lists the secrets it signs with. It goes to the team's own testers only.

From this Mac, `upload` does the same, to the app's record in App Store Connect, which has to exist first, with an App Store Connect key with the Admin role:

```sh
TEAM_ID=<team> BUNDLE_ID=<id> ASC_KEY_PATH=<.p8> ASC_KEY_ID=<id> ASC_ISSUER_ID=<id> cargo run -p iphone -- upload
```

It archives the app for any iPhone, unsigned, then has Xcode sign it for the App Store with the key and upload it. Then it waits for App Store Connect to process the build, which can reject it after the upload, and fails if it does. `--notes` gives testers a file's text as what to try, which `what-to-test --since <commit>` writes from the titles of the commits since then that changed the app. The version is the desktop's for the same commit, so it needs the whole history, and the build number is the minute it was made, so two uploads need a minute between them.

On a schedule, the build job runs `changed-since` against the last successful run on `main`, if there is one. It skips the build when the command prints `false`. A failed comparison fails the job.

The build job runs `compile` and `what-to-test` without keys. The job with the keys runs the tool it built with `upload --binary`, so no dependency compiles beside the keys.

## Running it in the Simulator

The Simulator runs a build for `aarch64-apple-ios-sim` (`rustup target add aarch64-apple-ios-sim`), which needs no team or phone. `tools/iphone` builds for a phone, so a Simulator build is by hand, in `.context/`. Build the binary with `CARGO_RESOLVER_FEATURE_UNIFICATION=selected IPHONEOS_DEPLOYMENT_TARGET=18.0 cargo build --release --target aarch64-apple-ios-sim -p mobile-ios --bin roundhouse-ios`. From the worktree root, copy `apps/mobile-ios/ios` to `.context/simulator/ios` so the relative path to the license notice still resolves. Run `xcodegen` there with `BUNDLE_ID` set, then `xcodebuild build -sdk iphonesimulator` with `BUNDLE_ID`, `RUST_BINARY` set to the binary, `MARKETING_VERSION`, `CURRENT_PROJECT_VERSION` and `CODE_SIGN_IDENTITY=-`. Xcode adds the device family to `Info.plist`, so an iPad runs it as an iPad app. Then `xcrun simctl install` and `xcrun simctl launch --console-pty`, which shows what the app prints, such as a panic.

What differs there:

- **The Keychain refuses the token** of a build signed with `-`, which has no entitlements, and the Simulator won't open one that has any. The app says it couldn't keep the token, and pairs again the next time it opens.
- **iOS asks before opening a link** that `xcrun simctl openurl` sends, and `simctl` can't tap, so pairing from a link needs the Simulator's window or an XCUITest driver.
- **The Simulator listens on the Mac's own network,** so a hub listening on loopback, as the UI tests' does, is reachable from it.
- **The Duo has two displays.** Find the active one with `xcrun devicectl device info displays --device <udid>`. Pass its ID to `xcrun simctl io <udid> screenshot --display=<id> --mask=black <file.png>` to see where the camera cuts into the screen.

## Pairing with a hub

The phone reaches a hub over the network, so the hub has to listen for phones, and `roundhouse device pair` sets that up and shows the QR code. Scan it with the Camera app, which offers to open Roundhouse. `roundhouse device list` shows the paired phones, and `roundhouse device revoke` removes one.

From a checkout, `cargo run -p cli -- device pair` pairs with the checkout's own hub, in `.context/dev`, so a phone used for development never reaches the hub of the app used every day.

## How it's put together

- **The Rust binary is the app.** `ios/project.yml` describes an app whose only source is a stub, so that Xcode signs it, and its last build phase puts the Rust binary in the stub's place. XcodeGen makes the Xcode project from it on each build, and the project isn't kept.
- **`ios/Info.plist` says what iOS should know before the app runs:** the `roundhouse` link scheme for pairing, why it reaches the local network and uses the camera and microphone, GPUI's scene delegate, the 120 Hz opt-in, which ways a phone and an iPad turn it, the launch colour, and that it uses no encryption App Store Connect needs documents for. Each has a comment.
- **`ios/PrivacyInfo.xcprivacy` declares what App Store Connect asks of every app:** nothing collected, no tracking, and why it calls the file APIs Apple asks a reason for. A new dependency can call others, which `nm -u` on the binary shows.
- **GPUI's iOS backend and its Apple text system are copies,** in `third_party/`, with Zed's font-kit, as `third_party/README.md` lists, through `[patch.crates-io]` in the root `Cargo.toml`. Each change is marked `Changed for Roundhouse`: asking the display for 120 Hz, reading images from the pasteboard, giving the keyboard a document range from an input that reports none, without which it never appears for the kit's inputs, drawing after the keyboard edits before saying where text is, so the box around a word autocorrect would replace covers the letter just typed, and loading a font whose traits iOS gives as booleans, as it does every face of Menlo, the code font.
- **The icon is drawn in code, like the desktop's.** `look::phone_icon` draws it, and the gallery checks it against `ios/Assets.xcassets/AppIcon.appiconset/icon-1024.png`, kept without an alpha channel, since App Store Connect refuses one with it.

*Not built:* testers outside the team, and the App Store, which both need Apple's review.
