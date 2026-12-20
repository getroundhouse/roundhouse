//! The system's unit for the hardware's input and output, with only its input on. It hears whichever input the audio
//! session routes to and converts it to the format it was started with, so a recording carries on when the route
//! changes.

use std::ffi::c_void;
use std::ptr::{self, NonNull};

use objc2_audio_toolbox::{
    AURenderCallbackStruct, AudioComponentDescription, AudioComponentFindNext, AudioComponentInstanceDispose,
    AudioComponentInstanceNew, AudioOutputUnitStart, AudioOutputUnitStop, AudioUnit, AudioUnitInitialize,
    AudioUnitRender, AudioUnitRenderActionFlags, AudioUnitSetProperty, AudioUnitUninitialize,
    kAudioOutputUnitProperty_EnableIO, kAudioOutputUnitProperty_SetInputCallback, kAudioUnitManufacturer_Apple,
    kAudioUnitProperty_StreamFormat, kAudioUnitScope_Global, kAudioUnitScope_Input, kAudioUnitScope_Output,
    kAudioUnitType_Output,
};
use objc2_core_audio_types::{
    AudioBuffer, AudioBufferList, AudioStreamBasicDescription, AudioTimeStamp, kAudioFormatFlagIsFloat,
    kAudioFormatFlagIsPacked, kAudioFormatLinearPCM,
};

use crate::microphone::MicrophoneError;

/// `kAudioUnitSubType_RemoteIO`, which the bindings leave out.
const REMOTE_IO: u32 = u32::from_be_bytes(*b"rioc");
/// The unit's two elements.
const MICROPHONE: u32 = 1;
const SPEAKER: u32 = 0;
/// An `f32`'s.
const SAMPLE_BYTES: u32 = 4;

/// It stays on the thread that started it.
pub(super) struct Unit {
    unit: AudioUnit,
    hearing: *mut Hearing,
}

/// What `render` works with, which only the audio thread touches while the unit runs.
struct Hearing {
    unit: AudioUnit,
    channels: u16,
    samples: Vec<f32>,
    heard: Heard,
    errors: u64,
    last_error: i32,
}

type Heard = Box<dyn FnMut(&[f32]) + Send>;

impl Unit {
    /// The system calls `heard` on its audio thread with each buffer, at `rate` with `channels` interleaved.
    pub(super) fn start(
        rate: u32,
        channels: u16,
        heard: impl FnMut(&[f32]) + Send + 'static,
    ) -> Result<Self, MicrophoneError> {
        let description = AudioComponentDescription {
            componentType: kAudioUnitType_Output,
            componentSubType: REMOTE_IO,
            componentManufacturer: kAudioUnitManufacturer_Apple,
            componentFlags: 0,
            componentFlagsMask: 0,
        };
        // SAFETY: a null component starts the search, and the description lives through the call.
        let component = unsafe { AudioComponentFindNext(ptr::null_mut(), NonNull::from(&description)) };
        if component.is_null() {
            return Err(MicrophoneError::Failed("this system can't record".to_string()));
        }
        let mut unit: AudioUnit = ptr::null_mut();
        // SAFETY: the component was just found, and the call writes the new unit to this local.
        check(unsafe { AudioComponentInstanceNew(component, NonNull::from(&mut unit)) })?;
        let hearing = Hearing { unit, channels, samples: Vec::new(), heard: Box::new(heard), errors: 0, last_error: 0 };
        // From here, dropping this disposes of the unit.
        let this = Self { unit, hearing: Box::into_raw(Box::new(hearing)) };
        // SAFETY: each value is the type its property takes.
        unsafe {
            this.set(kAudioOutputUnitProperty_EnableIO, kAudioUnitScope_Input, MICROPHONE, &1_u32)?;
            this.set(kAudioOutputUnitProperty_EnableIO, kAudioUnitScope_Output, SPEAKER, &0_u32)?;
            this.set(kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, MICROPHONE, &format(rate, channels))?;
        }
        // SAFETY: the unit is live.
        check(unsafe { AudioUnitInitialize(unit) })?;
        let callback = AURenderCallbackStruct { inputProc: Some(render), inputProcRefCon: this.hearing.cast() };
        // SAFETY: the type this property takes. `render` gets the context it expects, which `drop` frees only after
        // the unit.
        unsafe { this.set(kAudioOutputUnitProperty_SetInputCallback, kAudioUnitScope_Global, SPEAKER, &callback)? };
        // SAFETY: the unit is live and initialized.
        check(unsafe { AudioOutputUnitStart(unit) })?;
        Ok(this)
    }

