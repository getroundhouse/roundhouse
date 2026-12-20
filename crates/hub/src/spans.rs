//! Each span starts afresh, rather than in the one it's made in, since a session or a worker's link a request brings
//! about outlasts the request. They're at `error`, since one below the level a log has isn't there for its lines.

use protocol::model::{InstanceId, SessionId, WorkspaceId};
use tracing::{Span, error_span};

use crate::session::LiveSession;

/// Its call's ID, which another connection's can have too, with the connection.
pub(crate) fn request(connection: u64, call: u64) -> Span {
    error_span!(parent: None, "request", connection, call)
}

pub(crate) fn stream_request(connection: u64, stream: u64) -> Span {
    error_span!(parent: None, "request", connection, stream)
}

pub(crate) fn session(workspace_id: &WorkspaceId, session_id: &SessionId) -> Span {
    error_span!(parent: None, "session", %workspace_id, %session_id)
}

impl LiveSession {
    pub(crate) fn span(&self) -> Span {
        session(&self.workspace_id, &self.id)
    }
}

pub(crate) fn workspace(workspace_id: &WorkspaceId) -> Span {
    error_span!(parent: None, "workspace", %workspace_id)
}

pub(crate) fn worker(workspace_id: &WorkspaceId, instance_id: &InstanceId) -> Span {
    error_span!(parent: None, "worker", %workspace_id, %instance_id)
}

/// One that builds a base image, on an instance no workspace has.
pub(crate) fn project_worker(instance_id: &InstanceId) -> Span {
    error_span!(parent: None, "project_worker", %instance_id)
}

pub(crate) fn base_image_worker(instance_id: &InstanceId) -> Span {
    error_span!(parent: None, "base_image_worker", %instance_id)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use telemetry_sdk::testing::Logs;
    use tracing::warn;

    #[test]
    fn a_span_made_in_another_has_nothing_of_it() {
        let logs = Logs::capture();

        super::request(3, 7).in_scope(|| {
            warn!(name: "a.request", "In the request");
            super::session(&"w".into(), &"s".into()).in_scope(|| warn!(name: "a.session", "In the session"));
        });

        let contexts: Vec<_> = logs.events().into_iter().map(|event| event["context"].clone()).collect();
        assert_eq!(
            contexts,
            [json!({ "connection": 3, "call": 7 }), json!({ "workspace_id": "w", "session_id": "s" })]
        );
    }
}
