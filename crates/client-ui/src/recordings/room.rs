use std::io;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{App, AppContext as _};

use super::kept::Recordings;
use crate::{Action, StatusBox, Tone};

/// IDs for tests and a screen reader to find them by.
pub const STATUS: &str = "recordings-status";
pub const DELETE: &str = "recordings-delete";

pub fn status_box(here: &str, ask_to_delete: fn(&mut App), cx: &App) -> Option<StatusBox> {
    let recordings = cx.try_global::<Recordings>()?;
    let being_deleted = recordings.deleting.is_some();
    if recordings.room_bytes == 0 && !being_deleted {
        return None;
    }
    let delete = Action { id: DELETE, label: "Delete recordings", off: being_deleted, act: ask_to_delete };
    let (icon, tone, detail) = if being_deleted {
        (Lucide::LoaderCircle, Tone::Busy, "Deleting recordings.".to_string())
    } else {
        (Lucide::HardDrive, Tone::Quiet, format!("Recordings take {} on {here}.", room(recordings.room_bytes)))
    };
    Some(StatusBox { id: STATUS, icon, tone, lead: None, detail: detail.into(), progress: None, action: Some(delete) })
}

/// How much room `bytes` takes, in megabytes until there's a gigabyte.
fn room(bytes: u64) -> String {
    if bytes < 999_500_000 {
        return format!("{} MB", (bytes.max(1) + 500_000).max(1_000_000) / 1_000_000);
    }
    format!("{} GB", crate::dictation_status::gigabytes(bytes))
}

pub fn delete(cx: &mut App, failed: fn(io::Error, &mut App)) {
    let recordings = cx.global_mut::<Recordings>();
    if recordings.deleting.is_some() {
        return;
    }
    recordings.finding = None;
    recordings.drop_whats_being_written();
    recordings.unsent.forget();
    let saved = recordings.written();
    let folder = recordings.folder.clone();
    let deleting = cx.spawn(async move |cx| {
        // A writer that hasn't opened its file yet mustn't recreate the folder after deletion.
        let _ = saved.recv_async().await;
        let (gone, left_bytes) =
            cx.background_spawn(async move { (folder.delete(), models::bytes_on_disk(folder.path())) }).await;
        cx.update(|cx| {
            cx.global_mut::<Recordings>().deleted(left_bytes);
            if let Err(error) = gone {
                failed(error, cx);
            }
        });
    });
    cx.global_mut::<Recordings>().deleting = Some(deleting);
}

#[cfg(test)]
mod tests {
    use super::room;

    #[test]
    fn room_is_in_megabytes_until_theres_a_gigabyte() {
        assert_eq!(room(1), "1 MB");
        assert_eq!(room(1_600_000), "2 MB");
        assert_eq!(room(999_400_000), "999 MB");
        assert_eq!(room(999_500_000), "1.0 GB");
        assert_eq!(room(2_440_000_000), "2.4 GB");
    }
}
