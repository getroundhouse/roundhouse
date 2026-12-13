use client_ui::references::References;
use gpui_kit::WeakEntity;
use protocol::model::WorkspaceId;

use crate::texts::Of;
use crate::transcript::{Transcript, TranscriptEvent};

pub(crate) fn of_transcript(workspace: WorkspaceId, transcript: WeakEntity<Transcript>) -> References<Of> {
    let (go_to, in_sight) = (transcript.clone(), transcript.clone());
    References::new(
        workspace,
        Transcript::remeasure_waiting(transcript),
        move |workspace, cx| {
            let _ =
                go_to.update(cx, |_, cx| cx.emit(TranscriptEvent::GoTo(client_ui::Destination::Workspace(workspace))));
        },
        move |of, cx| in_sight.upgrade().is_some_and(|transcript| transcript.read(cx).in_sight(*of)),
    )
}
