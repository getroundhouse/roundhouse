//! A follow told through its chat's queue tells its news in the commit that changes it, so a hub that restarts finds
//! both or neither, and tells nothing twice.

use std::collections::BTreeSet;

use protocol::model::{ClientMessageId, Follow, FollowNews, QueueIntent, QueuedPrompt, Session, SessionId, ToldBy};
use protocol::prompt::{Prompt, PromptFrom};
use rusqlite::{Connection, params};

use super::super::StoreError;
use super::super::queue::push_on;
use super::super::sessions::session_on;
use super::super::starts::FilesLetGo;
use super::told::Told;

/// What judging follows did, or ending one in another commit, as a start's ends, for the hub to tell, and the bytes for
/// it to remove, once it's committed.
#[derive(Default)]
pub struct Judged {
    /// Each follow it changed, as it is now.
    pub changed: Vec<Follow>,
    /// Each chat whose follows queued news, as the judging left it, for its agent to have at its next chance.
    pub chats: Vec<Session>,
    /// Each chat a start's end took the start's prompt out of the queue of, as it left it, for clients to be told.
    pub unqueued: Vec<Session>,
    /// What a start's end, or its prompt taken out of the queue, let go of, whether or not the start was followed.
    pub files: FilesLetGo,
}

impl Judged {
    /// Several follows can queue news in one chat during recovery. Announce its latest queue once.
    pub fn extend(&mut self, other: Judged) {
        let Judged { changed, chats, unqueued, files } = other;
        self.changed.extend(changed);
        for chat in chats {
            match self.chats.iter_mut().find(|told| told.id == chat.id) {
                Some(previous) if previous.rev < chat.rev => *previous = chat,
                Some(_) => {}
                None => self.chats.push(chat),
            }
        }
        self.unqueued.extend(unqueued);
        self.files.extend(files);
    }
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
pub(in crate::store) fn tell_on(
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
    let id = &follow.id;
    let text = match news.ends_it() {
        Some(true) => format!("{}, which ended follow {id}.", news.said()),
        Some(false) | None => format!("{} (follow {id}).", news.said()),
    };
    let from = PromptFrom::Follow { follow: follow.id.clone(), news };
    QueuedPrompt { intent: Some(QueueIntent::HUB), client_msg_id, prompt: Prompt::new(text), from, compaction: None }
}

#[cfg(test)]
mod tests {
    use protocol::model::{PromptDrop, PullRequestNumber, SetupStatus, WorkspaceId};

    use super::*;

    #[test]
    fn several_notices_for_one_chat_announce_its_newest_revision_once() {
        let update = |rev| {
            let chat = Session { rev: protocol::model::Rev::new(rev), ..protocol::fixtures::session("s") };
            Judged { chats: vec![chat], ..Judged::default() }
        };

        let mut combined = update(1);
        combined.extend(update(3));
        combined.extend(update(2));

        assert_eq!(combined.chats, update(3).chats);
    }

    #[test]
    fn each_news_names_its_follow_and_counts_toward_the_next_ones_id() {
        let (follow, mut told) = (protocol::fixtures::pull_request_wait("f"), Told::default());
        let seven = PullRequestNumber::try_from(7).unwrap();
        let failed = FollowNews::ChecksFailed { pull_request: seven, checks: vec!["build".into(), "test".into()] };

        let first = prompt(&follow, &mut told, failed);
        let ended = prompt(&follow, &mut told, FollowNews::Closed { pull_request: seven });

        assert_eq!((first.client_msg_id.as_str(), ended.client_msg_id.as_str()), ("follow:f:1", "follow:f:2"));
        assert_eq!(first.prompt.text, "#7's checks failed: build, test (follow f).");
        assert_eq!(ended.prompt.text, "#7 was closed, which ended follow f.");
        assert!(!first.from.is_person());
        assert_eq!(told.count, 2);
    }

    /// The prompt telling an end of the start `f-1` says `said`.
    fn tells(news: FollowNews, said: &str) {
        let follow = protocol::fixtures::start_follow("f-1", "w-lisbon");
        let told = prompt(&follow, &mut Told::default(), news).prompt.text;
        assert_eq!(told, format!("{said}, which ended follow f-1."));
    }

