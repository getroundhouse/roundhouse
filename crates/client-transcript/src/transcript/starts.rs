//! A message names its chat in the call itself. The caller's related records name the destination of each start.

use client_core::records::Snapshot;
use client_ui::{Destination, LiveChip};
use gpui_kit::Context;
use protocol::event::ContentBlock;
use protocol::model::{Seq, ToolUseId};

use super::Transcript;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Directed {
    pub(crate) chip: LiveChip,
    pub(crate) kind: DirectedKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DirectedKind {
    StartedWorkspace,
    Start(String),
    Action(client_core::calls::Action),
}

impl super::Model {
    pub(crate) fn started(&self, seq: Seq, call: &ToolUseId) -> Option<Directed> {
        let chip = self.live_chip(seq, self.starts.get(call)?)?;
        let kind = match chip.destination() {
            Some(Destination::Chat(_, id)) => {
                let kind = self.records.chat_reference(id)?.agent;
                DirectedKind::Start(
                    self.records.agents().of(kind).map_or_else(|| kind.as_str().to_string(), |a| a.name.clone()),
                )
            }
            _ => DirectedKind::StartedWorkspace,
        };
        Some(Directed { chip, kind })
    }
}

impl Transcript {
    pub(super) fn set_starts(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        let now = records.starts(&self.chat_id);
        let changed = {
            let mut model = self.model.borrow_mut();
            if model.starts == now {
                return;
            }
            let before = std::mem::replace(&mut model.starts, now);
            let changed = |block: &ContentBlock| matches!(block, ContentBlock::Call { id, .. } if before.get(id) != model.starts.get(id));
            self.log.rows_with(|item| item.block().is_some_and(changed))
        };
        self.redraw_rows(changed, cx);
    }
}
