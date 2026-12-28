use std::sync::Arc;

use ::transcript::calls::shown_by_another_item;
use lately::Lately;
use protocol::client::reader::{Invocation, Item};
use protocol::event::ContentBlock;
use protocol::model::{Seq, Subagent as Record, SubagentStatus, ToolUseId};

use super::super::{BlockAround, Reply};
use super::lately;
use crate::transcript::Model;

pub(in crate::rows) struct Subagent<'a> {
    pub(in crate::rows) call: ToolUseId,
    pub(in crate::rows) invocation: Option<&'a Invocation>,
    pub(in crate::rows) calls: usize,
    /// Its work is in the subagent tab, drawn from its record, for an agent that records its subagents' work.
    /// Antigravity's adapter can't, since its CLI doesn't send it, so its subagents have none kept apart.
    pub(in crate::rows) apart: bool,
    pub(in crate::rows) record: Option<Arc<Record>>,
    /// What it's done lately, while it works and its call is open, oldest first.
    pub(in crate::rows) lately: Vec<(ContentBlock, BlockAround<'static>)>,
}

impl<'a> Subagent<'a> {
    pub(in super::super) fn read(m: &Model, seq: Seq, id: &ToolUseId, open: bool, item: Option<&'a Item>) -> Self {
        // An agent that doesn't record its subagents' work has nothing of it to draw.
        let invocation = item.and_then(|item| item.invocations.last());
        if invocation.is_none() && (item.is_some() || !m.records_subagents()) {
            return Self {
                call: id.clone(),
                calls: 0,
                invocation: None,
                apart: false,
                record: None,
                lately: Vec::new(),
            };
        }
        let record = match invocation {
            Some(link) => m.subagents.get(&link.child),
            None => m.subagents.started_by(id),
        }
        .cloned();
        let calls = record.as_ref().map_or(0, |record| usize::try_from(record.calls).unwrap_or(usize::MAX));
        m.subagent_rows.borrow_mut().insert(id.clone(), seq);
        let working = record.as_ref().filter(|record| record.status == SubagentStatus::Working);
        let lately = working.filter(|_| open).map_or_default(|record| lately::lately(record));
        let lately = lately
            .into_iter()
            .filter(
                |lately| !matches!(&lately.block, ContentBlock::Call { call, .. } if shown_by_another_item(call, None)),
            )
            .map(|Lately { block, key, result }| {
                // What came back is in the subagent's events, which the chat doesn't hold, so it comes from the record.
                let mut around = BlockAround::read(m, seq, &block, key, None);
                if let Some(result) = &result {
                    around.reply = Reply::of(result, m, seq, &around.key);
                }
                (block, around)
            })
            .collect();
        Self { call: id.clone(), calls, invocation, apart: true, record, lately }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use protocol::capability::{Capabilities, Claimed};
    use protocol::model::{RunCapabilities, RunId, Seq, SubagentId, SubagentStatus, ToolUseId};

    use super::{Record, Subagent};
    use crate::fixtures::record;
    use crate::transcript::Model;

    /// The hub names a subagent as its agent does, which needn't be its call, so its call's row finds its record by the
    /// call the record keeps.
    #[test]
    fn a_call_s_row_finds_the_record_of_the_subagent_it_started_whatever_its_agent_named_it() {
        let mut m = Model::default();
        let started = Record { id: "thread-1".into(), calls: 3, ..record("agent", SubagentStatus::Working) };
        m.subagents.insert(Arc::new(started));

        let row = Subagent::read(&m, Seq::new(1), &"agent".into(), false, None);

        assert_eq!(row.record.as_deref().map(|record| record.id.clone()), Some("thread-1".into()));
        assert_eq!(row.calls, 3);
        assert_eq!(m.subagent_rows.borrow().get(&ToolUseId::from("agent")), Some(&Seq::new(1)));
        assert_eq!(m.subagents.subagent_started_by(&"agent".into()), SubagentId::from("thread-1"), "its tab's");
        let unrecorded = m.subagents.subagent_started_by(&"other".into());
        assert_eq!(unrecorded, SubagentId::from("other"), "one with no record is named by its call");
    }

    #[test]
    fn a_call_s_row_keeps_no_work_apart_for_an_agent_that_doesn_t_record_its_subagents() {
        let mut m = Model::default();
        let read = |m: &Model| Subagent::read(m, Seq::new(1), &"agent".into(), false, None).apart;
        assert!(read(&m), "until its claims are known");

        let mut claims = Capabilities::default();
        m.claims = Some(RunCapabilities::new(RunId::new(1), claims.clone()));
        assert!(!read(&m), "without subagents");
        claims.background.subagents = Some(Claimed {});
        m.claims = Some(RunCapabilities::new(RunId::new(1), claims));
        assert!(read(&m), "with them");
    }
}
