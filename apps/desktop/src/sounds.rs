//! The app plays a chat's sound itself rather than through a notification, so it plays with notifications turned off
//! too.

use gpui_kit::{App, AppContext as _, Global};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Sound {
    #[default]
    Chime,
    /// One of the Mac's sounds or one the person added, by its file's name without the extension.
    Mac(MacSound),
}

impl Sound {
    pub(crate) fn name(&self) -> &str {
        match self {
            Sound::Chime => "Chime",
            Sound::Mac(sound) => &sound.0,
        }
    }

    /// Chime for one this build can't read, such as one a newer build added, so the rest of the settings still read.
    pub(crate) fn or_chime<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let saved = serde_json::Value::deserialize(deserializer)?;
        Ok(serde_json::from_value(saved).unwrap_or_default())
    }
}

/// A sound's name as macOS finds it in the system's, the computer's and the person's `Library/Sounds`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct MacSound(String);

/// It reads the folders they're in, so it runs off the main thread.
fn listed() -> Vec<Sound> {
    let mut theirs = computers();
    theirs.sort_by_key(|name| name.to_lowercase());
    theirs.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    std::iter::once(Sound::Chime).chain(theirs.into_iter().map(|name| Sound::Mac(MacSound(name)))).collect()
}

struct Listed(Vec<Sound>);

impl Global for Listed {}

/// Reads the list of sounds again as Settings opens, so one added since shows.
pub(crate) fn read_list(cx: &mut App) {
    let reading = cx.background_spawn(async { listed() });
    cx.spawn(async move |cx| {
        let list = reading.await;
        cx.update(|cx| cx.set_global(Listed(list)));
    })
    .detach();
}

/// The sounds to choose from, with `chosen` among them even if it wasn't there to read.
pub(crate) fn choices(chosen: &Sound, cx: &App) -> Vec<Sound> {
    let mut choices = cx.try_global::<Listed>().map_or_else(|| vec![Sound::Chime], |listed| listed.0.clone());
    if !choices.contains(chosen) {
        choices.push(chosen.clone());
    }
    choices
}

/// Only the app as it runs has one, so a test or a picture of the app plays nothing.
pub(crate) struct Speaker;

impl Global for Speaker {}

/// Stops whatever this played before. One of the computer's that has gone since it was chosen plays Chime instead.
pub(crate) fn play(sound: &Sound, cx: &mut App) {
    #[cfg(any(test, feature = "testing"))]
    cx.default_global::<Played>().0.push(sound.name().to_string());
    if cx.has_global::<Speaker>() {
        speak(sound);
    }
}

#[cfg(target_os = "macos")]
fn speak(sound: &Sound) {
    mac::play(sound);
}

#[cfg(not(target_os = "macos"))]
fn speak(_sound: &Sound) {}

#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
struct Played(Vec<String>);

#[cfg(any(test, feature = "testing"))]
impl Global for Played {}

#[cfg(any(test, feature = "testing"))]
pub fn played(cx: &App) -> Vec<String> {
    cx.try_global::<Played>().map_or_default(|played| played.0.clone())
}

#[cfg(target_os = "macos")]
fn computers() -> Vec<String> {
    mac::sounds()
}

#[cfg(not(target_os = "macos"))]
fn computers() -> Vec<String> {
    Vec::new()
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::path::PathBuf;

    use objc2::AnyThread as _;
    use objc2::rc::Retained;
    use objc2_app_kit::NSSound;
    use objc2_foundation::{
        NSData, NSSearchPathDirectory, NSSearchPathDomainMask, NSSearchPathForDirectoriesInDomains, NSString,
    };

    use super::Sound;

    /// `tools/sounds/chime.py` makes it.
    const CHIME: &[u8] = include_bytes!("../sounds/chime.wav");

    const KINDS: [&str; 7] = ["aiff", "aif", "aifc", "caf", "wav", "mp3", "m4a"];

    thread_local! {
        /// Kept until the next sound plays, since `AppKit` stops one that's let go of.
        static PLAYING: RefCell<Option<Retained<NSSound>>> = const { RefCell::new(None) };
    }

    pub(super) fn play(sound: &Sound) {
        let theirs = match sound {
            Sound::Chime => None,
            Sound::Mac(name) => NSSound::soundNamed(&NSString::from_str(&name.0)),
        };
        let Some(sound) = theirs.or_else(|| NSSound::initWithData(NSSound::alloc(), &NSData::with_bytes(CHIME))) else {
            return;
        };
        PLAYING.with_borrow_mut(|playing| {
            if let Some(was) = playing.take() {
                was.stop();
            }
            sound.play();
            *playing = Some(sound);
        });
    }

    pub(super) fn sounds() -> Vec<String> {
        let libraries = NSSearchPathForDirectoriesInDomains(
            NSSearchPathDirectory::LibraryDirectory,
            NSSearchPathDomainMask::AllDomainsMask,
            true,
        );
        let folders = libraries.iter().map(|library| PathBuf::from(library.to_string()).join("Sounds"));
        folders
            .flat_map(|folder| std::fs::read_dir(folder).into_iter().flatten().flatten())
            .filter_map(|entry| {
                let path = entry.path();
                let kind = path.extension()?.to_str()?.to_lowercase();
                KINDS.contains(&kind.as_str()).then(|| path.file_stem()?.to_str().map(str::to_string)).flatten()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{MacSound, Sound};

    #[test]
    fn a_sound_reads_back_as_it_was_saved() {
        for sound in [Sound::Chime, Sound::Mac(MacSound("Glass".to_string()))] {
            let saved = serde_json::to_value(&sound).unwrap();

            assert_eq!(Sound::or_chime(saved).unwrap(), sound);
        }
    }

    #[test]
    fn a_sound_this_build_cant_read_is_chime() {
        for saved in [serde_json::json!("whistle"), serde_json::json!({"bundled": "whistle"}), serde_json::json!(3)] {
            assert_eq!(Sound::or_chime(saved).unwrap(), Sound::Chime);
        }
    }

    #[test]
    fn chime_comes_first_and_every_other_once() {
        let listed = super::listed();

        assert_eq!(listed.first(), Some(&Sound::Chime));
        let names: Vec<String> = listed.iter().map(|sound| sound.name().to_lowercase()).collect();
        let mut once = names.clone();
        once.dedup();
        assert_eq!(names, once);
    }
}
