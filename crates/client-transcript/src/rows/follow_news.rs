//! News from the hub uses the same live chips as the call and the follow.

use client_core::follows::{Detail, Subject};
use client_ui::references;
use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, App, IntoElement, Window};
use protocol::model::{ChatNews, FollowNews, Seq, StoppedBy};

use super::Shared;
use super::around::Around;
use super::line::{Incoming, call_line, hubs_prompt, incoming};
use crate::item_key::ItemKey;
use crate::texts::Of;

const NEVER_HEARD: &str = "This never reached the agent.";

fn icon(news: &FollowNews) -> IconName {
    match news {
        FollowNews::Chat { event, .. } if event.ends_it() == Some(true) => IconName::BellOff,
        FollowNews::StoppedByPerson { .. } | FollowNews::TimedOut { .. } => IconName::BellOff,
        FollowNews::CheckFailure { .. }
        | FollowNews::ChecksFailed { .. }
        | FollowNews::Conflicts { .. }
        | FollowNews::ChangesRequested { .. }
        | FollowNews::LeftQueue { .. }
        | FollowNews::Draft { .. }
        | FollowNews::NeedsRebase { .. }
        | FollowNews::StackChanged { .. }
        | FollowNews::Unavailable { .. }
        | FollowNews::Reached { .. }
        | FollowNews::PullRequestClosed { .. }
        | FollowNews::Reopened { .. }
        | FollowNews::FinishedWithClosures { .. }
        | FollowNews::Closed { .. }
        | FollowNews::Gone { .. } => IconName::GitPullRequest,
        FollowNews::Chat { .. }
        | FollowNews::PromptTaken { .. }
        | FollowNews::PromptDropped { chat: Some(_), .. }
        | FollowNews::SettingsRefused { .. } => IconName::MessagesSquare,
        FollowNews::PromptDropped { chat: None, .. }
        | FollowNews::ChatNotStarted { .. }
        | FollowNews::NotMade { .. }
        | FollowNews::CutOff { .. } => IconName::AppWindow,
        FollowNews::Unknown => IconName::Bell,
    }
}

/// Faint until the agent has it, as its prompt says, and saying so when it never got it. `seq` is its prompt's, and
/// `text` what the hub told the agent.
pub(super) fn line(
    seq: Seq,
    key: &ItemKey,
    (news, text): (&FollowNews, &str),
    around: &Around,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let id = key.element("follow-news");
    let never_heard = (key.element("follow-news-never-heard"), NEVER_HEARD);
    if let (FollowNews::Chat { event, .. }, Some((words, _)), Some(chat)) = (news, &around.news, &around.prompt_chip) {
        let chat = shared.chip(chat, key.element("news-subject"));
        let by = around.stopped_by.as_ref().map(|chip| shared.sender(chip, key.element("news-stopped-by")));
        let line = chat_news(event, chat, by, words.detail.as_ref()).identified(id);
        return hubs_prompt(line, &around.prompt, never_heard, window, cx).into_any_element();
    }
    let line = match &around.news {
        Some((words, label)) => {
            let mut line = call_line(id, icon(news), words.title).accessibility_label(label.clone());
            if let Subject::PullRequests(numbers) = &words.subject {
                for number in numbers {
                    let name = key.element(&format!("#{}", number.get())).to_string();
                    line =
                        line.pull_request(references::pull_request(*number, name, &shared.references, Of::Event(seq)));
                }
            } else if let Some(chip) = &around.prompt_chip {
                line = line.chip(shared.chip(chip, key.element("news-subject")));
            }
            match &words.detail {
                Some(Detail::Summary(words)) => line.summary(words.clone()),
                Some(Detail::Reason(reason)) => line.set_apart(reason.clone()),
                None => line,
            }
        }
        None => call_line(id, icon(news), text.trim().to_string()),
    };
    let line = line.opens(false).placed_with(&shared.line_text);
    hubs_prompt(line, &around.prompt, never_heard, window, cx).into_any_element()
}

/// The chat that stopped a turn and the one whose turn ended can be different.
fn chat_news(event: &ChatNews, chat: look::Chip, by: Option<look::Chip>, detail: Option<&Detail>) -> Incoming {
    let summary = match detail {
        Some(Detail::Summary(text)) => Some(text.as_str()),
        Some(Detail::Reason(_)) | None => None,
    };
    let (words, detail) = match event {
        ChatNews::TurnEnded { .. } => ("finished its turn", summary),
        ChatNews::TurnStopped { stopped_by, .. } => {
            let words = match stopped_by {
                StoppedBy::Person => "You stopped",
                StoppedBy::Chat { .. } if by.is_some() => "stopped",
                StoppedBy::Chat { .. } => "Another chat stopped",
                StoppedBy::Unknown => return incoming(Some(chat), "stopped", None, None),
            };
            return incoming(by, words, Some(chat), None);
        }
        ChatNews::Failed { .. } => ("failed", summary),
        ChatNews::Asked { .. } => ("asked", summary),
        ChatNews::Proposed { .. } => ("proposed", summary),
        ChatNews::PlanWaiting { .. } | ChatNews::PermissionRequested { .. } => ("is waiting for you", summary),
        ChatNews::ChatClosed => ("closed", Some("Stopped following")),
        ChatNews::WorkspaceArchived => ("can no longer be followed", Some("Workspace archived")),
        ChatNews::StoppedByPerson => return incoming(None, "You stopped following", Some(chat), None),
        ChatNews::Unknown => unreachable!("unknown news keeps the hub's text"),
    };
    incoming(Some(chat), words, None, detail)
}
