use protocol::model::MessageId;
use protocol::tail::{DeltaChange, StreamDelta};

use super::running::Shared;
use super::subagents::Scope;
use crate::AgentOutput;

pub(super) async fn write(shared: &Shared, scope: &Scope, message_id: MessageId, change: DeltaChange) {
    {
        let mut state = shared.state.lock();
        if scope.parent.is_none() {
            state.retries = 0;
        }
        let writing = &mut state.work(scope.parent.as_ref()).writing;
        if !writing.contains(&message_id) {
            writing.push(message_id.clone());
        }
    }
    emit(shared, scope, message_id, change).await;
}

/// Codex can abandon a response on a steer or retry without completing its items. Only their live text goes away.
pub(super) async fn discard(shared: &Shared, scope: &Scope) {
    let writing = std::mem::take(&mut shared.state.lock().work(scope.parent.as_ref()).writing);
    for id in writing {
        emit(shared, scope, id, DeltaChange::MessageStop).await;
    }
}

async fn emit(shared: &Shared, scope: &Scope, message_id: MessageId, change: DeltaChange) {
    let delta = StreamDelta { run: None, message_id, subagent: scope.parent.clone(), change };
    shared.run.emit(AgentOutput::Delta(delta)).await;
}
