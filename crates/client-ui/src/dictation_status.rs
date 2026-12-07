//! The box Settings draws under the setting, and the microphone opens while dictation isn't ready, as
//! `docs/spec/settings.md` says.

use gpui_kit::App;
use gpui_kit::assets::IconName as Lucide;

use dictation::{DoesntRunHere, Failure, Model, Readiness};

use crate::{Action, StatusBox, Tone};

/// IDs for tests and a screen reader to find the box and its buttons by.
pub const STATUS: &str = "dictation-status";
pub const RETRY: &str = "dictation-retry";
pub const DELETE: &str = "dictation-delete";

pub struct Here {
    /// Such as "this Mac".
    pub name: &'static str,
    pub retry: fn(&mut App),
    pub delete: fn(&mut App),
}

/// `None` unless there's something to say: that the model can't run here, whatever's chosen, since nothing else
/// helps, or what's under way, what failed, or that the model is kept. Until it's known whether it runs here, it says
/// what it would where it does.
pub fn status_box(model: &Model, here: &Here) -> Option<StatusBox> {
    if let Some(Err(why)) = model.runs_here() {
        return Some(cant_run(here, &why));
    }
    let on_disk_bytes = model.bytes_on_disk();
    let being_deleted = model.is_deleting();
    let delete = || Action { id: DELETE, label: "Delete the model", off: being_deleted, act: here.delete };
    let said = |icon, tone, lead: Option<&str>, detail: String| StatusBox {
        id: STATUS,
        icon,
        tone,
        lead: lead.map(|lead| lead.to_string().into()),
        detail: detail.into(),
        progress: None,
        action: None,
    };
    if being_deleted {
        let box_ = said(Lucide::LoaderCircle, Tone::Busy, Some("Deleting the model."), String::new());
        return Some(StatusBox { action: Some(delete()), ..box_ });
    }
    let name = here.name;
    Some(match model.readiness() {
        Readiness::Off if on_disk_bytes == 0 => return None,
        Readiness::Off => {
            let kept = format!(
                "The model is still on {name}, {} GB, for when dictation is on again.",
                gigabytes(on_disk_bytes)
            );
            StatusBox { action: Some(delete()), ..said(Lucide::HardDrive, Tone::Quiet, None, kept) }
        }
        Readiness::Downloading => {
            let total_bytes = model.files().size_bytes();
            // What's here, until the download says, as it does once a download that's stopping lets go of the folder.
            let done_bytes = model.progress().map_or(on_disk_bytes.min(total_bytes), |p| p.done_bytes);
            let detail = format!("{} of {} GB.", gigabytes(done_bytes), gigabytes(total_bytes));
            let box_ = said(Lucide::Download, Tone::Busy, Some("Downloading the model."), detail);
            #[expect(clippy::cast_precision_loss, reason = "a bar's width needs nothing like 2^24 steps")]
            let done = done_bytes as f32 / total_bytes.max(1) as f32;
            StatusBox { progress: Some(done), ..box_ }
        }
        Readiness::Preparing => {
            let detail = "The first time, this can take a few minutes.".to_string();
            said(Lucide::LoaderCircle, Tone::Busy, Some("Preparing the model."), detail)
        }
        Readiness::Ready => {
            let detail = format!("The model is on {name}, {} GB.", gigabytes(on_disk_bytes));
            StatusBox { action: Some(delete()), ..said(Lucide::CircleCheck, Tone::Done, Some("Ready."), detail) }
        }
        Readiness::Failed(failure) => {
            let retry = Action { id: RETRY, label: "Retry", off: false, act: here.retry };
            let detail = failure.why(name);
            StatusBox {
                action: Some(retry),
                ..said(Lucide::TriangleAlert, Tone::Problem, Some(failed(&failure)), detail)
            }
        }
        Readiness::DoesntRunHere(why) => cant_run(here, &why),
    })
}

fn cant_run(here: &Here, why: &DoesntRunHere) -> StatusBox {
    StatusBox {
        id: STATUS,
        icon: Lucide::TriangleAlert,
        tone: Tone::Problem,
        lead: Some(format!("Dictation can't run on {}.", here.name).into()),
        detail: why.to_string().into(),
        progress: None,
        action: None,
    }
}

fn failed(failure: &Failure) -> &'static str {
    match failure {
        Failure::Download(_) => "Couldn't download the model:",
        Failure::Start(_) => "Couldn't start dictation:",
        Failure::Prepare(_) => "Couldn't prepare the model:",
    }
}

pub fn model_size() -> String {
    format!("{} GB", gigabytes(model_asr_nemotron::MODEL.size_bytes()))
}

/// `bytes` in gigabytes, to a tenth.
pub fn gigabytes(bytes: u64) -> String {
    let tenths = (bytes + 50_000_000) / 100_000_000;
    format!("{}.{}", tenths / 10, tenths % 10)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Barrier};

    use dictation::{DoesntRunHere, EngineError, Model, RunsHere, Setup};

    use super::{Here, gigabytes, status_box};

    #[test]
    fn gigabytes_are_to_a_tenth() {
        assert_eq!(gigabytes(1_150_000_000), "1.2");
        assert_eq!(gigabytes(0), "0.0");
        assert_eq!(gigabytes(1_249_999_999), "1.2");
    }

    #[test]
    fn a_device_says_nothing_of_whether_it_runs_the_model_until_its_found_that_it_cant() {
        let model = |runs_here| {
            let (files, dir) = (model_asr_nemotron::MODEL, std::env::temp_dir().join("client-ui-status-unused"));
            let load: dictation::Load = Arc::new(|_| Err(EngineError("nothing loads".to_string())));
            Model::new(Setup { files, dir, from: String::new(), load, runs_here })
        };
        let here = Here { name: "this computer", retry: |_| {}, delete: |_| {} };
        // Waits for the end of the test, so it isn't found before.
        let end = Arc::new(Barrier::new(2));
        let ended = Arc::clone(&end);
        let finding = model(RunsHere::FoundOnAThread(Arc::new(move || {
            ended.wait();
            Ok(())
        })));

        let cant = model(RunsHere::Known(Err(DoesntRunHere::TooLittleMemory)));

        assert!(status_box(&finding, &here).is_none(), "nothing while it's being found");
        let said = status_box(&cant, &here).expect("that it can't run here");
        assert_eq!(said.lead.as_deref(), Some("Dictation can't run on this computer."));
        assert_eq!(said.detail, DoesntRunHere::TooLittleMemory.to_string());
        end.wait();
    }
}
