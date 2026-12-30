use std::collections::HashMap;

use super::Law;
use crate::capability::calls::Call;
use crate::event::{ChatEvent, ContentBlock, EventBody};
use crate::model::{AgentConversationId, RunId, SubagentId, ToolUseId};

#[derive(Default)]
pub(super) struct Links<'a> {
    conversations: HashMap<RunId, &'a AgentConversationId>,
    calls: HashMap<&'a ToolUseId, Origin<'a>>,
    launches: HashMap<&'a SubagentId, &'a ToolUseId>,
}

struct Origin<'a> {
    call: &'a Call,
    conversation: Option<&'a AgentConversationId>,
    parent: Option<&'a SubagentId>,
    unique: bool,
    answered: bool,
    child: Option<&'a SubagentId>,
}

impl<'a> Links<'a> {
    pub(super) fn read(&mut self, event: &'a ChatEvent, broken: &mut Vec<Law>) {
        let body = &event.body;
        if let (Some(run), EventBody::AgentInit { agent_conversation_id: Some(id), .. }) = (event.run, body) {
            self.conversations.insert(run, id);
        }
        let conversation = event.run.and_then(|run| self.conversations.get(&run).copied());
        if let EventBody::SubagentStarted { call, subagent, .. } = body
            && !subagent.as_ref().is_some_and(|child| self.start(call, child, conversation))
        {
            broken.push(Law::SubagentLaunch);
        }
        let (EventBody::Assistant { blocks, subagent, .. } | EventBody::AgentUser { blocks, subagent }) = body else {
            return;
        };
        let parent = subagent.as_ref();
        for block in blocks {
            if let ContentBlock::Call { id, call } = block {
                if let Some(previous) = self.calls.get_mut(id) {
                    previous.unique = false;
                    broken.push(Law::UniqueCall);
                } else if id.as_str().is_empty() {
                    broken.push(Law::UniqueCall);
                } else {
                    self.calls
                        .insert(id, Origin { call, conversation, parent, unique: true, answered: false, child: None });
                }
            }
            if let ContentBlock::CallResult { tool_use_id, .. } = block {
                if let Some(origin) = self.calls.get_mut(tool_use_id)
                    && origin.matches(conversation)
                    && origin.parent == parent
                    && !origin.answered
                {
                    origin.answered = true;
                } else {
                    broken.push(Law::ResultFollowsCall);
                }
            }
        }
    }

    fn start(&mut self, id: &'a ToolUseId, child: &'a SubagentId, conversation: Option<&AgentConversationId>) -> bool {
        let Some(origin) = self.calls.get_mut(id) else { return false };
        if !origin.matches(conversation) || child.as_str().is_empty() || origin.parent == Some(child) {
            return false;
        }
        if let Some(launch) = self.launches.get(child) {
            if *launch == id {
                return true;
            }
            // A start can name an operation whose arguments the adapter doesn't translate.
            return matches!(origin.call, Call::Other { .. })
                || matches!(origin.call, Call::MessageSubagent(message) if message.subagent == *child)
                || matches!(origin.call, Call::Subagent(start) if start.resumes.as_ref() == Some(child));
        }
        if origin.child.is_some() || !matches!(origin.call, Call::Subagent(start) if start.resumes.is_none()) {
            return false;
        }
        origin.child = Some(child);
        self.launches.insert(child, id);
        true
    }
}

impl Origin<'_> {
    fn matches(&self, conversation: Option<&AgentConversationId>) -> bool {
        self.unique && self.conversation.zip(conversation).is_none_or(|(first, later)| first == later)
    }
}
