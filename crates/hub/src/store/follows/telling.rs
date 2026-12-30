//! A follow's news goes to its chat in the commit that changes the follow, so a hub that restarts finds both or
//! neither, and tells nothing twice.

use std::collections::BTreeMap;

use protocol::model::{ChatId, ClientMessageId, Follow, FollowEnded, FollowNews, Proposal, ToldBy, WorkspaceId};
use protocol::prompt::{Prompt, PromptFrom};
use rusqlite::{Transaction, params};

use super::super::scheduling::submit_on;
use super::super::starts::FilesLetGo;
use super::super::{StoreError, text_of};
use super::told::Told;
use crate::scheduling::{Submission, Timing};

/// What a commit changed beside the chat it was for, which the hub acts on once it's committed.
#[derive(Default)]
pub struct Judged {
    /// Each follow it changed, as it is now.
    pub changed: Vec<Follow>,
    /// Each chat it gave a prompt, whose own task doesn't know yet, with its workspace.
    pub chats: BTreeMap<ChatId, WorkspaceId>,
    pub files: FilesLetGo,
    pub proposals: Vec<Proposal>,
}

impl Judged {
    pub fn extend(&mut self, other: Judged) {
        let Judged { changed, chats, files, proposals } = other;
        self.changed.extend(changed);
        self.chats.extend(chats);
        self.files.extend(files);
        self.proposals.extend(proposals);
    }

    /// Sends `news` of `follow` to its chat, counted in what the follow has told, which is kept.
    ///
    /// A chat that's stopping, closed or being archived refuses it, which mustn't undo what the news is of. What the
    /// follow has told then stays as it was, so a follow that goes on tells the news again.
    pub(in crate::store) fn tell_on(
        &mut self,
        tx: &Transaction<'_>,
        follow: &Follow,
        told: &mut Told,
        news: Vec<FollowNews>,
        at_ms: i64,
    ) -> Result<(), StoreError> {
        // An agent that asked through a task hears of the end from the task.
        if follow.told_by != ToldBy::Prompt {
            return Ok(());
        }
        let chat = &follow.chat_id;
        let telling = !news.is_empty();
        for news in news {
            match submit_on(tx, chat, at_ms, &prompt(follow, told, news), None) {
                Ok(()) => {}
                Err(StoreError::Refused(_) | StoreError::NotFound { .. }) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
        let keep = "UPDATE follows SET told = ? WHERE id = ?";
        tx.prepare_cached(keep)?.execute(params![serde_json::to_string(told)?, follow.id.as_str()])?;
        if telling {
            self.chats.insert(chat.clone(), follow.workspace_id.clone());
        }
        Ok(())
    }

    pub(super) fn end_open_on(
        tx: &Transaction<'_>,
        open: Vec<(Follow, Told)>,
        ended: FollowEnded,
    ) -> Result<Self, StoreError> {
        let mut judged = Self::default();
        for follow in open {
            judged.end_on(tx, follow, ended, None)?;
        }
        Ok(judged)
    }

    /// A workspace start can supply details the follow's record doesn't keep.
    pub(in crate::store) fn end_on(
        &mut self,
        tx: &Transaction<'_>,
        (mut follow, mut told): (Follow, Told),
        ended: FollowEnded,
        news: Option<FollowNews>,
    ) -> Result<(), StoreError> {
        follow.ended = Some(ended);
        tx.prepare_cached("UPDATE follows SET ended_at_ms = ?, ended = ? WHERE id = ?")?.execute(params![
            ended.at_ms,
            text_of(&ended.how),
            follow.id.as_str()
        ])?;
        if let Some(news) = news.or_else(|| FollowNews::of_end(&follow)) {
            self.tell_on(tx, &follow, &mut told, vec![news], ended.at_ms)?;
        }
        self.changed.push(follow);
        Ok(())
    }
}

/// The prompt telling `news`, counted in what `follow` has told, which names it, so the same news sent twice is one
/// prompt. It says what happened, and which follow, and nothing more.
fn prompt(follow: &Follow, told: &mut Told, news: FollowNews) -> Submission {
    told.count += 1;
    let id = &follow.id;
    let text = match news.ends_it() {
        Some(true) if matches!(news, FollowNews::FinishedWithClosures { .. }) => {
            format!("Follow {id} ended. {}.", news.said())
        }
        Some(true) => format!("{}, which ended follow {id}.", news.said()),
        Some(false) | None => format!("{} (follow {id}).", news.said()),
    };
    Submission::new(
        ClientMessageId::from(format!("follow:{id}:{}", told.count)),
        Prompt::new(text),
        PromptFrom::Follow { follow: id.clone(), news },
        Timing::Now,
    )
}

#[cfg(test)]
mod tests {
    use protocol::model::{PromptDrop, PullRequestNumber, SetupStatus, WorkspaceId};

    use super::*;

    #[test]
    fn each_news_names_its_follow_and_counts_toward_the_next_ones_id() {
        let (follow, mut told) = (protocol::fixtures::pull_request_wait("f"), Told::default());
        let seven = PullRequestNumber::try_from(7).unwrap();
        let failed = FollowNews::ChecksFailed { pull_request: seven, checks: vec!["build".into(), "test".into()] };

        let first = prompt(&follow, &mut told, failed);
        let ended = prompt(&follow, &mut told, FollowNews::Closed { pull_request: seven });

        assert_eq!((first.id.as_str(), ended.id.as_str()), ("follow:f:1", "follow:f:2"));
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
            chat: "s-lisbon".into(),
            setup,
        };
        let dropped = |chat: Option<&str>, why| FollowNews::PromptDropped {
            chat_follow_id: None,
            workspace: workspace.clone(),
            chat: chat.map(ChatId::from),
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
        let unconfirmed = format!("Roundhouse couldn't confirm whether the agent of {chat_in} has your prompt");
        tells(dropped(Some("s-lisbon"), PromptDrop::Unconfirmed), &unconfirmed);
    }

    /// A setup with no exit code to say, and a reason a newer hub gave.
    #[test]
    fn an_end_of_a_starts_prompt_with_less_to_go_on_says_what_it_can() {
        let workspace = WorkspaceId::from("w-lisbon");
        let chat_in = "roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon";

        let stopped = FollowNews::PromptTaken {
            chat_follow_id: None,
            workspace: workspace.clone(),
            chat: "s-lisbon".into(),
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
            chat: None,
            why: PromptDrop::Removed,
        };
        let said = "Your prompt never reached a chat in roundhouse://workspace/w-lisbon, for a reason only a newer \
                    Roundhouse can name";
        tells(no_chat, said);
        let newer = FollowNews::PromptDropped {
            chat_follow_id: None,
            workspace,
            chat: Some("s-lisbon".into()),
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
            chat: "s-lisbon".into(),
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