    #[test]
    fn each_end_of_a_starts_prompt_says_where_it_got_to_and_which_follow_it_ended() {
        let workspace = WorkspaceId::from("w-lisbon");
        let taken = |setup| FollowNews::PromptTaken {
            chat_follow_id: None,
            workspace: workspace.clone(),
            session: "s-lisbon".into(),
            setup,
        };
        let dropped = |session: Option<&str>, why| FollowNews::PromptDropped {
            chat_follow_id: None,
            workspace: workspace.clone(),
            session: session.map(SessionId::from),
            why,
        };
        let chat_in = "roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon";

        tells(taken(SetupStatus::Succeeded), &format!("{chat_in} has your prompt"));
        let failed = format!(
            "{chat_in} has your prompt, though its setup failed (exit 1), so its agent may find things missing"
        );
        tells(taken(SetupStatus::Failed { code: Some(1) }), &failed);
        let archived = "The person archived roundhouse://workspace/w-lisbon before roundhouse://chat/s-lisbon had \
                        your prompt";
        tells(dropped(Some("s-lisbon"), PromptDrop::Archived), archived);
        let archived_unmade = "The person archived roundhouse://workspace/w-lisbon before its chat had your prompt";
        tells(dropped(None, PromptDrop::Archived), archived_unmade);
        let closed = format!("The person closed {chat_in} before its agent had your prompt");
        tells(dropped(Some("s-lisbon"), PromptDrop::ChatClosed), &closed);
        let removed = format!("The person took your prompt out of the queue of {chat_in}");
        tells(dropped(Some("s-lisbon"), PromptDrop::Removed), &removed);
        let not_taken = format!("The agent of {chat_in} couldn't take your prompt");
        tells(dropped(Some("s-lisbon"), PromptDrop::NotTaken), &not_taken);
    }

    /// A setup with no exit code to say, and a reason a newer hub gave.
    #[test]
    fn an_end_of_a_starts_prompt_with_less_to_go_on_says_what_it_can() {
        let workspace = WorkspaceId::from("w-lisbon");
        let chat_in = "roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon";

        let stopped = FollowNews::PromptTaken {
            chat_follow_id: None,
            workspace: workspace.clone(),
            session: "s-lisbon".into(),
            setup: SetupStatus::Failed { code: None },
        };
        let said = format!(
            "{chat_in} has your prompt, though its setup was stopped before it finished, so its agent may find things \
             missing"
        );
        tells(stopped, &said);
        let no_chat = FollowNews::PromptDropped {
            chat_follow_id: None,
            workspace: workspace.clone(),
            session: None,
            why: PromptDrop::Removed,
        };
        let said = "Your prompt never reached a chat in roundhouse://workspace/w-lisbon, for a reason only a newer \
                    Roundhouse can name";
        tells(no_chat, said);
        let newer = FollowNews::PromptDropped {
            chat_follow_id: None,
            workspace,
            session: Some("s-lisbon".into()),
            why: PromptDrop::Unknown,
        };
        let said =
            format!("Your prompt never reached the agent of {chat_in}, for a reason only a newer Roundhouse can name");
        tells(newer, &said);
    }

    #[test]
    fn each_end_of_a_starts_workspace_says_what_happened_and_which_follow_it_ended() {
        let (workspace, lisbon) = (WorkspaceId::from("w-lisbon"), "lisbon".to_string());

        let why = "the store couldn't be written".to_string();
        let not_started = "Roundhouse made roundhouse://workspace/w-lisbon but couldn't start its chat (the store \
                           couldn't be written)";
        tells(FollowNews::ChatNotStarted { chat_follow_id: None, workspace: workspace.clone(), why }, not_started);
        let why = "codex doesn't offer gpt-5.5 in this project".to_string();
        let refused = FollowNews::SettingsRefused {
            chat_follow_id: None,
            workspace: workspace.clone(),
            session: "s-lisbon".into(),
            why,
        };
        let said = "Roundhouse started roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon but couldn't give \
                    it what you asked for (codex doesn't offer gpt-5.5 in this project), so it didn't send your prompt";
        tells(refused, said);
        let why = "couldn't find origin/nope".to_string();
        let not_made = FollowNews::NotMade { workspace: workspace.clone(), name: lisbon.clone(), why };
        tells(not_made, "Roundhouse couldn't make roundhouse://workspace/w-lisbon: couldn't find origin/nope");
        let cut_off = FollowNews::CutOff { workspace: workspace.clone(), name: lisbon };
        tells(cut_off, "Roundhouse restarted while making roundhouse://workspace/w-lisbon, so it's gone");
        let stopped = FollowNews::StoppedByPerson { pull_requests: Vec::new(), workspace: Some(workspace) };
        tells(stopped, "The person stopped following the start of roundhouse://workspace/w-lisbon");
    }
}
