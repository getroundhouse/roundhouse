//! What the hub told the agent of a follow is drawn as a line titled by what happened, naming the pull requests it's
//! about by their chips, rather than as something the person said. Each chip shows where its pull request stands now,
//! as a reference to it in a reply does.

use client_core::follows::{NewsWords, words};
use client_core::session_log::PromptState;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, RenderOnce, Window};
use look::LineText;
use protocol::model::{FollowNews, PullRequestNumber, Seq};

use super::Shared;
use super::line::{CallLine, call_line, hubs_prompt};
use crate::item_key::ItemKey;
use crate::references::{References, kind_and_state};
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
        | FollowNews::Unknown => IconName::GitPullRequest,
    }
}

/// What it says in a line, as the outline lists it: news this build doesn't know says what the hub told the agent.
pub(crate) fn said(news: &FollowNews, text: &str) -> String {
    words(news).map_or_else(|| text.trim().to_string(), |words| words.in_a_line())
}

/// Faint until the agent has it, in `state`, and saying so when it never got it. `seq` is its prompt's.
pub(super) fn line(
    seq: Seq,
    key: &ItemKey,
    news: &FollowNews,
    text: &str,
    state: PromptState,
    shared: &Shared,
) -> AnyElement {
    let (references, line_text) = (shared.references.clone(), shared.line_text.clone());
    let (key, news, text) = (key.clone(), news.clone(), text.to_string());
    NewsLine { drawn_by: Of::Event(seq), key, news, text, state, references, line_text }.into_any_element()
}

/// Drawn as it's laid out, when it can ask after its chips' pull requests, as a paragraph asks after a reference.
#[derive(IntoElement)]
struct NewsLine {
    drawn_by: Of,
    key: ItemKey,
    news: FollowNews,
    text: String,
    state: PromptState,
    references: References<Of>,
    line_text: LineText,
}

impl RenderOnce for NewsLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { drawn_by, key, news, text, state, references, line_text } = self;
        let id = key.element("follow-news");
        let line = match words(&news) {
            Some(words) => {
                let label = words.in_a_line();
                let NewsWords { title, pull_requests, checks, ended } = words;
                let line = call_line(id, icon(&news), title);
                let line = pull_requests
                    .into_iter()
                    .fold(line, |line, number| line.chip(chip(number, &references, drawn_by, cx)));
                line.when_some(checks, CallLine::summary)
                    .when_some(ended, CallLine::set_apart)
                    .accessibility_label(label)
            }
            None => call_line(id, icon(&news), text.trim().to_string()),
        };
        let line = line.opens(false).placed_with(&line_text);
        hubs_prompt(line, state, (key.element("follow-news-never-heard"), NEVER_HEARD), window, cx)
    }
}

/// Coloured as the pull request stands now, once the hub has read it, as a reference to it in a reply is.
fn chip(number: PullRequestNumber, references: &References<Of>, drawn_by: Of, cx: &mut App) -> look::Chip {
    let chip = look::chip(look::ChipKind::PullRequest, look::ChipSize::Regular, format!("#{}", number.get()));
    let said = references.in_this_repository(number).and_then(|ask| references.read(&ask, drawn_by, cx));
    match said.as_ref().and_then(kind_and_state) {
        Some((_, state)) => chip.state(state),
        None => chip,
    }
}
