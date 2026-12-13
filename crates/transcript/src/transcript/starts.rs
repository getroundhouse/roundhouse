//! Only the record of the new workspace can identify the call. Without it, keep the ordinary tool line.

use std::collections::HashMap;

use client_core::records::Snapshot;
use client_ui::LiveChip;
use gpui_kit::Context;
use protocol::event::ContentBlock;
use protocol::model::{SessionId, ToolUseId};

use super::Transcript;

fn starts(records: &Snapshot, caller: &SessionId) -> HashMap<ToolUseId, LiveChip> {
    records
        .workspace_starts(caller)
        .into_iter()
        .flatten()
        .filter_map(|(call, id)| Some((call.clone(), LiveChip::of_workspace(records, id)?)))
        .collect()
}

impl Transcript {
    pub(super) fn set_starts(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        let now = starts(records, &self.session_id);
        let changed: Vec<_> = {
            let mut model = self.model.borrow_mut();
            if model.starts == now {
                return;
            }
            let before = std::mem::replace(&mut model.starts, now);
            let changed = |block: &ContentBlock| matches!(block, ContentBlock::Call { id, .. } if before.get(id) != model.starts.get(id));
            self.log
                .loaded()
                .filter(|event| crate::rows::blocks_of(&event.body).iter().any(changed))
                .map(|event| event.seq)
                .collect()
        };
        for seq in changed {
            self.remeasure(seq, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use client_core::records::HubRecords;
    use protocol::model::{Record, StartedBy};

    use super::starts;

    #[test]
    fn a_workspace_names_its_call_only_in_the_chat_that_made_it() {
        let mut held = HubRecords::default();
        for (id, caller, call) in [("one", "a", Some("call")), ("two", "b", Some("call")), ("three", "a", None)] {
            let mut workspace = protocol::fixtures::workspace(id);
            workspace.name = id.to_string();
            workspace.started_by = StartedBy::Session { session_id: caller.into(), call: call.map(Into::into) };
            held.apply_record(Record::Workspace(workspace));
        }
        let records = held.snapshot();
        let a = starts(&records, &"a".into());
        assert_eq!(a.len(), 1, "no match without a call ID");
        assert_eq!(a[&"call".into()].name().as_str(), "one");
        assert_eq!(starts(&records, &"b".into())[&"call".into()].name().as_str(), "two");
        assert!(starts(&records, &"other".into()).is_empty());
    }
}
