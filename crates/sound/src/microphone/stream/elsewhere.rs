//! On desktop systems each stream can open a different device.

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{ErrorKind, SampleFormat};

use crate::microphone::capture::check_opening;
use crate::microphone::{InputDevice, MicrophoneChoice, MicrophoneError, MicrophoneOptions, Microphones};
use crate::resample::Resampler;

pub(in crate::microphone) struct Stream {
    _stream: cpal::Stream,
}

impl Stream {
    pub(in crate::microphone) fn open(
        rate: u32,
        options: MicrophoneOptions,
        closed: &flume::Receiver<()>,
        mut heard: impl FnMut(Vec<f32>) + Send + 'static,
        mut failed: impl FnMut(MicrophoneError) + Send + 'static,
    ) -> Result<(Self, InputDevice), MicrophoneError> {
        let MicrophoneOptions { choice, pause_media: _ } = options;
        let (device, chosen) = device(choice.as_ref())?;
        let chosen = chosen.map(|input| input.name.clone());
        let failure = move |error: &cpal::Error| match (failure(error), &chosen) {
            (MicrophoneError::Missing, Some(name)) => MicrophoneError::Disconnected(name.clone()),
            (error, _) => error,
        };
        check_opening(closed)?;
        let config = device.default_input_config().map_err(|e| failure(&e))?;
        let mut resampler = Resampler::new(config.sample_rate(), config.channels(), rate);
        let input = InputDevice { name: name(&device), sample_rate: config.sample_rate(), channels: config.channels() };
        let stream_failure = failure.clone();
        let on_error = move |e: cpal::Error| {
            // A few samples lost, and the stream carries on. Anything else ends it, a change of device included, since
            // the resampler is for this device's rate and channels.
            if e.kind() != ErrorKind::Xrun {
                failed(stream_failure(&e));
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
        Ok((Self { _stream: stream }, input))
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

impl MicrophoneChoice {
    /// Check the saved input for Settings without querying the names or formats of other devices.
    pub fn current_name(&self) -> Result<String, MicrophoneError> {
        let input = self.find(devices(&cpal::default_host())?, cpal::traits::DeviceTrait::supports_input)?;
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

fn name(device: &cpal::Device) -> Option<String> {
    Some(device.description().ok()?.name().to_string())
}

/// Use the ID exactly as listed. CPAL's ALSA `device_by_id` can append ",DEV=0" to an ID listed without it.
fn devices(host: &cpal::Host) -> Result<impl Iterator<Item = (String, cpal::Device)>, MicrophoneError> {
    let devices = host.devices().map_err(|error| MicrophoneError::Failed(error.to_string()))?;
    Ok(devices.filter_map(|device| Some((device.id().ok()?.to_string(), device))))
}

/// Resolve again on the capture thread. A default recording never needs the list or a named device's settings.
fn device(choice: Option<&MicrophoneChoice>) -> Result<(cpal::Device, Option<&MicrophoneChoice>), MicrophoneError> {
    let host = cpal::default_host();
    resolve(choice, || host.default_input_device(), || devices(&host), cpal::traits::DeviceTrait::supports_input)
}

/// The chosen input, with the choice, if it's connected. Otherwise the system's default, as with none chosen, so a
/// microphone left unplugged doesn't stop a recording.
fn resolve<D, I: Iterator<Item = (String, D)>>(
    choice: Option<&MicrophoneChoice>,
    default: impl FnOnce() -> Option<D>,
    devices: impl FnOnce() -> Result<I, MicrophoneError>,
    is_input: impl Fn(&D) -> bool,
) -> Result<(D, Option<&MicrophoneChoice>), MicrophoneError> {
    if let Some(choice) = choice
        && let Ok(chosen) = choice.find(devices()?, is_input)
    {
        return Ok((chosen, Some(choice)));
    }
    Ok((default().ok_or(MicrophoneError::Missing)?, None))
}

#[cfg(test)]
mod tests {
    use super::{MicrophoneChoice, MicrophoneError, resolve};

    #[test]
    fn following_the_default_never_enumerates_inputs() {
        for default in [Some("Laptop"), None] {
            let result =
                resolve(None, || default, || -> Result<std::iter::Empty<_>, _> { panic!("no list needed") }, |_| true);
            assert_eq!(result, default.map(|device| (device, None)).ok_or(MicrophoneError::Missing));
        }
    }

    #[test]
    fn the_exact_listed_id_survives_renaming_and_one_thats_gone_falls_back_to_the_default() {
        let saved = MicrophoneChoice { id: "alsa:sysdefault:CARD=USB".into(), name: "Desk".into() };
        let open = |current: Option<&'static str>, default: Option<&'static str>| {
            let another = ("alsa:sysdefault:CARD=USB,DEV=0".into(), "Desk");
            let devices = std::iter::once(another).chain(current.map(|name| (saved.id.clone(), name)));
            resolve(Some(&saved), || default, || Ok(devices), |name| *name != "Output")
        };

        assert_eq!(open(Some("Desk"), Some("Laptop")), Ok(("Desk", Some(&saved))));
        assert_eq!(open(Some("Studio"), Some("Laptop")), Ok(("Studio", Some(&saved))));
        assert_eq!(open(None, Some("Laptop")), Ok(("Laptop", None)));
        assert_eq!(open(Some("Output"), Some("Laptop")), Ok(("Laptop", None)));
        assert_eq!(open(None, None), Err(MicrophoneError::Missing));
    }
}
