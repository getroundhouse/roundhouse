# Echo cancellation while another app plays audio on iOS

An iPhone can suppress speech from its built-in speaker even when a separate app plays it. The microphone pattern matters. On an iPhone Duo running iOS 27.3.1, iOS reported echo cancellation enabled with three patterns, but recognition picked up the wrong voice with two of them.

## Two APIs

With `playAndRecord` in default mode, iOS 18.2 and later offer [echo-cancelled input](https://developer.apple.com/documentation/avfaudio/avaudiosession/setprefersechocancelledinput%28_%3A%29). Check `isEchoCancelledInputAvailable` after setting the category and mode. Check `isEchoCancelledInputEnabled` after activation and on route changes. Neither tells how much playback reaches the microphone.

[Voice Processing I/O](https://developer.apple.com/documentation/audiotoolbox/kaudiounitsubtype_voiceprocessingio) processes speech, including echo cancellation, noise suppression and automatic gain control. It works without the separate echo preference. Setting [voice chat mode](https://developer.apple.com/documentation/avfaudio/avaudiosession/mode-swift.struct/voicechat) alone doesn't enable that processing.

Voice chat restricts audio routes. Voice processing can [lower other apps' playback volume](https://developer.apple.com/videos/play/wwdc2023/10235/?time=199). Check playback with a second microphone. A quieter recording can reflect a quieter speaker.

## Overlapping voices on the Duo

Two apps mixed audio with `mixWithOthers`. One played synthesized speech on the phone. The other recorded through the built-in microphone. A nearby computer played a different sentence during the phone's sentence. The player's position and an independent recording confirmed the overlap.

The speech track was silent when recording began and ended. The [playback measurements](#playback-when-recording-starts-and-stops) use a continuous signal across both transitions.

The table counts distinct test words in the Nemotron final pass on a Mac. Each sentence had a different set. Each row covers one recording unless it gives a range.

| Recording configuration | Nearby voice out of 7 | Phone playback out of 11 |
| --- | ---: | ---: |
| Remote I/O, default pattern, echo preference off | 0 | 11 |
| Remote I/O, default pattern, echo preference on | 7 | 0 |
| Remote I/O, Front Cardioid, echo preference on, three ways of setting the preferences | 0 | 8–11 |
| Remote I/O, Front Stereo mixed to mono, echo preference on | 0 | 11 |
| Voice Processing I/O, processing bypassed, output bus disabled | 0 | 11 |
| Voice Processing I/O, processing active, output bus disabled | 7 | 0 |

The default pattern was Front Omnidirectional. Requesting Cardioid before or after requesting echo cancellation gave the same nearby word count. So did setting Cardioid without selecting the source.

The difference was audible before the nearby voice began. With echo cancellation enabled, the phone recorded the first part of the phrase from its speaker about 14 dB louder on Front Cardioid than on Front Omnidirectional. The external microphone measured less than 1 dB difference across those takes. Both comparisons cover 120–600 ms of the phrase in the 500–5,600 Hz band.

Apple [shows how Cardioid combines microphones](https://developer.apple.com/videos/play/wwdc2020/10226/?time=103). Changing the [polar pattern](https://developer.apple.com/documentation/avfaudio/avaudiosessiondatasourcedescription/setpreferredpolarpattern%28_%3A%29) can reconfigure the route. The recordings can't separate the effects of directionality, gain and echo cancellation.

Voice Processing I/O used `voiceChat` with minimum ducking. Enabling the output bus and rendering silence gave the same word counts as disabling it, both with processing active and with it bypassed. The session reported no selected microphone pattern.

These results cover two synthesized voices in one room. They don't establish how well either path handles a hand covering a microphone, music, other devices or Bluetooth route changes.

## Playback when recording starts and stops

On the Duo, another app's audio could nearly disappear from the speaker without an audio session interruption. Whether playback advanced during the gap depended on the player. Check the playback position as well as the sound.

One app played continuous filtered noise through `AVAudioPlayer`. Another opened and closed the microphone with `playAndRecord`, [`mixWithOthers`](https://developer.apple.com/documentation/avfaudio/avaudiosession/categoryoptions-swift.struct/mixwithothers) and `defaultToSpeaker`. An external microphone picked up the signal again at the position expected if playback had continued through the gap.

The table gives approximate time with the signal more than 17 dB below its initial level, measured by matching the external recording to the original sound. These estimates depend on room noise and microphone gain. The tests used the built-in speaker on one device.

| Recording setup | Start | Stop |
| --- | ---: | ---: |
| Configure the session without activating it | None detected | None detected |
| Activate and deactivate in default mode without an audio unit | 0.2 s | 0.2 s |
| Remote I/O, select and restore Front Cardioid while active | 0.5 s | 0.8 s |
| Remote I/O, select and restore Front Cardioid while inactive | 0.2 s | 0.2 s |
| Voice Processing I/O, voice chat, minimum ducking | 0.6–0.7 s | 0.5–0.6 s |
| AVAudioEngine with voice processing, voice chat, minimum ducking | 0.7 s | 0.5 s |

**When the player pauses.** With the same file in `AVPlayer`, Voice Processing I/O stalled the player's clock for about 0.7 s at startup and another 0.7 s at shutdown. The signal returned about 1.4 s behind its original timeline. The same happened with the player's route sharing policy set to `longFormAudio`.

The player's `rate` stayed at 1. Both players received route changes without an interruption or deactivation. [WebRTC describes a similar problem](https://webrtc.googlesource.com/src/+/bec03ed3519f28e587be0ba6119a2c153185cf72/sdk/objc/components/audio/RTCAudioSession.h#159) with `AVPlayer`. Its workaround delays initializing the voice unit until playback finishes.

**Front Cardioid.** After configuring the category, find the built-in port in `availableInputs`. Request the front source's polar pattern and set the port's preferred data source before activation. This leaves the choice of input port to iOS. Check the selected pattern on the active route. Restore both preferences after deactivation. In repeated comparisons, iOS selected Front Cardioid with either order. Changing preferences while inactive reduced the player's route change notifications from six to two.

**Voice processing.** Playback stayed very quiet between activating `voiceChat` and starting the unit. Inserting delays between those calls prolonged the drop. Playback then rose gradually to a lower level. Advanced ducking, enabling the output bus with silence and reusing the initialized unit across deactivations each left a gap.

Separating the shutdown calls located the second drop. For half a second after `AudioOutputUnitStop`, the speaker stayed at the same reduced level as during capture. The drop began when the app uninitialized and disposed of the unit. Playback stayed very quiet until the app deactivated the session.

**Between recordings.** Keeping both the session active and Voice Processing I/O initialized avoided detectable playback gaps at the first stop and the next start with either player. The app called `AudioOutputUnitStop` between takes. The unit reported stopped and delivered no callbacks during pauses of roughly one, three and seven seconds. `AudioOutputUnitStart` took 33–38 ms on restart. These checks measured what the app received. They didn't check the system's microphone indicator.

Playback stayed quieter between takes, including with advanced ducking. The initial and final gaps remained. With the same unit but a session deactivation between takes, playback recovered its level and both intermediate gaps returned. Switching to default mode while stopped interrupted the player even when the app explicitly requested mixing.

**Capture sessions.** An [Apple media engineer](https://developer.apple.com/forums/thread/22564?answerId=74778022#74778022) attributed a playback glitch to reconfiguring an output route for input and output. Since iOS 10, [automatic capture sessions](https://developer.apple.com/documentation/avfaudio/avaudiosession/setaggregatediopreference%28_%3A%29) can run the two separately on iPhones and iPads that support Live Photos. Without a capture session, [`playAndRecord` runs them together](https://developer.apple.com/documentation/avfaudio/avaudiosession/iotype/notspecified). The [I/O preference](https://developer.apple.com/documentation/avfaudio/avaudiosession/iotype) offers only the system default and an explicit request to run them together.

With automatic configuration and `configuresApplicationAudioSessionToMixWithOthers`, neither player had a detectable gap. Changing only the I/O preference from `notSpecified` to `aggregated` brought back gaps at both ends. Each lasted about 0.2 s with `AVAudioPlayer` and 0.4 s with `AVPlayer`.

Adding Voice Processing I/O to the running capture session interrupted and deactivated the other app's audio session. This happened both when the recorder explicitly selected voice chat and when it let iOS switch modes.

Automatic capture started on Front Omnidirectional even when the app requested Cardioid beforehand. Switching to Cardioid during capture kept playback continuous but produced about 0.2–0.25 s of all-zero microphone buffers with continuous timestamps. Delaying the switch moved the zeros later. Leaving the pattern alone produced no such run. Manually configuring the session for Cardioid before starting capture brought back the 0.2 s playback gaps.

## Voice chat with AirPods

On the Duo, `voiceChat` alone left the AirPods microphone out of `availableInputs`, even though Apple describes hands-free input as a side effect of the mode. Explicitly requesting [`allowBluetoothHFP`](https://developer.apple.com/documentation/avfaudio/avaudiosession/categoryoptions-swift.struct/allowbluetoothhfp) exposed the microphone. Allowing stereo playback with `allowBluetoothA2DP` alone did not.

Each comparison started in a fresh process with `playAndRecord`, `voiceChat`, `mixWithOthers` and `defaultToSpeaker`. Reading the list first without hands-free input could leave the headset absent after adding the option. See [Bluetooth audio](bluetooth-audio.md) for the order of session setup and route checks.

With both Bluetooth options and the AirPods selected, Voice Processing I/O used the AirPods for input and output at a session rate of 24 kHz. Remote I/O in default mode used them at 48 kHz with high-quality recording enabled. Playback was paused for these checks.
