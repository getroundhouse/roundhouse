use protocol::model::MessageId;
use protocol::tail::{BlockKind, DeltaChange, StreamDelta};

use super::running::Shared;
use super::subagents::Scope;
use crate::AgentOutput;

#[derive(PartialEq, Eq)]
pub(super) enum Kind {
    FinalAnswer,
    Text,
    Thinking,
}

pub(super) async fn write(shared: &Shared, scope: &Scope, message_id: MessageId, kind: Kind, delta: Option<&str>) {
    let change = match (&kind, delta) {
        (Kind::Thinking, Some(text)) => {
            DeltaChange::Thinking { form: Some(crate::codex::claims::THINKING), index: 0, text: text.into() }
        }
        (Kind::Text | Kind::FinalAnswer, Some(text)) => DeltaChange::Text { index: 0, text: text.into() },
        (_, None) => {
            let block = if kind == Kind::Thinking { BlockKind::Thinking } else { BlockKind::Text };
            DeltaChange::BlockStart { index: 0, kind: block, tool_name: None }
        }
    };
    {
        let mut state = shared.state.lock();
        if scope.parent.is_none() {
            state.retries = 0;
        }
        let writing = &mut state.work(scope.parent.as_ref()).writing;
        // Only the start names the phase. The deltas that follow must keep it.
        if !writing.iter().any(|(id, _)| id == &message_id) {
            writing.push((message_id.clone(), kind));
        }
    }
    emit(shared, scope, message_id, change).await;
}

/// Codex can abandon a response on a steer or retry without completing its items. Only their live text goes away.
pub(super) async fn discard(shared: &Shared, scope: &Scope) {
    let writing = std::mem::take(&mut shared.state.lock().work(scope.parent.as_ref()).writing);
    for (id, _) in writing {
        emit(shared, scope, id, DeltaChange::MessageStop).await;
    }
}

async fn emit(shared: &Shared, scope: &Scope, message_id: MessageId, change: DeltaChange) {
    let delta = StreamDelta { run: None, message_id, subagent: scope.parent.clone(), change };
    shared.run.emit(AgentOutput::Delta(delta)).await;
}
