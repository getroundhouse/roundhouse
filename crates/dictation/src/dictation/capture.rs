//! The microphone has its own lifetime, independent of model calls. Only this thread opens and drops it; the
//! recording handle, overflow and device failure all wake it directly, without going through recognition.

use std::any::Any;
use std::sync::Arc;

use opentelemetry::trace::{Span as _, Status, Tracer as _};
use opentelemetry::{Context, global};
use sound::{InputDevice, Microphone, MicrophoneError, MicrophoneOptions};

use super::buffer::Buffer;
use super::recording::Input;
use crate::{DictationError, SAMPLE_RATE};

/// Tests supply a watched resource through the same path, without opening the person's microphone.
pub(super) type Open = Arc<dyn Fn(Buffer, MicrophoneOptions) -> Result<Opened, DictationError> + Send + Sync>;

/// What capture opened. Its concrete type matters only to its destructor.
pub(super) struct Opened {
    pub(super) resource: Box<dyn Any>,
    pub(super) device: InputDevice,
}

pub(super) struct Capture(Buffer);

impl Capture {
    /// No device if the recording had ended before it opened one.
    pub(super) fn start(
        buffer: Buffer,
        options: MicrophoneOptions,
        open: Open,
    ) -> Result<(Self, Option<InputDevice>), DictationError> {
        let (started, ready) = flume::bounded(1);
        let capture = buffer.clone();
        let parent = Context::current();
        std::thread::Builder::new()
            .name("dictation-microphone".to_string())
            .spawn(move || {
                if !capture.accepting() {
                    let _ = started.send(Ok(None));
                    return;
                }
                let _active = parent.attach();
                let tracer = global::tracer("dictation");
                let mut opening = tracer.start("microphone.open");
                let opened = open(capture.clone(), options);
                if opened.is_err() && capture.accepting() {
                    opening.set_status(Status::error("microphone"));
                }
                opening.end();
                match opened {
                    // Stop or Cancel can arrive while the system is switching microphones. The buffer already
                    // holds the ending, even if opening consumed the wake-up.
                    _ if !capture.accepting() => {
                        let _ = started.send(Ok(None));
                    }
                    Ok(Opened { resource, device }) => {
                        let _span = tracer.start("microphone.capture");
                        if let Some(progress) = &capture.progress {
                            progress.opened();
                        }
                        let _ = started.send(Ok(Some(device)));
                        let _ = capture.closed().recv();
                        drop(resource);
                    }
                    Err(error) => {
                        let _ = started.send(Err(error));
                    }
                }
            })
            .map_err(|error| MicrophoneError::Failed(error.to_string()))?;
        let device =
            ready.recv().map_err(|_| MicrophoneError::Failed("capture stopped while opening".to_string()))??;
        Ok((Self(buffer), device))
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.0.end(Input::Cancel);
    }
}

pub(super) fn microphone(buffer: Buffer, options: MicrophoneOptions) -> Result<Opened, DictationError> {
    let failed = buffer.clone();
    let closed = buffer.closed().clone();
    let microphone = Microphone::open(
        SAMPLE_RATE,
        options,
        &closed,
        move |audio| buffer.audio(audio),
        move |error| failed.end(Input::Lost(error)),
    )?;
    let device = microphone.device().clone();
    Ok(Opened { resource: Box::new(microphone), device })
}
