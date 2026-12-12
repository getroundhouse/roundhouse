use client_ui::references::References;
use gpui_kit::WeakEntity;
use protocol::model::WorkspaceId;

use crate::texts::Of;
use crate::transcript::{Transcript, TranscriptEvent};

/// Each of whose rows is measured again when what's known of one it draws changes.
pub(crate) fn of_transcript(workspace: WorkspaceId, transcript: WeakEntity<Transcript>) -> References<Of> {
    let (changed, go_to, in_sight) = (transcript.clone(), transcript.clone(), transcript);
    References::new(
        workspace,
        move |drawers, cx| {
            let _ = changed.update(cx, |transcript, cx| {
                for of in drawers {
                    match of {
                        Of::Event(seq) => transcript.remeasure(seq, cx),
                        Of::Head | Of::Tail | Of::Foot | Of::Document(_) => transcript.redrawn(of, cx),
                    }
                }
                cx.notify();
            });
        },
        move |workspace, cx| {
            let _ = go_to.update(cx, |_, cx| cx.emit(TranscriptEvent::GoToWorkspace { workspace }));
        },
        move |of, cx| in_sight.upgrade().is_some_and(|transcript| transcript.read(cx).in_sight(*of)),
    )
}
