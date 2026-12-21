use protocol::capability::calls::Call;
use protocol::capability::calls::call::WaitForSubagents;
use protocol::model::SubagentId;

/// An empty list waits for any subagent.
pub fn targets(call: &Call) -> Option<&[SubagentId]> {
    if let Call::MessageSubagent(to) = call {
        Some(std::slice::from_ref(&to.subagent))
    } else if let Call::WaitForSubagents(wait) = call {
        Some(&wait.subagents)
    } else if let Call::StopSubagent(stop) = call {
        Some(std::slice::from_ref(&stop.subagent))
    } else {
        None
    }
}

pub(super) fn waiting_for(wait: &WaitForSubagents) -> Option<String> {
    let named: Vec<_> = wait.subagents.iter().map(SubagentId::as_str).collect();
    (!named.is_empty()).then(|| named.join(", "))
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::Call;
    use protocol::capability::calls::call::{MessageSubagent, StopSubagent, WaitForSubagents};

    use crate::calls::typed;

    #[test]
    fn a_call_to_subagents_at_work_says_what_it_does_and_to_which() {
        let message = Call::MessageSubagent(MessageSubagent {
            subagent: "thread-1".into(),
            message: "\nLook at depot.rs too.\nIt has another check.".into(),
        });
        let wait = |subagents: &[&str]| {
            Call::WaitForSubagents(WaitForSubagents {
                subagents: subagents.iter().map(|&id| id.into()).collect(),
                timeout_ms: None,
            })
        };
        let stop = Call::StopSubagent(StopSubagent { subagent: "thread-1".into() });
        let said = |call: &Call| (typed::title(call), typed::summary(call));
        assert_eq!(said(&message), ("Message a subagent".to_owned(), Some("Look at depot.rs too.".into())));
        assert_eq!(said(&wait(&["thread-1"])), ("Wait for a subagent".to_owned(), Some("thread-1".into())));
        assert_eq!(
            said(&wait(&["thread-1", "thread-2"])),
            ("Wait for subagents".to_owned(), Some("thread-1, thread-2".into()))
        );
        assert_eq!(said(&wait(&[])), ("Wait for any subagent".to_owned(), None));
        assert_eq!(said(&stop), ("Stop a subagent".to_owned(), Some("thread-1".into())));
        assert_eq!(super::targets(&message), Some(&["thread-1".into()][..]));
        assert_eq!(super::targets(&stop), super::targets(&message));
        assert_eq!(super::targets(&wait(&[])), Some(&[][..]));
    }
}
