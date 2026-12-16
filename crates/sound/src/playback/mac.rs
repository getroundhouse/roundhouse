use std::time::{Duration, Instant};

use objc2_core_audio::{
    AudioObjectID, kAudioDevicePropertyNominalSampleRate, kAudioDevicePropertyTransportType,
    kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE,
    kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectSystemObject,
};

use super::rate;
use crate::core_audio::{Listener, default_output, global, rate as sample_rate, read_u32};

/// macOS can take just over two seconds to return to music mode. Another app can keep the microphone open indefinitely.
const LIMIT: Duration = Duration::from_secs(3);

pub(crate) fn wait<T>(pause: &mut now_playing::Paused, jobs: &flume::Receiver<T>) -> Option<T> {
    if pause.ended() {
        return None;
    }
    let device = default_output()?;
    let transport = read_u32(device, global(kAudioDevicePropertyTransportType))?;
    if ![kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE].contains(&transport)
        || !rate::voice(sample_rate(device))
    {
        return None;
    }

    let until = Instant::now() + LIMIT;
    let (notify, changed) = flume::bounded(1);
    let system = AudioObjectID::try_from(kAudioObjectSystemObject).ok()?;
    let _route = Listener::new(system, kAudioHardwarePropertyDefaultOutputDevice, notify.clone())?;
    let _rate = Listener::new(device, kAudioDevicePropertyNominalSampleRate, notify)?;
    let current = || {
        if default_output()? != device {
            return None;
        }
        sample_rate(device)
    };
    rate::wait(jobs, &changed, current, until)
}
