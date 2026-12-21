//! A message names its chat in the call itself. A start needs the new workspace or chat's record.

use std::collections::HashMap;

use client_core::records::Snapshot;
use client_ui::{Destination, LiveChip};
use gpui_kit::Context;
use protocol::event::ContentBlock;
use protocol::model::{SessionId, ToolUseId};

use super::Transcript;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Directed {
    pub(crate) chip: LiveChip,
    pub(crate) kind: DirectedKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DirectedKind {
    StartedWorkspace,
    StartedChat(String),
    Action(client_core::calls::Action),
}

fn starts(records: &Snapshot, caller: &SessionId) -> HashMap<ToolUseId, Directed> {
    records
        .starts(caller)
        .into_iter()
        .flatten()
        .filter_map(|(call, subject)| {
            let chip = LiveChip::of_subject(records, subject)?;
            let kind = match chip.destination() {
                Some(Destination::Chat(_, id)) => {
                    let kind = records.session(id)?.agent;
                    DirectedKind::StartedChat(
                        records.agents().of(kind).map_or_else(|| kind.as_str().to_string(), |a| a.name.clone()),
                    )
                }
                _ => DirectedKind::StartedWorkspace,
            };
            Some((call.clone(), Directed { chip, kind }))
        })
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
                .items()
                .iter()
                .filter(|item| item.block().is_some_and(changed))
                .map(|item| item.order.id.seq)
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
        let mut first = protocol::fixtures::session("first");
        first.workspace_id = "one".into();
        first.started_by = StartedBy::Session { session_id: "a".into(), call: Some("call".into()) };
        held.apply_record(Record::Session(first));
        let mut other = protocol::fixtures::session("other");
        other.started_by = StartedBy::Session { session_id: "a".into(), call: None };
        held.apply_record(Record::Session(other));
        let records = held.snapshot();
        let a = starts(&records, &"a".into());
        assert_eq!(a.len(), 1, "no match without a call ID");
        assert_eq!(a[&"call".into()].chip.name().as_str(), "one");
        assert_eq!(starts(&records, &"b".into())[&"call".into()].chip.name().as_str(), "two");
        assert!(starts(&records, &"other".into()).is_empty());
    }
}
