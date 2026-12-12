//! A follow told through its chat's queue tells its news in the commit that changes it, so a hub that restarts finds
//! both or neither, and tells nothing twice.

use std::collections::BTreeSet;

use protocol::link::Link;
use protocol::model::{ClientMessageId, Follow, FollowNews, QueuedPrompt, Session, SessionId, ToldBy};
use protocol::prompt::{Prompt, PromptFrom};
use rusqlite::{Connection, params};

use super::super::StoreError;
use super::super::queue::push_on;
use super::super::reading::session_on;
use super::told::Told;

/// What judging follows did, for the hub to tell once it's committed.
#[derive(Default)]
pub struct Judged {
    /// Each follow it changed, as it is now.
    pub changed: Vec<Follow>,
    /// Each chat whose follows queued news, as the judging left it, for its agent to have at its next chance.
    pub chats: Vec<Session>,
}

/// The chats a judging queued news in, each read once its follows are written.
#[derive(Default)]
pub(super) struct Chats(BTreeSet<SessionId>);

impl Chats {
    pub(super) fn told(&mut self, follow: &Follow) {
        self.0.insert(follow.session_id.clone());
    }

    pub(super) fn read_on(self, conn: &Connection) -> Result<Vec<Session>, StoreError> {
        self.0.into_iter().map(|id| Ok(session_on(conn, &id)?.session)).collect()
    }
}

/// Queues `news` of `follow` in its chat, counting each in what it has told, and keeps what it has told, on `tx`, if
/// it's told through the queue. One told by its task tells it through its task, since an agent told both ways would
/// hear it twice. Returns whether it changed the queue.
pub(super) fn tell_on(
    tx: &Connection,
    follow: &Follow,
    told: &mut Told,
    news: Vec<FollowNews>,
) -> Result<bool, StoreError> {
    if follow.told_by != ToldBy::Queue {
        return Ok(false);
    }
    let prompts: Vec<QueuedPrompt> = news.into_iter().map(|news| prompt(follow, told, news)).collect();
    tx.execute("UPDATE follows SET told = ? WHERE id = ?", params![serde_json::to_string(told)?, follow.id.as_str()])?;
    let mut changed = false;
    for prompt in &prompts {
        changed |= push_on(tx, &follow.session_id, prompt)? == Some(true);
    }
    Ok(changed)
}

/// Tells what `follow`'s end says, on `tx`, as [`tell_on`] does.
pub(super) fn tell_end_on(tx: &Connection, follow: &Follow, told: &mut Told) -> Result<bool, StoreError> {
    let Some(news) = FollowNews::of_end(follow) else { return Ok(false) };
    tell_on(tx, follow, told, vec![news])
}

/// The prompt telling `news`, counted in what `follow` has told, which names it, so the same news queued twice is one
/// prompt. It says what happened, and which follow, and nothing more.
pub(crate) fn prompt(follow: &Follow, told: &mut Told, news: FollowNews) -> QueuedPrompt {
    told.count += 1;
    let client_msg_id = ClientMessageId::from(format!("follow:{}:{}", follow.id, told.count));
    let link = Link::Follow(follow.id.clone());
    let text = match news.ends_it() {
        Some(true) => format!("{}, which ended {link}.", news.said()),
        Some(false) | None => format!("{} ({link}).", news.said()),
    };
    let from = PromptFrom::Follow { follow: follow.id.clone(), news };
    QueuedPrompt { client_msg_id, prompt: Prompt::new(text), from, compaction: None }
}

#[cfg(test)]
mod tests {
    use protocol::model::PullRequestNumber;

    use super::*;

    #[test]
    fn each_news_names_its_follow_and_counts_toward_the_next_ones_id() {
        let (follow, mut told) = (protocol::fixtures::pull_request_wait("f"), Told::default());
        let seven = PullRequestNumber::try_from(7).unwrap();
        let failed = FollowNews::ChecksFailed { pull_request: seven, checks: vec!["build".into(), "test".into()] };

        let first = prompt(&follow, &mut told, failed);
        let ended = prompt(&follow, &mut told, FollowNews::Closed { pull_request: seven });

        assert_eq!((first.client_msg_id.as_str(), ended.client_msg_id.as_str()), ("follow:f:1", "follow:f:2"));
        assert_eq!(first.prompt.text, "#7's checks failed: build, test (roundhouse://follow/f).");
        assert_eq!(ended.prompt.text, "#7 was closed, which ended roundhouse://follow/f.");
        assert!(!first.from.is_person());
        assert_eq!(told.count, 2);
    }
}
