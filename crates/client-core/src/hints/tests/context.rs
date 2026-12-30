use hint_words::HintWord;
use protocol::capability::calls::Call;
use protocol::capability::calls::call::Read;
use protocol::event::{ContentBlock, EventBody};
use protocol::fixtures;
use protocol::model::{Place, Project, Records, Rev, Seq};

use crate::hints::Workspace;
use crate::records::{HubRecords, InWorkspace};
use crate::transcript_log::TranscriptLog;

pub(super) fn sample_workspace() -> InWorkspace {
    let mut records = HubRecords::default();
    let mut ws = fixtures::workspace("w1");
    ws.name = "entrecampos".to_string();
    ws.branch = "entrecampos/dictation-hints".into();
    ws.project_id = "r1".into();
    let repo = Project { name: "roundhouse".into(), rev: Rev::new(1), ..fixtures::project("r1") };
    records.apply_list(Records { projects: vec![repo], ..Records::default() });
    records.apply_workspaces(
        protocol::client::chat_lists::WorkspaceIndex {
            workspaces: vec![protocol::client::chat_lists::WorkspaceRow::from(&ws).into()],
        }
        .into(),
    );
    records.snapshot().in_workspace(&"w1".into()).unwrap()
}

pub(super) fn workspace(shown: &InWorkspace) -> Workspace<'_> {
    Workspace { shown, pull_request: None, changed: Vec::new() }
}

pub(super) fn sample_log() -> TranscriptLog {
    let mut log = TranscriptLog::new(Place::default());
    log.apply_event(fixtures::event(
        Seq::new(1),
        EventBody::Assistant {
            message_id: None,
            subagent: None,
            model: None,
            blocks: vec![ContentBlock::text(
                "Runs on Core ML and the Neural Engine via `cblas_sgemm`, unlike Whisper or `MAX_HINTS`.",
            )],
            first_index: None,
        },
    ));
    for seq in 2..45 {
        let read = Read { path: "crates/dictation/src/hints/words.rs".into(), lines: None, pages: None };
        let block = ContentBlock::Call { id: format!("t{seq}").into(), call: Call::Read(read) };
        log.apply_event(fixtures::event(
            Seq::new(seq),
            EventBody::Assistant {
                message_id: None,
                subagent: None,
                model: None,
                blocks: vec![block],
                first_index: None,
            },
        ));
    }
    log
}

pub(super) fn texts(words: Vec<HintWord>) -> Vec<String> {
    words.into_iter().map(|word| word.text).collect()
}
