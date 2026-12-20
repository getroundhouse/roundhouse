use protocol::model::SessionId;
use protocol::prompt::ComposerSelection;
use rusqlite::params;

use super::super::{Reading, Saved, Store, StoreError, lock};
use super::session_on;

/// A workspace start can supply initial settings after creating its chat. A pending or delivered
/// prompt never takes this path, and an explicit picker choice always wins.
pub(super) fn seed_composer(tx: &rusqlite::Transaction<'_>, id: &SessionId) -> Result<(), StoreError> {
    let choice = ComposerSelection {
        selection: super::execution::selection_on(tx, id)?,
        origin: protocol::prompt::SelectionOrigin::Unknown,
    };
    tx.execute(
        "UPDATE chats SET composer = ?1 WHERE id = ?2 AND json_extract(composer, '$.origin') = 'unknown'",
        params![serde_json::to_string(&choice)?, id.as_str()],
    )?;
    Ok(())
}

impl Store {
    pub(crate) fn set_composer(&self, id: &SessionId, choice: &ComposerSelection) -> Result<Reading, StoreError> {
        self.write_composer(id, choice, None)
    }

    /// Seed the origin only while the first chat still has its original selection.
    pub(crate) fn write_composer(
        &self,
        id: &SessionId,
        choice: &ComposerSelection,
        expected: Option<&ComposerSelection>,
    ) -> Result<Reading, StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        let changed = tx.execute(
            "UPDATE chats SET composer=?1 WHERE id=?2 AND closed_at_ms IS NULL AND composer IS NOT ?1
             AND (?3 IS NULL OR composer = ?3)",
            params![serde_json::to_string(choice)?, id.as_str(), expected.map(serde_json::to_string).transpose()?],
        )? > 0;
        let session = session_on(&tx, id)?;
        if !session.session.is_open() {
            return Err(StoreError::NotFound { kind: "open chat", id: id.to_string() });
        }
        self.commit_rpc(tx, || Saved::Session(id.clone()))?;
        Ok(Reading { session, changed })
    }
}

#[test]
fn an_unsent_choice_and_an_earlier_queue_entry_survive_reopening_independently() {
    use protocol::model::{AgentKind, QueueIntent, QueuedPrompt};
    use protocol::prompt::{ModelSelection, Prompt, PromptFrom, SelectionOrigin};

    let dir = tempfile::tempdir().unwrap();
    let store = crate::store::tests::store_with_session(dir.path());
    let id = "s".into();
    let current = store.get_session(&id).unwrap().session;
    let earlier = QueuedPrompt {
        intent: Some(QueueIntent::PERSON),
        client_msg_id: "q".into(),
        prompt: Prompt::new("first"),
        from: PromptFrom::Person,
        compaction: None,
    };
    store.queue_prompt(&id, &earlier).unwrap();
    let before = store.get_session(&id).unwrap().session;
    let pick = ComposerSelection {
        selection: ModelSelection { agent: AgentKind::Codex, ..ModelSelection::execution(&current) },
        origin: SelectionOrigin::Manual,
    };
    let saved = store.set_composer(&id, &pick).unwrap();
    assert!(saved.changed && saved.session.session.rev > before.rev);
    assert!(!store.set_composer(&id, &pick).unwrap().changed);
    drop(store);

    let reopened = Store::open(&dir.path().join("hub.db"), &dir.path().join("backups")).unwrap();
    let chat = reopened.get_session(&id).unwrap().session;
    assert_eq!(chat.composer.as_deref(), Some(&pick));
    assert_eq!(chat.rev, saved.session.session.rev);
    assert_eq!(chat.queued[0].prompt.selection.as_deref(), Some(&ModelSelection::execution(&current)));
    assert_eq!(ModelSelection::execution(&chat), ModelSelection::execution(&current));
}
