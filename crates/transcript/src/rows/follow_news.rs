//! What the hub told the agent of a follow is drawn as a line titled by what happened, naming the pull requests it's
//! about by their chips, rather than as something the person said. Each chip is the one a reference to its pull request
//! in a reply is, so it shows where the pull request stands now.

use client_core::follows::{NewsWords, words};
use client_core::session_log::PromptState;
use client_ui::references;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, Window};
use protocol::model::{FollowNews, Seq};

use super::Shared;
use super::line::{CallLine, call_line, hubs_prompt};
use crate::item_key::ItemKey;
use crate::texts::Of;

const NEVER_HEARD: &str = "The agent stopped before it read this, so it never heard it.";

/// Stopping following, by the person or as its time ran out, has the mark of a muted bell, and the rest the pull
/// request's.
pub fn icon(news: &FollowNews) -> IconName {
    match news {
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
        | FollowNews::Gone { .. }
        | FollowNews::PromptTaken { .. }
        | FollowNews::PromptDropped { .. }
        | FollowNews::SettingsRefused { .. }
        | FollowNews::ChatNotStarted { .. }
        | FollowNews::NotMade { .. }
        | FollowNews::CutOff { .. }
        | FollowNews::Unknown => IconName::GitPullRequest,
    }
}

/// What it says in a line, as the outline lists it: news this build doesn't know says what the hub told the agent.
pub(crate) fn said(news: &FollowNews, text: &str) -> String {
    words(news).map_or_else(|| text.trim().to_string(), |words| words.in_a_line())
}

/// Faint until the agent has it, in `state`, and saying so when it never got it. `seq` is its prompt's, and `text` what
/// the hub told the agent.
pub(super) fn line(
    seq: Seq,
    key: &ItemKey,
    (news, text): (&FollowNews, &str),
    state: PromptState,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let id = key.element("follow-news");
    let line = match words(news) {
        Some(words) => {
            let label = words.in_a_line();
            let NewsWords { title, pull_requests, checks, reason } = words;
            let line = pull_requests.into_iter().fold(call_line(id, icon(news), title), |line, number| {
                let name = key.element(&format!("#{}", number.get())).to_string();
                line.pull_request(references::pull_request(number, name, &shared.references, Of::Event(seq)))
            });
            line.when_some(checks, CallLine::summary).when_some(reason, CallLine::set_apart).accessibility_label(label)
        }
        None => call_line(id, icon(news), text.trim().to_string()),
    };
    let line = line.opens(false).placed_with(&shared.line_text);
    hubs_prompt(line, state, (key.element("follow-news-never-heard"), NEVER_HEARD), window, cx).into_any_element()
}
