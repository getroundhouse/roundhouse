use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{App, Styled as _};
use look::{PullRequestState, Sign, Work};
use protocol::model::{ChecksRollup, PrState, StackMember};

pub(super) struct Status {
    pub(super) work: Work,
    pub(super) words: &'static str,
    pub(super) sign: Option<Sign>,
    icon: Option<IconName>,
}

impl Status {
    pub(super) fn of(member: &StackMember) -> Self {
        match member.state.unwrap_or(PrState::Open) {
            PrState::Merged => {
                Self { work: Work::Merged, words: "Merged", sign: None, icon: Some(PullRequestState::Merged.icon()) }
            }
            PrState::Closed => {
                Self { work: Work::Closed, words: "Closed", sign: None, icon: Some(PullRequestState::Closed.icon()) }
            }
            PrState::Unknown => Self { work: Work::NoPr, words: "See it on GitHub", sign: None, icon: None },
            PrState::Open => {
                let (sign, words) = match member.rollup {
                    Some(ChecksRollup::Failed) => (Some(Sign::Problem), "Checks failed"),
                    Some(ChecksRollup::Passed) => (Some(Sign::Ready), "Checks passed"),
                    Some(ChecksRollup::Running) => (Some(Sign::Waiting), "Checks pending"),
                    None | Some(ChecksRollup::Unknown) => (None, "Open"),
                };
                Self { work: Work::Open, words, sign, icon: sign.map(Sign::icon) }
            }
        }
    }

    pub(super) fn icon(&self, cx: &App) -> Option<Icon> {
        let colors = look::colors(cx);
        let color = self.sign.map_or_else(|| self.work.text(colors), |s| s.color(self.work, colors));
        Some(Icon::new(self.icon?).text_color(color))
    }

    pub(super) fn label(member: &StackMember) -> String {
        let number = member.number.get();
        let title = &member.title;
        let status = Self::of(member);
        if status.work == Work::Open {
            format!("#{number} · {title}")
        } else {
            format!("#{number} · {} · {title}", status.words)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_open_prs_show_checks_including_those_from_an_older_hub() {
        let pr = protocol::fixtures::pull_request(12);
        let summary = pr.summary.said;
        let mut member = StackMember {
            number: pr.number,
            title: summary.about.title,
            url: summary.about.url,
            head: summary.head,
            base: summary.base,
            rollup: Some(ChecksRollup::Failed),
            state: None,
        };
        for (state, icon, work, words, label) in [
            (None, IconName::CircleX, Work::Open, "Checks failed", "#12 · Change 12"),
            (Some(PrState::Open), IconName::CircleX, Work::Open, "Checks failed", "#12 · Change 12"),
            (Some(PrState::Merged), IconName::GitMerge, Work::Merged, "Merged", "#12 · Merged · Change 12"),
            (Some(PrState::Closed), IconName::GitPullRequestClosed, Work::Closed, "Closed", "#12 · Closed · Change 12"),
        ] {
            member.state = state;
            let status = Status::of(&member);
            assert_eq!(status.icon, Some(icon));
            assert_eq!(status.work, work);
            assert_eq!(status.words, words);
            assert_eq!(Status::label(&member), label);
        }
    }
}
