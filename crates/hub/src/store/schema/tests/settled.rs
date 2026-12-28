use protocol::client::reader::{Delivery, Document};
use protocol::client::window::Window;
use protocol::event::EventBody;
use protocol::fixtures::events::{taken, text, user_prompt};
use protocol::model::{Seq, SessionId};
use rusqlite::params;

use super::super::before::BEFORE_SETTLED_PROMPTS;
use super::earlier::older_chat;
use crate::store::events::backfill::rebuild;
use crate::store::{Store, StoreError};

/// The oldest prompts were recorded with nothing to say when the agent took them.
#[test]
fn an_upgrade_leaves_only_the_prompts_the_chats_record_lists_waiting() -> Result<(), StoreError> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.db");
    let chat = SessionId::from("s");
    let bodies: [EventBody; 8] = [
        user_prompt("the oldest"),
        text("a", "On it."),
        user_prompt("never answered"),
        user_prompt("said to be taken"),
        taken(Seq::new(4)),
        text("b", "Done."),
        user_prompt("sent just now"),
        text("c", "Still going."),
    ];
    {
        let mut db = older_chat(&path, BEFORE_SETTLED_PROMPTS, bodies.len())?;
        db.execute("UPDATE chats SET untaken='[7]' WHERE id='s'", [])?;
        let tx = db.transaction()?;
        for (seq, body) in (1..).zip(&bodies) {
            tx.execute(
                "INSERT INTO events(session_id,seq,place,kind,body,ts_ms) VALUES ('s',?1,?1,?2,?3,?1)",
                params![seq, body.kind(), serde_json::to_string(body)?],
            )?;
        }
        rebuild(&tx, &chat)?;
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
    assert_eq!(
        said,
        [(1, by(2)), (2, other), (3, by(4)), (4, by(5)), (6, other), (8, other), (7, Delivery::Waiting)],
        "each where it was sent, but the one still waiting"
    );
    Ok(())
}
