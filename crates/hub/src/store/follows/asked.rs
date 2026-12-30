//! Reuse the chat's open follow of the same pull requests so the agent hears each event once.

use protocol::model::{AskKey, Follow, FollowOf, FollowUntil, PullRequestFollow, ToldBy};
use rusqlite::{Connection, params};

use super::super::{Saved, Store, StoreError, lock, text_of};
use super::follow_rows::{follow_by_key, insert_on, kept_watch, open_follows_on};
use super::kinds::kind_columns;
use super::told::Told;

/// What asking to follow did.
pub enum FollowAsked {
    /// The follow an earlier ask with the same key started or changed, whether or not it has ended since.
    Again(Follow),
    Started(Follow),
    /// The chat's open follow of the same pull requests, which took the ask's `until` and deadline. `earlier` is the
    /// `until` it had.
    Changed {
        follow: Follow,
        earlier: FollowUntil,
    },
}

impl Store {
    /// Starts `follow`, as `start` judges it, or changes the chat's open follow of the same pull requests to it, which
    /// `start` judges knowing what that one has told. `key` then finds it, in place of the key of the ask that started
    /// or last changed it. A follow started or changed is returned as judged, with what it read.
    pub fn follow_asked(
        &self,
        follow: &Follow,
        key: &AskKey,
        start: impl FnOnce(&mut Follow, &mut Told),
    ) -> Result<FollowAsked, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        if let Some(found) = follow_by_key(&tx, &follow.chat_id, key)? {
            return Ok(FollowAsked::Again(found));
        }
        let asked = if let Some((open, told)) = open_of_the_same(&tx, follow)?
            && let FollowOf::PullRequests(PullRequestFollow { until: earlier, .. }) = open.of
        {
            FollowAsked::Changed { follow: change_on(&tx, open, told, follow, key, start)?, earlier }
        } else {
            let (mut started, mut told) = (follow.clone(), Told::default());
            start(&mut started, &mut told);
            insert_on(&tx, &started, &told, Some(key))?;
            FollowAsked::Started(started)
        };
        self.commit_rpc(tx, || {
            Saved::Follow(match &asked {
                FollowAsked::Again(f) | FollowAsked::Started(f) | FollowAsked::Changed { follow: f, .. } => {
                    f.id.clone()
                }
            })
        })?;
        self.background_changed(&follow.chat_id);
        self.chat_list_changed(&follow.chat_id, &follow.workspace_id);
        Ok(asked)
    }
}

fn open_of_the_same(tx: &Connection, follow: &Follow) -> Result<Option<(Follow, Told)>, StoreError> {
    let FollowOf::PullRequests(PullRequestFollow { watch: Some(asked), .. }) = &follow.of else { return Ok(None) };
    let which = "session_id = ? AND told_by = ?";
    let open = open_follows_on(tx, which, params![follow.chat_id.as_str(), text_of(&ToldBy::Prompt)])?;
    let same = |open: &Follow| {
        let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }) = &open.of else { return false };
        watch.requested == asked.requested
    };
    Ok(open.into_iter().find(|(open, _)| same(open)))
}

/// Gives `open` the `until` and watch `follow` has, judged by `start`, and `key`, on `tx`.
fn change_on(
    tx: &Connection,
    open: Follow,
    mut told: Told,
    follow: &Follow,
    key: &AskKey,
    start: impl FnOnce(&mut Follow, &mut Told),
) -> Result<Follow, StoreError> {
    let mut changed = open;
    if let (FollowOf::PullRequests(open), FollowOf::PullRequests(asked)) = (&mut changed.of, &follow.of) {
        (open.until, open.watch) = (asked.until, asked.watch.clone());
    }
    start(&mut changed, &mut told);
    tx.execute(
        "UPDATE follows SET until = ?, watch = ?, told = ?, ask_key = ?, ended_at_ms = ?, ended = ? WHERE id = ?",
        params![
            text_of(&kind_columns(&changed).until),
            kept_watch(&changed).as_ref().map(serde_json::to_string).transpose()?,
            serde_json::to_string(&told)?,
            key.as_str(),
            changed.ended.map(|ended| ended.at_ms),
            changed.ended.map(|ended| text_of(&ended.how)),
            changed.id.as_str(),
        ],
    )?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::{pull_request_wait, pull_requests_of, pull_requests_of_mut};
    use protocol::model::{FollowEnd, FollowEnded};

    use super::*;
    use crate::store::columns::OneValue;
    use crate::store::tests::store_with_chat;

    fn asked(id: &str, until: FollowUntil) -> Follow {
        let mut follow = Follow { told_by: ToldBy::Prompt, ..pull_request_wait(id) };
        pull_requests_of_mut(&mut follow).until = until;
        follow
    }

    /// The chat's record shows the change. A follow told by its task, as an older worker's is, goes on as it is.
    #[test]
    fn asking_for_the_same_pull_requests_changes_the_open_follow_and_keeps_what_it_told() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_chat(dir.path());
        let read = || store.chat(&"s".into()).unwrap();
        store.start_follow(&pull_request_wait("t")).unwrap();
        let told_once = |_: &mut Follow, told: &mut Told| told.count += 1;
        store.follow_asked(&asked("a", FollowUntil::RequiredChecks), &"a".into(), told_once).unwrap();
        let before = read().rev;

        let changed = store.follow_asked(&asked("b", FollowUntil::Merged), &"b".into(), told_once).unwrap();

        let FollowAsked::Changed { follow, earlier } = changed else { panic!("the open follow changed") };
        assert_eq!(
            (follow.id.as_str(), pull_requests_of(&follow).until, earlier),
            ("a", FollowUntil::Merged, FollowUntil::RequiredChecks)
        );
        let chat = read();
        assert!(chat.rev > before, "the chat's revision moved");
        let follows = store.open_follows(&chat.id).unwrap();
        let shown: Vec<_> = follows.iter().map(|follow| (follow.id.as_str(), pull_requests_of(follow).until)).collect();
        assert_eq!(shown, [("a", FollowUntil::Merged), ("t", FollowUntil::RequiredChecks)]);
        let conn = rusqlite::Connection::open(dir.path().join("hub.db")).unwrap();
        let told: String = conn.query_row("SELECT told FROM follows WHERE id = 'a'", [], OneValue::read).unwrap();
        assert_eq!(serde_json::from_str::<Told>(&told).unwrap().count, 2, "what it told, and what judging it told");
        let found = |key: &str| store.follow_of_key(&"s".into(), &key.into()).unwrap().map(|follow| follow.id);
        assert_eq!((found("b"), found("a")), (Some("a".into()), None), "found by the key that changed it");
    }
    #[test]
    fn an_ask_sent_again_finds_the_follow_it_started_even_after_it_ended_and_starts_no_other() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_chat(dir.path());
        let ask = |id| store.follow_asked(&asked(id, FollowUntil::Merged), &"key".into(), |_, _| {}).unwrap();
        ask("a");
        let ended = FollowEnded { at_ms: 2, how: FollowEnd::Cancelled };
        store.end_follow(&"s".into(), &"a".into(), ended).unwrap();

        let again = ask("b");

        let FollowAsked::Again(found) = again else { panic!("the first ask's") };
        assert_eq!((found.id.as_str(), found.ended), ("a", Some(ended)));
        assert_eq!(store.remote_follows().unwrap(), []);
    }
}
