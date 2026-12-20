use std::path::Path;

use client_core::this_device::RecordingFolder;
pub(crate) use client_ui::recordings::observe;
#[cfg(any(test, feature = "testing"))]
pub use client_ui::recordings::recordings_take;
use client_ui::recordings::{self, Recordings};
pub use client_ui::recordings::{DELETE, STATUS};
use gpui_kit::App;

use crate::asking::Question;

pub(super) fn start(data_dir: &Path, build: &'static str, cx: &mut App) {
    let folder = RecordingFolder::new(data_dir, private_files::create_dir_all, private_files::file_options);
    recordings::start(folder, build.to_string(), |cx| crate::settings::get(cx).keep_recordings, cx);
    crate::settings::observe_in_app(cx, recordings::follow_the_choice).detach();
    crate::saving::saved_before_quitting(Recordings::written, cx);
}

#[cfg(any(test, feature = "testing"))]
pub fn keep_recordings(on: bool, cx: &mut App) {
    crate::settings::change(cx, |settings| settings.keep_recordings = on);
}

pub(crate) fn status_box(cx: &App) -> Option<client_ui::StatusBox> {
    recordings::status_box(crate::names::HERE, ask_to_delete, cx)
}

/// Asks first, since they can't be had back.
fn ask_to_delete(cx: &mut App) {
    let asked = Question {
        id: DELETE,
        title: "Delete recordings?".into(),
        says: "Every recording kept on this Mac is deleted, with what you sent from where you dictated, and can't be \
               had back."
            .into(),
        keep: "Cancel",
        act: "Delete",
        removes: true,
    };
    crate::asking::ask_over_the_app(asked, cx, |_, cx| {
        recordings::delete(cx, |error, cx| {
            crate::asking::tell("Couldn't delete the recordings", format!("{error}."), cx);
        });
    });
}
