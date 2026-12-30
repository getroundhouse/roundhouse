pub fn chat_row(id: &str) -> crate::client::chat_lists::ChatRow {
    use crate::client::chat_lists::{ChatRow, Work};
    ChatRow {
        id: id.into(),
        title: None,
        title_source: crate::model::TitleSource::FirstLine,
        created_at_ms: 0,
        closed_at_ms: None,
        last_active_at_ms: 0,
        reply_seq: crate::model::Seq::default(),
        read_seq: crate::model::Seq::default(),
        agent: crate::model::AgentKind::Codex,
        work: Work::Idle,
        waiting: false,
        drafted: false,
        expiration: None,
        run: None,
        active: false,
        open_questions: 0,
    }
}

pub fn workspace_row(id: &str) -> crate::client::chat_lists::WorkspaceRow {
    crate::client::chat_lists::WorkspaceRow::from(&super::workspace(id))
}

pub fn chat_reference(id: &str) -> crate::client::chat_references::ChatReference {
    let row = chat_row(id);
    crate::client::chat_references::ChatReference {
        id: row.id,
        workspace_id: "w".into(),
        title: row.title,
        work: row.work,
        agent: row.agent,
    }
}
