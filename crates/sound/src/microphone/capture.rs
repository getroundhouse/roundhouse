use super::stream::Stream;
use super::{InputDevice, MicrophoneError, MicrophoneOptions, microphone_permission};
use crate::Permission;

pub struct Microphone {
    _stream: Stream,
    device: InputDevice,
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
        heard: impl FnMut(Vec<f32>) + Send + 'static,
        failed: impl FnMut(MicrophoneError) + Send + 'static,
    ) -> Result<Self, MicrophoneError> {
        // Without permission, a Mac records silence rather than failing, which would read as a quiet room.
        match microphone_permission() {
            Permission::Allowed => {}
            Permission::Denied => return Err(MicrophoneError::Denied),
            Permission::NotAsked => return Err(MicrophoneError::NotAsked),
        }
        let (stream, device) = Stream::open(rate, options, closed, heard, failed)?;
        Ok(Self { _stream: stream, device })
    }

    /// The one the recording began on. A change of device ends a recording, but for an iPhone's or an iPad's, which
    /// goes on with the input the system moves to.
    pub fn device(&self) -> &InputDevice {
        &self.device
    }
}
