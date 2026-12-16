//! On desktop systems each stream can open a different device.

use cpal::traits::{DeviceTrait as _, HostTrait as _};

use crate::microphone::{MicrophoneChoice, MicrophoneError, MicrophoneOptions, Microphones};

pub(in crate::microphone) struct Session;

impl Session {
    pub(in crate::microphone) fn start(
        options: &MicrophoneOptions,
        _closed: &flume::Receiver<()>,
        _taken: impl Fn(MicrophoneError) + Send + Sync + 'static,
    ) -> Result<(Self, cpal::Device), MicrophoneError> {
        Ok((Self, device(options.choice.as_ref())?))
    }
}

impl MicrophoneChoice {
    /// Check the saved input for Settings without querying the names or formats of other devices.
    pub fn current_name(&self) -> Result<String, MicrophoneError> {
        let input = device(Some(self))?;
        Ok(name(&input).unwrap_or_else(|| self.name.clone()))
    }
}

impl Microphones {
    /// For the picker only. Listing inputs never starts a stream.
    pub fn list() -> Result<Self, MicrophoneError> {
        let host = cpal::default_host();
        let default_name = host.default_input_device().as_ref().and_then(name);
        let mut inputs = Vec::new();
        for (id, device) in devices(&host)? {
            if device.supports_input()
                && let Some(name) = name(&device)
                && !inputs.iter().any(|input: &MicrophoneChoice| input.id == id)
            {
                inputs.push(MicrophoneChoice { id, name });
            }
        }
        inputs.sort_by_cached_key(|input| input.name.to_lowercase());
        Ok(Self { default_name, inputs })
    }
}

pub(in crate::microphone) fn name(device: &cpal::Device) -> Option<String> {
    Some(device.description().ok()?.name().to_string())
}

/// Use the ID exactly as listed. CPAL's ALSA `device_by_id` can append ",DEV=0" to an ID listed without it.
fn devices(host: &cpal::Host) -> Result<impl Iterator<Item = (String, cpal::Device)>, MicrophoneError> {
    let devices = host.devices().map_err(|error| MicrophoneError::Failed(error.to_string()))?;
    Ok(devices.filter_map(|device| Some((device.id().ok()?.to_string(), device))))
}

/// Resolve again on the capture thread. A default recording never needs the list or a named device's settings.
fn device(choice: Option<&MicrophoneChoice>) -> Result<cpal::Device, MicrophoneError> {
    let host = cpal::default_host();
    resolve(choice, || host.default_input_device(), || devices(&host), cpal::traits::DeviceTrait::supports_input)
}

fn resolve<D, I: Iterator<Item = (String, D)>>(
    choice: Option<&MicrophoneChoice>,
    default: impl FnOnce() -> Option<D>,
    devices: impl FnOnce() -> Result<I, MicrophoneError>,
    is_input: impl Fn(&D) -> bool,
) -> Result<D, MicrophoneError> {
    let Some(choice) = choice else { return default().ok_or(MicrophoneError::Missing) };
    choice.find(devices()?, is_input)
}

#[cfg(test)]
mod tests {
    use super::{MicrophoneChoice, MicrophoneError, resolve};

    #[test]
    fn following_the_default_never_enumerates_inputs() {
        for default in [Some("Laptop"), None] {
            let result =
                resolve(None, || default, || -> Result<std::iter::Empty<_>, _> { panic!("no list needed") }, |_| true);
            assert_eq!(result, default.ok_or(MicrophoneError::Missing));
        }
    }

    #[test]
    fn the_exact_listed_id_survives_renaming_and_reconnection_and_never_falls_back() {
        let saved = MicrophoneChoice { id: "alsa:sysdefault:CARD=USB".into(), name: "Desk".into() };
        let open = |current: Option<&'static str>| {
            let another = ("alsa:sysdefault:CARD=USB,DEV=0".into(), "Desk");
            let devices = std::iter::once(another).chain(current.map(|name| (saved.id.clone(), name)));
            resolve(Some(&saved), || panic!("must not open the default"), || Ok(devices), |name| *name != "Output")
        };

        assert_eq!(open(Some("Desk")), Ok("Desk"));
        assert_eq!(open(None), Err(MicrophoneError::Disconnected(saved.name.clone())));
        assert_eq!(open(Some("Output")), Err(MicrophoneError::Disconnected(saved.name.clone())));
        assert_eq!(open(Some("Studio")), Ok("Studio"));
    }
}
