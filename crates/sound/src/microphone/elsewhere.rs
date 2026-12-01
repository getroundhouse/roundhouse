use super::{InputDevice, MicrophoneError};
use crate::Permission;

pub enum Microphone {}

impl Microphone {
    pub fn open(
        _rate: u32,
        _heard: impl FnMut(Vec<f32>) + Send + 'static,
        _failed: impl FnMut(MicrophoneError) + Send + 'static,
    ) -> Result<Self, MicrophoneError> {
        Err(MicrophoneError::Missing)
    }

    pub fn device(&self) -> &InputDevice {
        match *self {}
    }
}

/// Neither system asks a person before an app records, as a Mac does.
pub fn microphone_permission() -> Permission {
    Permission::Allowed
}

pub fn ask_for_microphone(answered: impl FnOnce(bool) + Send + 'static) {
    answered(true);
}
