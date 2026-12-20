use gpui_kit::{Div, ScrollHandle};

use super::choices::{Choice, View};
use crate::model_selection::{Availability, LevelEntry, LevelList};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelStudy {
    Preference,
    Unavailable,
    Keyboard,
    Browse,
    Custom,
    Compact,
}

const SOL: &str = "GPT-6.2-Sol";
const ASTRA: &str = "GPT-6.3-Astra";
type DefaultRow = (&'static str, &'static str, usize);
const DEFAULTS: [DefaultRow; 5] =
    [(SOL, "Medium", 2), (SOL, "Extra high", 2), (ASTRA, "Medium", 2), (ASTRA, "High", 3), (ASTRA, "Extra high", 2)];
const CUSTOM: [DefaultRow; 5] = [
    ("Claude Sonnet 5.5", "High", 2),
    ("Gemini Neon", "Medium", 2),
    ("Gemini Helium", "Extra high", 2),
    (ASTRA, "High", 3),
    ("Claude Fable 5.2", "High", 2),
];

struct Alternative {
    model: &'static str,
    effort: &'static str,
    agent: &'static str,
    follows_agent: bool,
}

impl Alternative {
    fn at(&self, level: usize) -> Choice {
        Choice { level: Some(level), model: self.model, effort: self.effort, agent: self.agent }
    }
}

const LEVEL_FOUR: [Alternative; 4] = [
    Alternative { model: ASTRA, effort: "High", agent: "Codex", follows_agent: false },
    Alternative { model: "Fable 5.2", effort: "Medium", agent: "Claude Code", follows_agent: true },
    Alternative { model: "Gemini Neon", effort: "High", agent: "Antigravity", follows_agent: false },
    Alternative { model: "Opus 5.5", effort: "Extra high", agent: "Claude Code", follows_agent: true },
];

const LEVEL_FIVE: [Alternative; 3] = [
    Alternative { model: ASTRA, effort: "Extra high", agent: "Codex", follows_agent: false },
    Alternative { model: "Gemini Neon", effort: "Extra high", agent: "Antigravity", follows_agent: false },
    Alternative { model: "Fable 5.2", effort: "High", agent: "Claude Code", follows_agent: true },
];

impl LevelStudy {
    fn entries(self) -> (usize, &'static [Alternative]) {
        match self {
            Self::Browse | Self::Custom => (4, &LEVEL_FOUR),
            Self::Preference | Self::Keyboard | Self::Unavailable | Self::Compact => (5, &LEVEL_FIVE),
        }
    }

    pub(super) fn current(self) -> Choice {
        match self {
            Self::Custom => LEVEL_FOUR[2].at(4),
            Self::Keyboard | Self::Browse => LEVEL_FIVE[1].at(5),
            Self::Preference | Self::Unavailable | Self::Compact => LEVEL_FIVE[2].at(5),
        }
    }

    fn preview(self) -> Choice {
        match self {
            Self::Browse => LEVEL_FOUR[0].at(4),
            Self::Keyboard => LEVEL_FIVE[2].at(5),
            Self::Preference | Self::Unavailable | Self::Custom | Self::Compact => self.current(),
        }
    }
}

impl View<'_> {
    pub(super) fn names(&self, study: LevelStudy) -> Div {
        let (level, choices) = study.entries();
        let current = study.current();
        let list = LevelList { narrow: self.narrow_picker, browsing: level, current: current.level };
        let scale = if study == LevelStudy::Custom { CUSTOM } else { DEFAULTS };
        let defaults = scale.into_iter().enumerate().map(|(i, (model, effort, more))| {
            let first = LevelEntry {
                model: model.into(),
                effort: Some(effort.into()),
                agent: String::new(),
                follows_agent: false,
            };
            list.default_row(i + 1, &first, more, self.window, self.cx)
        });
        let rows = choices.iter().enumerate().map(|(i, choice)| {
            let availability = match (study, i) {
                (LevelStudy::Unavailable, 0) => Availability::Unavailable,
                (LevelStudy::Unavailable, 1) => Availability::FirstAvailable,
                _ => Availability::Available,
            };
            let entry = LevelEntry {
                model: choice.model.into(),
                agent: choice.agent.into(),
                effort: Some(choice.effort.into()),
                follows_agent: choice.follows_agent,
            };
            let item = choice.at(level);
            entry.row(i, availability, item == study.preview(), item == current, self.window, self.cx)
        });
        list.draw(defaults, rows, &ScrollHandle::new(), self.window, self.cx)
    }
}
