//! A call's result can be read by several frames and by Find. Keep its MCP fields with the result's event,
//! independently of which row shows it or which view the person chose.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use client_core::calls::{McpOutput, Returned, typed};
use client_core::session_log::SessionLog;
use protocol::capability::calls::CallOutput;
use protocol::model::{Seq, Subagent, ToolUseId};

#[derive(Default)]
pub(crate) struct Outputs {
    mcp: RefCell<HashMap<(Seq, ToolUseId), Rc<Prepared>>>,
}

pub(super) struct Prepared {
    pub(super) source: CallOutput,
    text: Text,
}

enum Text {
    Plain(String),
    Mcp(McpOutput),
}

impl Outputs {
    pub(super) fn of(&self, seq: Seq, result: &Returned) -> Rc<Prepared> {
        let source = result.output;
        let CallOutput::Mcp { content, structured, .. } = source else {
            return Rc::new(Prepared { source: source.clone(), text: Text::Plain(typed::output(source)) });
        };
        let mut kept = self.mcp.borrow_mut();
        kept.entry((seq, result.id.clone()))
            .or_insert_with(|| {
                let text = Text::Mcp(McpOutput::new(content, structured.as_ref()));
                Rc::new(Prepared { source: source.clone(), text })
            })
            .clone()
    }

    /// Recorded events never change. A subagent's latest calls can change or leave its row as it works.
    pub(crate) fn changed(&self, seq: Seq, previous: &Subagent, next: &Subagent) {
        let Some(lately) = &previous.lately else { return };
        let mut kept = self.mcp.borrow_mut();
        for call in &lately.calls {
            let key = (seq, call.id.clone());
            let Some(prepared) = kept.get(&key) else { continue };
            let current = next
                .lately
                .as_ref()
                .and_then(|recent| recent.calls.iter().find(|now| now.id == call.id))
                .and_then(|now| now.result.as_ref());
            if current.is_none_or(|result| result.output != prepared.source) {
                kept.remove(&key);
            }
        }
    }

    pub(crate) fn let_go(&mut self, log: &SessionLog) {
        self.mcp.get_mut().retain(|(seq, _), _| log.row_of(*seq).is_some());
    }
}

impl Prepared {
    pub(super) fn text(&self) -> &str {
        match &self.text {
            Text::Plain(text) => text,
            Text::Mcp(output) => output.text(),
        }
    }

    pub(super) fn mcp(&self) -> Option<&McpOutput> {
        if let Text::Mcp(output) = &self.text { Some(output) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use client_core::calls::Returned;
    use protocol::capability::calls::output::McpContent;
    use protocol::capability::calls::{Call, CallOutput};
    use protocol::event::{ContentBlock, EventBody};
    use protocol::fixtures::{typed_call, typed_result};
    use protocol::model::{Lately, Seq, SubagentStatus};
    use serde_json::json;

    use super::Outputs;
    use crate::fixtures::{event, log, record};

    fn result(id: &str, stop: u32) -> ContentBlock {
        let content = vec![McpContent::Text { text: format!(r#"{{"stop":{stop}}}"#) }];
        let output = CallOutput::Mcp { content, structured: Some(json!({"stop": stop})), summary: None };
        typed_result(id, output, false)
    }

    #[test]
    fn each_result_in_an_event_is_prepared_once_until_the_event_leaves_the_log() {
        let seq = Seq::new(1);
        let (a, b) = (result("a", 1), result("b", 2));
        let body = EventBody::AgentUser { subagent: None, blocks: vec![a.clone(), b.clone()] };
        let mut outputs = Outputs::default();
        let first = outputs.of(seq, &Returned::of(&a).unwrap());
        let second = outputs.of(seq, &Returned::of(&b).unwrap());
        assert_ne!(first.text(), second.text());

        outputs.let_go(&log([event(seq, body)]));
        assert!(Rc::ptr_eq(&first, &outputs.of(seq, &Returned::of(&a).unwrap())));
        assert!(Rc::ptr_eq(&second, &outputs.of(seq, &Returned::of(&b).unwrap())));

        outputs.let_go(&log([]));
        assert_eq!(Rc::strong_count(&first), 1);
        assert_eq!(Rc::strong_count(&second), 1);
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
        let first = outputs.of(seq, &Returned::of(&a).unwrap());

        let mut next = previous.clone();
        lately.add(std::slice::from_ref(&b), false);
        next.lately = Some(lately);
        outputs.changed(seq, &previous, &next);
        let second = outputs.of(seq, &Returned::of(&b).unwrap());
        assert_ne!(first.text(), second.text());
        assert_eq!(Rc::strong_count(&first), 1);

        outputs.changed(seq, &next, &record("agent", SubagentStatus::Finished));
        assert_eq!(Rc::strong_count(&second), 1);
    }
}
