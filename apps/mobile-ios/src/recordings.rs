//! Keep the same files as the desktop app. Exclude the whole folder before the first write, including sent text.

use std::path::Path;

use client_core::this_device::RecordingFolder;
use client_ui::recordings;
use gpui_kit::{App, Global, SharedString};

use crate::{private, settings};

pub(crate) enum Deletion {
    Idle,
    Asking,
    Failed(SharedString),
}

impl Global for Deletion {}

pub(crate) fn start(data_dir: &Path, cx: &mut App) {
    let folder = RecordingFolder::new(data_dir, private::create_dir, private::file_options);
    recordings::start(folder, build(), |cx| settings::get(cx).keep_recordings, cx);
    settings::observe(cx, recordings::follow_the_choice).detach();
    cx.set_global(Deletion::Idle);
}

#[cfg(target_os = "ios")]
fn build() -> String {
    use objc2_foundation::{NSBundle, NSString};

    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("CFBundleVersion"))
        .and_then(|value| value.downcast::<NSString>().ok())
        .map_or_else(|| env!("CARGO_PKG_VERSION").to_string(), |version| version.to_string())
}

#[cfg(not(target_os = "ios"))]
fn build() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

pub(crate) fn ask(cx: &mut App) {
    cx.set_global(Deletion::Asking);
}

pub(crate) fn answer(delete: bool, cx: &mut App) {
    cx.set_global(Deletion::Idle);
    if delete {
        recordings::delete(cx, |error, cx| {
            cx.set_global(Deletion::Failed(format!("Couldn't delete the recordings. {error}").into()));
        });
    }
}
