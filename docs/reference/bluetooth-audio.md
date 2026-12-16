# Bluetooth audio on a Mac

Music can resume through AirPods before macOS switches them back to high-quality playback. [Apple describes the two Bluetooth modes](https://support.apple.com/en-us/102217). Opening the AirPods microphone changes how the Mac sends sound to the headphones, even if the app only records.

## What Core Audio reports

On macOS 27.3 with AirPods Pro, the Mac played music at 48 kHz over the Advanced Audio Distribution Profile (A2DP). Opening the microphone switched the output to the Hands-Free Profile (HFP) with a 24 kHz encoder.

Core Audio listed both output rates with two channels and only one input format, a single channel at 24 kHz. A [property listener](https://developer.apple.com/documentation/coreaudio/audioobjectaddpropertylistenerblock%28_%3A_%3A_%3A_%3A%29) on the output device's `kAudioDevicePropertyNominalSampleRate` received a notification when the rate returned to 48 kHz. The channel count alone couldn't distinguish the modes.

Apple offers [high-quality Bluetooth recording](https://developer.apple.com/documentation/avfaudio/avaudiosession/categoryoptions-swift.struct/bluetoothhighqualityrecording) on iOS and iPadOS. The macOS 27.3 SDK marks both that option and its [capture session equivalent](https://developer.apple.com/documentation/avfoundation/avcapturesession/configuresapplicationaudiosessionforbluetoothhighqualityrecording) unavailable on macOS.

When the microphone stopped, Core Audio scheduled the switch back to A2DP for two seconds later. Music reopened its output stream on HFP in the meantime. Opening the microphone again within that interval could keep HFP active. Applications can't rely on that delay across devices and system versions.

The Mac's system log shows the order of events under process `coreaudiod`, category `BTAudio`. Look for `BTAudioInputShimDevice: StopIO`, the player's `BluetoothHALPlugIn_StartIO` and `UpdateCurrentBTAudioDeviceFromSampleRate A2DP`. The timestamps alone can't establish the cause of an audible glitch.

## When Roundhouse resumes playback

With **Pause media while dictating** on, Roundhouse checks the Mac’s default output after dictation. For Bluetooth outputs it treats a rate below 44.1 kHz as a sign that the headset may still be in voice mode. The playback thread waits for the rate to recover or the output to change. It gives up after three seconds because another app can keep the microphone open. If it can’t read the rate or listen for changes, it resumes right away.

Starting dictation again during the wait keeps the same pause. Quitting ends the wait. **Mute sound while dictating** works independently and releases the mute as soon as dictation stops.

## Choosing the input separately

On macOS, `cpal` 0.18.2 reads `kAudioHardwarePropertyDefaultInputDevice` when asked for the default microphone. It binds the input stream to the device it opens. An app can open the Mac's built-in microphone while the AirPods play music, leaving the system defaults alone.

To isolate the switch, keep the AirPods as output and choose the built-in microphone in Roundhouse under **Settings › Voice**. Roundhouse saves the device ID on this computer and resolves it again for each recording. A new device with the same name gets no recordings unless the person chooses it. Close Sound settings before comparing playback. The Input pane itself uses the selected microphone.
