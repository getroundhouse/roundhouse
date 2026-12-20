use serde::{Deserialize, Serialize};

use super::MicrophoneError;

/// Captured once per recording. With no choice, follow the system default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MicrophoneOptions {
    pub choice: Option<MicrophoneChoice>,
    /// On iOS only, interrupt other apps through the recording session. Desktop players have separate controls.
    pub pause_media: bool,
}

/// Keep the last known name so a disconnected microphone can still be identified. Only its ID selects it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MicrophoneChoice {
    pub id: String,
    pub name: String,
}

impl MicrophoneChoice {
    pub(super) fn find<D>(
        &self,
        mut devices: impl Iterator<Item = (impl AsRef<str>, D)>,
        is_input: impl Fn(&D) -> bool,
    ) -> Result<D, MicrophoneError> {
        devices
            .find_map(|(id, device)| (id.as_ref() == self.id && is_input(&device)).then_some(device))
            .ok_or_else(|| MicrophoneError::Disconnected(self.name.clone()))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Microphones {
    pub default_name: Option<String>,
    pub inputs: Vec<MicrophoneChoice>,
}

impl Microphones {
    pub fn name_of(&self, choice: &MicrophoneChoice) -> Result<String, MicrophoneError> {
        choice.find(self.inputs.iter().map(|input| (input.id.as_str(), &input.name)), |_| true).cloned()
    }
}
