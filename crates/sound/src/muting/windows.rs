//! Each call waits on the Windows Audio service, another process, so only the thread in `holding` makes them.

use std::marker::PhantomData;
use std::ptr;

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::core::{BOOL, HSTRING, Result};

/// The endpoint muted, by its ID, which names it whichever endpoint is the default.
pub(super) struct Muted(HSTRING);

/// `None` where nothing was muted, so nothing is to be unmuted: there's no output endpoint, or it's muted already.
pub(super) fn mute_default() -> Option<Muted> {
    // First, so it's dropped after every COM object below.
    let com = Com::initialize()?;
    let endpoint = default_output(&com).ok()?;
    let volume = volume(&endpoint).ok()?;
    if is_muted(&volume).ok()? {
        return None;
    }
    // Before muting, so whatever is muted can be found to unmute.
    let id = id(&endpoint).ok()?;
    set_muted(&volume, true).ok()?;
    Some(Muted(id))
}

/// Unmutes the endpoint even once sound plays from another, such as headphones plugged in meanwhile, so it's left as
/// it was.
pub(super) fn unmute(Muted(id): Muted) {
    let Some(com) = Com::initialize() else { return };
    // An endpoint that's gone, such as headphones unplugged, can't be found or unmuted, and needs no more.
    let _ = found(&com, &id).and_then(|endpoint| set_muted(&volume(&endpoint)?, false));
}

/// COM, initialized on this thread until dropped.
struct Com {
    /// Not `Send`, so it's uninitialized on the thread it was initialized on.
    _on_this_thread: PhantomData<*const ()>,
}

impl Com {
    fn initialize() -> Option<Self> {
        // SAFETY: Nothing is passed as the reserved argument, and `drop` balances a successful call on this thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().ok()?;
        Some(Self { _on_this_thread: PhantomData })
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: This balances the call in `initialize`, on the same thread, as `Com` isn't `Send`.
        unsafe { CoUninitialize() };
    }
}

/// Takes `Com` so that no COM object is made before COM is initialized.
fn endpoints(_: &Com) -> Result<IMMDeviceEnumerator> {
    // SAFETY: COM is initialized on this thread, and no outer object is passed.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

/// The output music and video play from, which is what would drown out dictating.
fn default_output(com: &Com) -> Result<IMMDevice> {
    // SAFETY: The enumerator is a live COM object on this thread, and the call takes no pointers.
    unsafe { endpoints(com)?.GetDefaultAudioEndpoint(eRender, eMultimedia) }
}

fn found(com: &Com, id: &HSTRING) -> Result<IMMDevice> {
    // SAFETY: The enumerator is a live COM object on this thread, and `id` outlives the call.
    unsafe { endpoints(com)?.GetDevice(id) }
}

fn id(endpoint: &IMMDevice) -> Result<HSTRING> {
    // SAFETY: `GetId` gives a string it allocated with `CoTaskMemAlloc`, which is copied, and then freed once.
    unsafe {
        let id = endpoint.GetId()?;
        let copied = id.to_hstring();
        CoTaskMemFree(Some(id.0.cast_const().cast()));
        Ok(copied)
    }
}

fn volume(endpoint: &IMMDevice) -> Result<IAudioEndpointVolume> {
    // SAFETY: The endpoint is a live COM object on this thread, and no activation parameters are passed.
    unsafe { endpoint.Activate(CLSCTX_ALL, None) }
}

fn is_muted(volume: &IAudioEndpointVolume) -> Result<bool> {
    // SAFETY: The volume is a live COM object on this thread, and the call takes no pointers.
    unsafe { volume.GetMute() }.map(BOOL::as_bool)
}

/// The mute of the endpoint as a whole, rather than of one of its channels.
fn set_muted(volume: &IAudioEndpointVolume, muted: bool) -> Result<()> {
    // SAFETY: The volume is a live COM object on this thread, and a null event context is allowed.
    unsafe { volume.SetMute(muted, ptr::null()) }
}

#[cfg(test)]
mod tests {
    use windows::core::HSTRING;

    use super::{Com, Muted, default_output, found, id, is_muted, mute_default, set_muted, unmute, volume};

    /// Puts the default output's mute back once dropped, as it was when made, even after a failure partway. It sets the
    /// mute itself, not through `mute_default` or `unmute`, which may be what failed.
    struct PutBack {
        id: HSTRING,
        muted: bool,
    }

    impl PutBack {
        fn default_output() -> Self {
            let com = Com::initialize().unwrap();
            let endpoint = default_output(&com).unwrap();
            Self { id: id(&endpoint).unwrap(), muted: is_muted(&volume(&endpoint).unwrap()).unwrap() }
        }
    }

    impl Drop for PutBack {
        fn drop(&mut self) {
            set(&self.id, self.muted);
        }
    }

    fn muted(id: &HSTRING) -> bool {
        let com = Com::initialize().unwrap();
        is_muted(&volume(&found(&com, id).unwrap()).unwrap()).unwrap()
    }

    fn set(id: &HSTRING, muted: bool) {
        let com = Com::initialize().unwrap();
        set_muted(&volume(&found(&com, id).unwrap()).unwrap(), muted).unwrap();
    }

    #[test]
    #[ignore = "mutes this computer's sound for a moment"]
    fn the_default_output_is_muted_only_if_it_was_not_and_only_it_is_unmuted_after() {
        let output = PutBack::default_output();
        set(&output.id, false);
        let gone = Muted(HSTRING::from("{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}"));

        let muting = mute_default().unwrap();
        assert_eq!(muting.0, output.id, "it mutes the default output");
        assert!(muted(&output.id));
        assert!(mute_default().is_none(), "an output muted already is left to whoever muted it");
        unmute(gone);
        assert!(muted(&output.id), "unmuting an endpoint that's gone touches no other");
        unmute(muting);

        assert!(!muted(&output.id));
    }
}
