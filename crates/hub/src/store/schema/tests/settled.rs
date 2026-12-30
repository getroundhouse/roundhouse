use protocol::attachment::{Attachment, MediaType};
use protocol::capability::conversation::HistoryItem;
use protocol::client::reader::{Body, Delivery, Document, Unconfirmed};
use protocol::client::window::Window;
use protocol::event::EventBody;
use protocol::fixtures::events::{taken, text, user_prompt};
use protocol::model::{ChatId, Seq};

use super::super::before::{BEFORE_EXECUTION_ENDS, BEFORE_SETTLED_PROMPTS};
use super::earlier::{older_chat, record};
use crate::store::{Store, StoreError};

/// The oldest prompts were recorded with nothing to say when the agent took them.
#[test]
fn an_upgrade_marks_outstanding_prompts_unconfirmed_without_sending_them_again() -> Result<(), StoreError> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.db");
    let chat = ChatId::from("s");
    let file = Attachment { id: "f".into(), name: "build.log".into(), media_type: MediaType::Text, size_bytes: 3 };
    let mut last = user_prompt("sent just now");
    let EventBody::UserPrompt { prompt, .. } = &mut last else { unreachable!() };
    prompt.files.push(file.clone());
    let bodies = [
        user_prompt("the oldest"),
        text("a", "On it."),
        user_prompt("never answered"),
        user_prompt("said to be taken"),
        taken(Seq::new(4)),
        text("b", "Done."),
        last,
        text("c", "Still going."),
    ];
    {
        let mut db = older_chat(&path, BEFORE_SETTLED_PROMPTS, bodies.len())?;
        db.execute("UPDATE chats SET untaken='[7]' WHERE id='s'", [])?;
        db.execute(
            "INSERT INTO attachments (session_id,id,name,media_type,size_bytes,created_at_ms,by_client)
               VALUES ('s','f','build.log','text/plain',3,0,1)",
            [],
        )?;
        let tx = db.transaction()?;
        record(&tx, &bodies, None)?;
        // As the build before this one left them.
        tx.execute_batch("UPDATE transcript_items SET position=seq WHERE seq IN (1,3)")?;
        tx.commit()?;
    }

    let upgraded = Store::open(&path, &dir.path().join("backups"))?;

    let doc = Document { chat, child: None };
    let read = upgraded.subscription_batch(&doc, Window::LATEST, Seq::default(), None).unwrap();
    let said: Vec<_> = read.items.iter().map(|item| (item.order.id.seq.get(), item.delivery)).collect();
    let by = |seq| Delivery::Taken(Seq::new(seq));
    let other = Delivery::Unreported;
    assert_eq!(said, [(1, by(2)), (2, other), (3, by(4)), (4, by(5)), (6, other), (7, other), (8, other)]);
    assert_eq!(read.items[5].unconfirmed, Some(Unconfirmed { withdrawn: false }));
    assert!(upgraded.saved_schedule(&doc.chat)?.queue.is_empty());
    let history = upgraded.history_through(&doc.chat, None)?;
    assert_eq!(history.iter().filter(|item| matches!(item, HistoryItem::User { .. })).count(), 3);
    assert!(!history.iter().any(|item| matches!(item, HistoryItem::User { text } if text.contains("sent just now"))));
    let Body::UserPrompt { prompt, .. } = &read.items[5].body else { panic!() };
    assert_eq!(prompt.files, std::slice::from_ref(&file));
    assert!(!upgraded.let_go_of_attachment(&doc.chat, &file.id)?);
    assert_eq!(upgraded.attachment(&doc.chat, &file.id)?, Some(file));
    Ok(())
}

#[test]
fn a_hub_already_scheduling_prompts_repairs_only_missing_outcomes() -> Result<(), StoreError> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.db");
    let bodies = [
        user_prompt("old"),
        user_prompt("already marked"),
        EventBody::PromptUnconfirmed { prompt: Seq::new(2), withdrawn: false },
        user_prompt("in flight"),
    ];
    {
        let mut db = older_chat(&path, BEFORE_EXECUTION_ENDS, bodies.len())?;
        let tx = db.transaction()?;
        record(&tx, &bodies, None)?;
        tx.execute_batch(
            r#"INSERT INTO scheduled_prompts
            (session_id,id,position,prompt,source,origin,intent,disposition,logged)
            SELECT 's','p'||seq,seq,body,'{"from":"person"}','person','immediate',
                  CASE WHEN seq=4 THEN '{"state":"pending"}'
                  ELSE '{"state":"ended","how":{"failed":{"failed":"unconfirmed","cause":"lost"}}}' END,seq
            FROM events WHERE kind='user_prompt'"#,
        )?;
        tx.commit()?;
    }
    let store = Store::open(&path, &dir.path().join("backups"))?;
    let doc = Document { chat: "s".into(), child: None };
    let read = store.subscription_batch(&doc, Window::LATEST, Seq::default(), None).unwrap();
    let unknown = Some(Unconfirmed { withdrawn: false });
    assert_eq!(read.items.iter().map(|i| i.unconfirmed).collect::<Vec<_>>(), [unknown, unknown, None]);
    assert_eq!(read.items[2].delivery, Delivery::Waiting);
    assert_eq!(store.end_of_log(&doc.chat)?, Seq::new(5));
    assert!(store.history_through(&doc.chat, None)?.is_empty());
    Ok(())
}
