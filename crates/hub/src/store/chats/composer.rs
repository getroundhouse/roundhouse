use protocol::model::{ChatId, Rev};
use protocol::prompt::ComposerSelection;
use rusqlite::params;

use super::super::{Fact, Saved, Store, StoreError, lock};
use super::chat::chat_on;

/// A workspace start can supply initial settings after creating its chat. A pending or delivered
/// prompt never takes this path, and an explicit picker choice always wins.
pub(in crate::store) fn seed_composer(tx: &rusqlite::Transaction<'_>, id: &ChatId) -> Result<(), StoreError> {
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
    /// Seed the origin only while the first chat still has its original selection.
    pub(crate) fn write_composer(
        &self,
        id: &ChatId,
        choice: &ComposerSelection,
        expected: Option<&ComposerSelection>,
    ) -> Result<Rev, StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        // A workspace start seeds its captured level. A picker edit depends on the level still matching.
        if expected.is_none()
            && let protocol::prompt::SelectionOrigin::Level(level) = choice.origin
            && super::super::model_preferences::preferences(&tx)?.matching(&choice.selection) != Some(level)
        {
            return Err(StoreError::LevelChanged);
        }
        let changed = tx.execute(
            "UPDATE chats SET composer=?1 WHERE id=?2 AND closed_at_ms IS NULL AND composer IS NOT ?1
             AND (?3 IS NULL OR composer = ?3)",
            params![serde_json::to_string(choice)?, id.as_str(), expected.map(serde_json::to_string).transpose()?],
        )? > 0;
        let chat = chat_on(&tx, id)?;
        if chat.closed_at_ms.is_some() {
            return Err(StoreError::NotFound { kind: "open chat", id: id.to_string() });
        }
        self.commit_rpc(tx, || Saved::Chat(id.clone()))?;
        if changed || expected.is_none() {
            self.chat_changed(id, &chat.workspace_id, &[Fact::Settings]);
        }
        Ok(chat.rev)
    }

    /// The revision that answers a settings change once it's saved. A draft saved since can have moved it past what the
    /// controls show, so they read again.
    pub(crate) fn settings_revision(&self, id: &ChatId) -> Result<Rev, StoreError> {
        let chat = self.chat(id)?;
        self.chat_changed(id, &chat.workspace_id, &[Fact::Settings]);
        Ok(chat.rev)
    }
}

#[cfg(test)]
impl Store {
    pub(crate) fn composer(&self, id: &ChatId) -> ComposerSelection {
        lock(&self.reader)
            .query_row("SELECT composer FROM chats WHERE id = ?", [id.as_str()], |row| {
                super::super::required_json_at(row, super::super::OneValue)
            })
            .unwrap()
    }
}

#[test]
fn an_unsent_choice_and_an_earlier_queue_entry_survive_reopening_independently() {
    use protocol::model::{AgentKind, ChatId};
    use protocol::prompt::{ModelSelection, Prompt, PromptFrom, SelectionOrigin};

    use crate::scheduling::{Submission, Timing};
    use crate::store::Schedule;

    let dir = tempfile::tempdir().unwrap();
    let store = crate::store::tests::store_with_chat(dir.path());
    let id = ChatId::from("s");
    let current = store.chat_selection(&id).unwrap();
    let earlier = Submission::new("q".into(), Prompt::new("first"), PromptFrom::Person, Timing::Later);
    store.submit_prompt(&mut Schedule::new(id.clone()), &earlier).unwrap();
    // A draft saved before the reply to a settings change moves the revision the reply names.
    store.set_draft(&id, &protocol::model::DraftToKeep::new("a"), None).unwrap();
    let woken = store.watches("s");
    let before = store.chat(&id).unwrap();
    assert_eq!(store.settings_revision(&id).unwrap(), before.rev);
    assert_eq!(woken(), ["controls"]);
    let pick = ComposerSelection {
        selection: ModelSelection { agent: AgentKind::Codex, ..current.clone() },
        origin: SelectionOrigin::Manual,
    };
    let woken = store.watches("s");
    let revision = store.write_composer(&id, &pick, None).unwrap();
    assert!(revision > before.rev);
    assert_eq!(woken(), ["controls"]);
    let woken = store.watches("s");
    assert_eq!(store.write_composer(&id, &pick, None).unwrap(), revision);
    assert_eq!(woken(), ["controls"], "its reply names a revision");
    let woken = store.watches("s");
    let gone =
        ComposerSelection { origin: SelectionOrigin::Level(protocol::model_scale::ScaleLevelId(99)), ..pick.clone() };
    store.write_composer(&id, &gone, None).unwrap_err();
    assert!(woken().is_empty());
    drop(store);

    let reopened = Store::open(&dir.path().join("hub.db"), &dir.path().join("backups")).unwrap();
    assert_eq!(reopened.composer(&id), pick);
    assert_eq!(reopened.chat(&id).unwrap().rev, revision);
    assert_eq!(reopened.queued(&id).unwrap()[0].prompt.selection.as_deref(), Some(&current));
    assert_eq!(reopened.chat_selection(&id).unwrap(), current);
}
