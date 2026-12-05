use protocol::capability::calls::call::{MessageSubagent, StopSubagent, WaitForSubagents};
use protocol::model::SubagentId;

use super::first_line;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToSubagents<'a> {
    Message {
        subagent: &'a SubagentId,
        message: &'a str,
    },
    /// Empty `subagents` waits for any of the agent's.
    Wait {
        subagents: &'a [SubagentId],
    },
    Stop {
        subagent: &'a SubagentId,
    },
}

impl<'a> From<&'a MessageSubagent> for ToSubagents<'a> {
    fn from(to: &'a MessageSubagent) -> Self {
        Self::Message { subagent: &to.subagent, message: &to.message }
    }
}

impl<'a> From<&'a WaitForSubagents> for ToSubagents<'a> {
    fn from(wait: &'a WaitForSubagents) -> Self {
        Self::Wait { subagents: &wait.subagents }
    }
}

impl<'a> From<&'a StopSubagent> for ToSubagents<'a> {
    fn from(stop: &'a StopSubagent) -> Self {
        Self::Stop { subagent: &stop.subagent }
    }
}

impl<'a> ToSubagents<'a> {
    /// The call's title, for where a client can't say which subagents.
    pub fn title(&self) -> &'static str {
        match self {
            Self::Message { .. } => "Message a subagent",
            Self::Wait { subagents: [] } => "Wait for any subagent",
            Self::Wait { subagents: [_] } => "Wait for a subagent",
            Self::Wait { .. } => "Wait for subagents",
            Self::Stop { .. } => "Stop a subagent",
        }
    }

    /// The call's verb, for a line that goes on to say which subagents.
    pub fn verb(&self) -> &'static str {
        match self {
            Self::Message { .. } => "Message",
            Self::Wait { .. } => "Wait for",
            Self::Stop { .. } => "Stop",
        }
    }

    pub fn subagents(&self) -> &'a [SubagentId] {
        match self {
            Self::Message { subagent, .. } | Self::Stop { subagent } => std::slice::from_ref(subagent),
            Self::Wait { subagents } => subagents,
        }
    }

    /// `None` for a wait for any subagent.
    pub fn summary(&self) -> Option<String> {
        if let Self::Message { message, .. } = self {
            return Some(first_line(message).to_string());
        }
        let named: Vec<&str> = self.subagents().iter().map(SubagentId::as_str).collect();
        (!named.is_empty()).then(|| named.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::ToSubagents;
    use crate::calls::{Recorded, ToolCall, typed};
    use protocol::capability::calls::Call;
    use protocol::capability::calls::call::{MessageSubagent, StopSubagent, WaitForSubagents};

    #[spec_link::spec(
        "chats/subagents.md",
        "when-the-agent-messages-a-subagent-waits-for-one-or-stops-one-the-chat-names-that-subagent"
    )]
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
        let said = |call: &Call| -> (&str, Option<String>) {
            let ToolCall::ToSubagents(to) = ToolCall::read(Recorded::Typed(call)) else {
                panic!("read as another kind")
            };
            assert_eq!(typed::title(call), to.title(), "named the same as a typed call");
            (to.title(), Recorded::Typed(call).summary())
        };

        assert_eq!(said(&message), ("Message a subagent", Some("Look at depot.rs too.".into())));
        assert_eq!(said(&wait(&["thread-1"])), ("Wait for a subagent", Some("thread-1".into())));
        assert_eq!(said(&wait(&["thread-1", "thread-2"])), ("Wait for subagents", Some("thread-1, thread-2".into())));
        assert_eq!(said(&wait(&[])), ("Wait for any subagent", None));
        assert_eq!(said(&stop), ("Stop a subagent", Some("thread-1".into())));
        let Call::MessageSubagent(to) = &message else { unreachable!() };
        let to = ToSubagents::from(to);
        assert_eq!((to.verb(), to.subagents()), ("Message", &["thread-1".into()][..]));
    }
}
