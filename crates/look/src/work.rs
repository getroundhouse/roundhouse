//! Where a workspace's pull request stands, in GitHub's colours, which the people Roundhouse is for already know.

use gpui_kit::Hsla;
use gpui_kit::assets::IconName;

use crate::colors::{Colors, Strength};

const TINT: Strength = Strength::Soft;
const EDGE: Strength = Strength::Strong;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Work {
    NoPr,
    Draft,
    /// Whatever's in the way of merging it, which a [`Sign`] says.
    Open,
    Queued,
    Merged,
    Closed,
}

impl Work {
    pub(crate) fn fan(self, colors: &Colors) -> Hsla {
        self.hue(colors).unwrap_or(colors.text_faint)
    }

    /// `None` for a workspace with no pull request yet, which takes the theme's colour, since that's neither good nor
    /// bad news.
    pub fn hue(self, colors: &Colors) -> Option<Hsla> {
        match self {
            Work::NoPr => None,
            Work::Draft => Some(colors.pr_draft),
            Work::Open => Some(colors.pr_open),
            Work::Queued => Some(colors.pr_queued),
            Work::Merged => Some(colors.pr_merged),
            Work::Closed => Some(colors.pr_closed),
        }
    }

    pub fn text(self, colors: &Colors) -> Hsla {
        self.hue(colors).unwrap_or(colors.text)
    }

    pub fn tint(self, colors: &Colors) -> Hsla {
        self.hue(colors).map_or(colors.sidebar, |hue| TINT.of(hue))
    }

    pub fn edge(self, colors: &Colors) -> Hsla {
        self.hue(colors).map_or(colors.control_edge, |hue| EDGE.of(hue))
    }
}

/// Work in the worktree has none, since its button says what to do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sign {
    /// It can't merge until someone fixes it, such as a conflict. Its words are in the error colour too, so it stands
    /// out on a bar of any colour.
    Problem,
    /// It waits on GitHub or someone else, such as checks running or a review.
    Waiting,
    Ready,
}

impl Sign {
    pub fn icon(self) -> IconName {
        match self {
            Sign::Problem => IconName::CircleX,
            Sign::Waiting => IconName::LoaderCircle,
            Sign::Ready => IconName::CircleCheck,
        }
    }

    pub fn color(self, work: Work, colors: &Colors) -> Hsla {
        match self {
            Sign::Problem => colors.error,
            Sign::Waiting => colors.text_muted,
            Sign::Ready => work.text(colors),
        }
    }

    pub fn words(sign: Option<Self>, work: Work, colors: &Colors) -> Hsla {
        match sign {
            Some(Sign::Problem) => colors.error,
            Some(Sign::Waiting | Sign::Ready) | None => work.text(colors),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Work;
    use crate::colors::Colors;

    #[test]
    fn the_fan_is_the_bars_colour_wherever_the_bar_has_one() {
        let colors = Colors::dark();

        for work in [Work::Draft, Work::Open, Work::Queued, Work::Merged, Work::Closed] {
            assert_eq!(Some(work.fan(&colors)), work.hue(&colors), "{work:?}");
        }
    }

    #[test]
    fn the_fan_tells_the_merge_queue_from_any_other_open_pull_request() {
        let colors = Colors::dark();
        let fan = |work: Work| work.fan(&colors);

        assert_ne!(fan(Work::Queued), fan(Work::Open));
        assert_ne!(fan(Work::Open), fan(Work::NoPr));
    }
}