    /// # Safety
    ///
    /// `value` is what `property` takes, and whatever it points to is valid for as long as the unit uses it.
    #[expect(clippy::cast_possible_truncation, reason = "a property's value is a few bytes")]
    unsafe fn set<T>(&self, property: u32, scope: u32, element: u32, value: &T) -> Result<(), MicrophoneError> {
        let size = size_of::<T>() as u32;
        // SAFETY: the unit is live, and copies `size` bytes from `value` during the call.
        check(unsafe { AudioUnitSetProperty(self.unit, property, scope, element, ptr::from_ref(value).cast(), size) })
    }
}

impl Drop for Unit {
    fn drop(&mut self) {
        // SAFETY: the unit is live until disposed of here, and each call is harmless on one that never got as far
        // as the call it undoes. A stopped unit doesn't call `render`, so nothing else has the context when it's
        // freed.
        let hearing = unsafe {
            AudioOutputUnitStop(self.unit);
            AudioUnitUninitialize(self.unit);
            AudioComponentInstanceDispose(self.unit);
            Box::from_raw(self.hearing)
        };
        if hearing.errors != 0 {
            tracing::warn!(
                name: "microphone.render_failed",
                count = hearing.errors,
                code = hearing.last_error,
                "iOS failed to deliver microphone buffers"
            );
        }
    }
}

/// Tells the unit there's input to take. It asks the unit for nothing else: starting or stopping the unit can wait for
/// this thread while holding the lock that reading one of the unit's properties needs.
unsafe extern "C-unwind" fn render(
    context: NonNull<c_void>,
    flags: NonNull<AudioUnitRenderActionFlags>,
    time: NonNull<AudioTimeStamp>,
    bus: u32,
    frames: u32,
    _: *mut AudioBufferList,
) -> i32 {
    // SAFETY: the context `Unit::start` gave, which outlives the unit, and which only this thread uses.
    let hearing = unsafe { context.cast::<Hearing>().as_mut() };
    // The system changes how many frames a buffer holds when the route changes.
    let channels = u32::from(hearing.channels);
    hearing.samples.resize((frames * channels) as usize, 0.0);
    let buffer = AudioBuffer {
        mNumberChannels: channels,
        mDataByteSize: frames * channels * SAMPLE_BYTES,
        mData: hearing.samples.as_mut_ptr().cast(),
    };
    let mut buffers = AudioBufferList { mNumberBuffers: 1, mBuffers: [buffer] };
    // SAFETY: the unit is live while it calls this, the flags and time are the ones it passed, and the buffer has
    // room for `frames` in the unit's format.
    let status =
        unsafe { AudioUnitRender(hearing.unit, flags.as_ptr(), time, bus, frames, NonNull::from(&mut buffers)) };
    if status == 0 {
        (hearing.heard)(&hearing.samples);
    } else {
        hearing.errors += 1;
        hearing.last_error = status;
    }
    status
}

fn format(rate: u32, channels: u16) -> AudioStreamBasicDescription {
    let frame = u32::from(channels) * SAMPLE_BYTES;
    AudioStreamBasicDescription {
        mSampleRate: f64::from(rate),
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
        mBytesPerPacket: frame,
        mFramesPerPacket: 1,
        mBytesPerFrame: frame,
        mChannelsPerFrame: u32::from(channels),
        mBitsPerChannel: SAMPLE_BYTES * 8,
        mReserved: 0,
    }
}

fn check(status: i32) -> Result<(), MicrophoneError> {
    if status == 0 {
        return Ok(());
    }
    tracing::warn!(name: "microphone.unit_failed", code = status, "iOS couldn't start the audio unit");
    Err(MicrophoneError::Failed(format!("the system's audio gave error {status}")))
}
