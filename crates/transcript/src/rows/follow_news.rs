//! News from the hub uses the same live chips as the call and the follow.

use client_core::follows::{Detail, Subject};
use client_ui::references;
use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, App, IntoElement, Window};
use protocol::model::{FollowNews, Seq};

use super::Shared;
use super::around::Around;
use super::line::{call_line, hubs_prompt};
use crate::item_key::ItemKey;
use crate::texts::Of;

const NEVER_HEARD: &str = "The agent stopped before it read this, so it never heard it.";

pub fn icon(news: &FollowNews) -> IconName {
    match news {
        FollowNews::Chat { event, .. } if event.ends_it() == Some(true) => IconName::BellOff,
        FollowNews::StoppedByPerson { .. } | FollowNews::TimedOut { .. } => IconName::BellOff,
        FollowNews::ChecksFailed { .. }
        | FollowNews::Conflicts { .. }
        | FollowNews::ChangesRequested { .. }
        | FollowNews::LeftQueue { .. }
        | FollowNews::Draft { .. }
        | FollowNews::NeedsRebase { .. }
        | FollowNews::StackChanged { .. }
        | FollowNews::Unavailable { .. }
        | FollowNews::Reached { .. }
        | FollowNews::Closed { .. }
        | FollowNews::Gone { .. } => IconName::GitPullRequest,
        FollowNews::Chat { .. }
        | FollowNews::PromptTaken { .. }
        | FollowNews::PromptDropped { session: Some(_), .. }
        | FollowNews::SettingsRefused { .. } => IconName::MessagesSquare,
        FollowNews::PromptDropped { session: None, .. }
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
                if matches!(news, FollowNews::Chat { .. }) && chip.destination().is_some() {
                    line = line.action(shared.open_button(chip, key.element("open-news-chat")));
                }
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
    hubs_prompt(line, around.prompt, (key.element("follow-news-never-heard"), NEVER_HEARD), window, cx)
        .into_any_element()
}
