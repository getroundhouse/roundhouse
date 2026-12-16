use std::sync::Arc;

use cpal::traits::{DeviceTrait as _, StreamTrait as _};
use cpal::{ErrorKind, SampleFormat};
use parking_lot::Mutex;

use super::session::{self, Session};
use super::{InputDevice, MicrophoneError, MicrophoneOptions, microphone_permission};
use crate::Permission;
use crate::resample::Resampler;

pub struct Microphone {
    // Dropped in this order: the stream stops before the session lets go of the microphone.
    _stream: cpal::Stream,
    device: InputDevice,
    _session: Session,
}

pub(super) fn check_opening(closed: &flume::Receiver<()>) -> Result<(), MicrophoneError> {
    if closed.is_empty() { Ok(()) } else { Err(MicrophoneError::Interrupted) }
}

impl Microphone {
    /// The system calls `heard` on one of its threads with each buffer, at `rate` in one channel, and `failed` if the
    /// device stops working, such as when it's unplugged, or the system takes it for a call.
    /// A message on `closed` interrupts startup, including a pending Bluetooth route change.
    pub fn open(
        rate: u32,
        options: MicrophoneOptions,
        closed: &flume::Receiver<()>,
        mut heard: impl FnMut(Vec<f32>) + Send + 'static,
        failed: impl FnMut(MicrophoneError) + Send + 'static,
    ) -> Result<Self, MicrophoneError> {
        // Without permission, a Mac records silence rather than failing, which would read as a quiet room.
        match microphone_permission() {
            Permission::Allowed => {}
            Permission::Denied => return Err(MicrophoneError::Denied),
            Permission::NotAsked => return Err(MicrophoneError::NotAsked),
        }
        let failed = Arc::new(Mutex::new(failed));
        let taken = Arc::clone(&failed);
        let (session, device) = Session::start(&options, closed, move |error| (taken.lock())(error))?;
        let failure = move |error: &cpal::Error| match (failure(error), &options.choice) {
            (MicrophoneError::Missing, Some(input)) => MicrophoneError::Disconnected(input.name.clone()),
            (error, _) => error,
        };
        check_opening(closed)?;
        let config = device.default_input_config().map_err(|e| failure(&e))?;
        let mut resampler = Resampler::new(config.sample_rate(), config.channels(), rate);
        let name = session::name(&device);
        let input = InputDevice { name, sample_rate: config.sample_rate(), channels: config.channels() };
        let stream_failure = failure.clone();
        let on_error = move |e: cpal::Error| {
            // A few samples lost, and the stream carries on. Anything else ends it, a change of device included, since
            // the resampler is for this device's rate and channels.
            if e.kind() != ErrorKind::Xrun {
                (failed.lock())(stream_failure(&e));
            }
        };
        let format = config.sample_format();
        let stream = if format == SampleFormat::F32 {
            device.build_input_stream::<f32, _, _>(
                config.config(),
                move |data, _| heard(resampler.push(data)),
                on_error,
                None,
            )
        } else if format == SampleFormat::I16 {
            device.build_input_stream::<i16, _, _>(
                config.config(),
                move |data, _| {
                    let data: Vec<f32> = data.iter().map(|&s| f32::from(s) / 32_768.0).collect();
                    heard(resampler.push(&data));
                },
                on_error,
                None,
            )
        } else {
            return Err(MicrophoneError::Failed(format!("it gives its samples as {format}")));
        }
        .map_err(|e| failure(&e))?;
        check_opening(closed)?;
        stream.play().map_err(|e| failure(&e))?;
        Ok(Self { _stream: stream, device: input, _session: session })
    }

    /// For as long as it's heard, since a change of device ends it.
    pub fn device(&self) -> &InputDevice {
        &self.device
    }
}

fn failure(e: &cpal::Error) -> MicrophoneError {
    // Compared rather than matched, since `cpal` can add kinds, and every other is the device failing.
    if e.kind() == ErrorKind::PermissionDenied {
        MicrophoneError::Denied
    } else if e.kind() == ErrorKind::DeviceNotAvailable {
        MicrophoneError::Missing
    } else {
        MicrophoneError::Failed(e.to_string())
    }
}
