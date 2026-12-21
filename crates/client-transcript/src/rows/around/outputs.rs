//! Keep parsed MCP output while the item that draws it is in the window. Its result can be on another page.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use ::transcript::calls::Prepared;
use client_core::session_log::SessionLog;
use protocol::capability::calls::CallOutput;
use protocol::client::reader::ItemId;
use protocol::model::{Seq, Subagent, ToolUseId};

#[derive(Hash, PartialEq, Eq)]
enum Source {
    Recorded { shown: ItemId, result: ItemId },
    Lately { seq: Seq, call: ToolUseId },
}

#[derive(Default)]
pub(crate) struct Outputs {
    mcp: RefCell<HashMap<Source, Rc<Prepared<'static>>>>,
}

impl Outputs {
    pub(super) fn of<'a>(&self, shown: ItemId, source: ItemId, output: &'a CallOutput) -> Rc<Prepared<'a>> {
        if matches!(output, CallOutput::Mcp { .. }) {
            return self.cached(Source::Recorded { shown, result: source }, output);
        }
        Rc::new(Prepared::new(Cow::Borrowed(output)))
    }

    pub(super) fn lately(&self, seq: Seq, id: &ToolUseId, output: &CallOutput) -> Rc<Prepared<'static>> {
        if matches!(output, CallOutput::Mcp { .. }) {
            return self.cached(Source::Lately { seq, call: id.clone() }, output);
        }
        Rc::new(Prepared::owned(output))
    }

    fn cached(&self, key: Source, output: &CallOutput) -> Rc<Prepared<'static>> {
        self.mcp.borrow_mut().entry(key).or_insert_with(|| Rc::new(Prepared::owned(output))).clone()
    }

    /// Recorded events never change. A subagent's latest calls can change or leave its row as it works.
    pub(crate) fn changed(&self, seq: Seq, previous: &Subagent, next: &Subagent) {
        let Some(lately) = &previous.lately else { return };
        let mut kept = self.mcp.borrow_mut();
        for call in &lately.calls {
            let key = Source::Lately { seq, call: call.id.clone() };
            let Some(prepared) = kept.get(&key) else { continue };
            let current = next
                .lately
                .as_ref()
                .and_then(|recent| recent.calls.iter().find(|now| now.id == call.id))
                .and_then(|now| now.result.as_ref());
            if current.is_none_or(|result| &result.output != prepared.source.as_ref()) {
                kept.remove(&key);
            }
        }
    }

    pub(crate) fn let_go(&mut self, log: &SessionLog) {
        self.mcp.get_mut().retain(|source, _| match source {
            Source::Recorded { shown, .. } => log.item(*shown).is_some(),
            Source::Lately { seq, .. } => log.item_of(*seq).is_some(),
        });
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use protocol::capability::calls::output::McpContent;
    use protocol::capability::calls::{Call, CallOutput};
    use protocol::event::{ContentBlock, EventBody};
    use protocol::fixtures::{typed_call, typed_result};
    use protocol::model::{Lately, Seq, SubagentStatus};
    use serde_json::json;

    use super::{ItemId, Outputs};
    use crate::fixtures::{event, log, record};

    fn result(id: &str, stop: u32) -> ContentBlock {
        let content = vec![McpContent::Text { text: format!(r#"{{"stop":{stop}}}"#) }];
        let output = CallOutput::Mcp { content, structured: Some(json!({"stop": stop})), summary: None };
        typed_result(id, output, false)
    }

    fn output(block: &ContentBlock) -> &CallOutput {
        let ContentBlock::CallResult { output, .. } = block else { panic!("expected a result") };
        output
    }

    #[test]
    fn each_result_in_an_event_is_prepared_once_until_the_event_leaves_the_log() {
        let seq = Seq::new(1);
        let (a, b) = (result("a", 1), result("a", 2));
        let body = EventBody::AgentUser { subagent: None, blocks: vec![a.clone(), b.clone()] };
        let mut outputs = Outputs::default();
        let read = |outputs: &Outputs, member, block| {
            let id = ItemId { seq, member };
            outputs.of(id, id, output(block))
        };
        let first = read(&outputs, 0, &a);
        let second = read(&outputs, 1, &b);
        assert_ne!(first.text(), second.text());

        outputs.let_go(&log([event(seq, body)]));
        assert!(Rc::ptr_eq(&first, &read(&outputs, 0, &a)));
        assert!(Rc::ptr_eq(&second, &read(&outputs, 1, &b)));

        outputs.let_go(&log([]));
        assert_eq!(Rc::strong_count(&first), 1);
        assert_eq!(Rc::strong_count(&second), 1);
    }

    #[test]
    fn a_call_keeps_its_prepared_result_even_when_only_the_call_is_loaded() {
        let shown = ItemId { seq: Seq::FIRST, member: 0 };
        let source = ItemId { seq: Seq::new(300), member: 2 };
        let other = ItemId { member: 3, ..source };
        let (a, b) = (result("a", 1), result("a", 2));
        let mut outputs = Outputs::default();
        let first = outputs.of(shown, source, output(&a));

        outputs.let_go(&log([event(shown.seq, crate::fixtures::calls(&["a"]))]));
        assert!(Rc::ptr_eq(&first, &outputs.of(shown, source, output(&a))));
        assert_ne!(first.text(), outputs.of(shown, other, output(&b)).text());
    }

    #[test]
    fn a_subagent_can_replace_a_result_or_stop_showing_it_while_its_row_stays_loaded() {
        let seq = Seq::new(1);
        let outputs = Outputs::default();
        let (a, b) = (result("c", 1), result("c", 2));
        let mut previous = record("agent", SubagentStatus::Working);
        let mut lately = Lately::default();
        let call = Call::Mcp { server: "map".into(), tool: "stop".into(), input: json!({}) };
        lately.add(&[typed_call("c", call), a.clone()], false);
        previous.lately = Some(lately.clone());
        let first = outputs.lately(seq, &"c".into(), output(&a));

        let mut next = previous.clone();
        lately.add(std::slice::from_ref(&b), false);
        next.lately = Some(lately);
        outputs.changed(seq, &previous, &next);
        let second = outputs.lately(seq, &"c".into(), output(&b));
        assert_ne!(first.text(), second.text());
        assert_eq!(Rc::strong_count(&first), 1);

        outputs.changed(seq, &next, &record("agent", SubagentStatus::Finished));
        assert_eq!(Rc::strong_count(&second), 1);
    }
}
