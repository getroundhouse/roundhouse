//! The voice on this device, for every client: conversation mode's, where what to read, and what to tell the hub, is
//! `client-core`'s, so this is only the join, and a text read aloud on its own.

#![warn(clippy::wildcard_enum_match_arm)]

mod aloud;
mod conversations;
mod voices;

pub use aloud::Aloud;
pub use conversations::Conversations;
pub use phonon::Speed;
pub use voices::{FILES, Spoken, Voices};

/// Whether this platform speaks: Apple's systems, the only ones that run the speaking engine, so the app offers nothing
/// on Windows or Linux that speaks, and no conversation mode, which needs it. On a Mac, [`speaks_here`] says whether
/// its macOS is new enough.
pub const SPEAKS: bool = cfg!(any(target_os = "macos", target_os = "ios"));

/// The oldest macOS speech is offered on. It has been since speech was turned on, when it went with dictation's,
/// which was 14 then. The speaking engine names no older limit.
pub const OLDEST_MACOS: u8 = 14;

/// Whether this device speaks: where [`SPEAKS`], and on a Mac with [`OLDEST_MACOS`] or later.
#[cfg(target_os = "macos")]
pub fn speaks_here() -> bool {
    speaks_on(models::macos_is_at_least)
}

/// Whether this device speaks: where [`SPEAKS`].
#[cfg(not(target_os = "macos"))]
pub fn speaks_here() -> bool {
    SPEAKS
}

#[cfg(any(target_os = "macos", test))]
fn speaks_on(macos_is_at_least: impl Fn(u8) -> bool) -> bool {
    SPEAKS && macos_is_at_least(OLDEST_MACOS)
}

#[cfg(test)]
mod tests {
    use super::{SPEAKS, speaks_on};

    /// As the guide's Speech rows say.
    #[test]
    fn a_mac_speaks_from_macos_14_and_windows_and_linux_never() {
        let on = |major: u8| speaks_on(|oldest| major >= oldest);

        assert_eq!([on(13), on(14), on(26)], [false, SPEAKS, SPEAKS]);
        assert_eq!(SPEAKS, cfg!(any(target_os = "macos", target_os = "ios")));
    }
}
