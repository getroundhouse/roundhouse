use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Anchor, Div, ParentElement as _, Pixels, Styled as _, px};
use look::{ButtonKind, ControlSize, Lined as _, RowSize, Side, Space};

use super::choices::{COPY, Choice, EDIT, HIGHEST, OTHER, SIX, USUAL, View, grow, pick};
use super::picker::segments;
use super::scale::level_for;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogStudy {
    All,
    Short,
    Speed,
    Quick,
    Manual,
    Reopen,
    FilteredOut,
    Agents,
    Codex,
    Opus,
    Compact,
    AgentName,
    Copilot,
    Medium,
    Transfer,
    Max,
    Exact,
    NoneFound,
}

impl CatalogStudy {
    pub(super) fn composer(self) -> Choice {
        match self {
            Self::Reopen => COPY,
            Self::All
            | Self::Short
            | Self::Speed
            | Self::Quick
            | Self::Manual
            | Self::FilteredOut
            | Self::Agents
            | Self::Codex
            | Self::Opus
            | Self::Compact
            | Self::AgentName
            | Self::Copilot
            | Self::Medium
            | Self::Transfer
            | Self::Max
            | Self::Exact
            | Self::NoneFound => USUAL,
        }
    }

    fn selection(self) -> Choice {
        match self {
            Self::All
            | Self::Short
            | Self::Speed
            | Self::FilteredOut
            | Self::Agents
            | Self::Codex
            | Self::AgentName
            | Self::NoneFound => USUAL,
            Self::Quick => EDIT,
            Self::Manual | Self::Reopen => COPY,
            Self::Max | Self::Exact => HIGHEST,
            Self::Copilot => Choice { agent: "Copilot", level: None, ..OTHER },
            Self::Transfer => SIX,
            Self::Medium => Choice { level: None, effort: "Medium", ..OTHER },
            Self::Opus | Self::Compact => OTHER,
        }
    }

    pub(super) fn query(self) -> &'static str {
        match self {
            Self::All
            | Self::Short
            | Self::Speed
            | Self::Quick
            | Self::Manual
            | Self::Reopen
            | Self::Agents
            | Self::Codex => "",
            Self::Max => "opus max",
            Self::Exact => "opus max claude",
            Self::AgentName => "codex",
            Self::NoneFound => "opus ultra",
            Self::Opus | Self::Compact | Self::Medium | Self::Transfer | Self::Copilot | Self::FilteredOut => "opus",
        }
    }

    pub(super) fn empty(self) -> bool {
        matches!(self, Self::NoneFound | Self::FilteredOut)
    }

    pub(super) fn speed(self) -> &'static str {
        if self == Self::Quick {
            "Fast"
        } else if self == Self::Speed {
            "Ultra fast"
        } else {
            "Standard"
        }
    }

    pub(super) fn narrow(self) -> bool {
        matches!(self, Self::Compact | Self::AgentName)
    }

    fn filter(self) -> &'static str {
        if matches!(self, Self::Codex | Self::FilteredOut) { "Codex" } else { "All agents" }
    }

    fn visible(self) -> (&'static str, &'static [Model]) {
        match self {
            Self::All | Self::Agents | Self::Speed => ("96 models", &MIXED),
            Self::Short | Self::Quick | Self::Manual | Self::Reopen => ("6 models", &SHORT),
            Self::Codex => ("18 models", &CODEX),
            Self::AgentName => ("18 matches", &CODEX),
            Self::Opus | Self::Compact | Self::Medium | Self::Transfer | Self::Copilot => ("5 matches", &OPUS),
            Self::Max => ("2 matches", &OPUS[..2]),
            Self::Exact => ("1 match", &OPUS[..1]),
            Self::NoneFound | Self::FilteredOut => ("0 matches", &[]),
        }
    }
}

type Model = (&'static str, &'static str);

const CLAUDE: [Model; 3] = [("Haiku", "Claude Code"), ("Sonnet", "Claude Code"), ("Opus", "Claude Code")];
const SHORT: [Model; 6] =
    [("Sol", "Codex"), ("Sol Mini", "Codex"), CLAUDE[0], CLAUDE[1], CLAUDE[2], ("Gemini Pro", "Antigravity")];
const MIXED: [Model; 7] = [
    ("Sol", "Codex"),
    ("Opus", "Claude Code"),
    ("Sonnet", "Claude Code"),
    ("Gemini Pro", "Antigravity"),
    ("Atlas", "Codex"),
    ("Orion", "Antigravity"),
    ("Nova", "Codex"),
];
const CODEX: [Model; 7] = [
    ("Sol", "Codex"),
    ("Sol Mini", "Codex"),
    ("Atlas", "Codex"),
    ("Nova", "Codex"),
    ("Atlas Long Context", "Codex"),
    ("Nova Mini", "Codex"),
    ("Nova Preview", "Codex"),
];
const OPUS: [Model; 5] = [
    ("Opus", "Claude Code"),
    ("Opus", "OpenCode"),
    ("Opus", "Copilot"),
    ("Opus Long Context", "OpenCode"),
    ("Opus Legacy", "Forge"),
];
const EFFORTS: [&str; 5] = ["Low", "Medium", "High", "Extra high", "Max"];

impl View<'_> {
    fn options_width(&self) -> Pixels {
        px(if self.narrow_picker { 150.0 } else { 208.0 })
    }

    fn agent_width(&self) -> Pixels {
        px(if self.narrow_picker { 90.0 } else { 108.0 })
    }

    pub(super) fn catalog(&self, study: CatalogStudy) -> Div {
        let size = RowSize::Small.height(self.window);
        let body = v_flex().relative().h(size * 8.0 + Space::XSmall.size() * 7.0);
        if study.empty() {
            return body.child(self.no_matches(study));
        }
        body.child(
            h_flex()
                .h_full()
                .items_stretch()
                .gap(Space::Small)
                .child(self.model_matches(study))
                .child(self.options(study)),
        )
    }

    fn no_matches(&self, study: CatalogStudy) -> Div {
        let (title, action) = if study == CatalogStudy::FilteredOut {
            ("No matches for “opus” in Codex", "Show 5 matches across all agents")
        } else {
            ("No matches for “opus ultra”", "Show 5 matches for “opus”")
        };
        v_flex()
            .h_full()
            .child(
                v_flex()
                    .mr(self.options_width() + Space::Small.size() * 2.0 + look::EDGE)
                    .child(self.model_heading(study)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(Space::Medium)
                    .child(self.label(title))
                    .child(look::button("retry", ButtonKind::Edged, ControlSize::Small, action)),
            )
    }

    fn model_heading(&self, study: CatalogStudy) -> Div {
        let (title, _) = study.visible();
        let filter = look::button("agent", ButtonKind::Borderless, ControlSize::Small, study.filter())
            .stands_out(&[Side::Left])
            .on(study == CatalogStudy::Agents)
            .menu(Anchor::TopLeft, |m, _, _| m);
        self.heading().child(self.detail(title)).child(grow()).child(h_flex().w(self.agent_width()).child(filter))
    }

    pub(super) fn model_matches(&self, study: CatalogStudy) -> Div {
        let (_, models) = study.visible();
        let single = study == CatalogStudy::Codex;
        let preview = study.selection();
        let rows = models.iter().enumerate().map(|(i, &(model, agent))| {
            let chosen = (model, agent) == (preview.model, preview.agent);
            let name = self.label(model).truncate().when(chosen, |v| v.text_color(look::colors(self.cx).current));
            look::list_row(("match", i), RowSize::Small)
                .chosen(chosen)
                .child(grow().overflow_hidden().child(name))
                .when(!single, |r| r.child(self.detail(agent).w(self.agent_width())))
        });
        v_flex()
            .flex_1()
            .min_w_0()
            .pr(Space::Small)
            .line_right(self.cx)
            .gap(Space::XSmall)
            .child(self.model_heading(study))
            .children(rows)
    }

    pub(super) fn agent_filter(&self) -> Div {
        let agents = [
            ("All agents", 96),
            ("Antigravity", 8),
            ("Claude Code", 5),
            ("Codex", 18),
            ("Copilot", 11),
            ("Cursor", 16),
            ("Forge", 6),
            ("OpenCode", 24),
            ("Pi", 8),
        ];
        let rows = agents.into_iter().enumerate().map(|(index, (agent, count))| {
            look::list_row(("agent", index), RowSize::Small)
                .chosen(index == 0)
                .child(agent)
                .child(grow())
                .child(self.detail(count.to_string()))
        });
        look::over(self.cx)
            .absolute()
            .top(ControlSize::Regular.height(self.window) + Space::Small.size() + RowSize::Small.height(self.window))
            .right(self.options_width() + Space::Small.size() * 2.0 + Space::XSmall.size())
            .w(px(190.0))
            .p(look::ROWS_INSET)
            .child(v_flex().children(rows))
    }

    pub(super) fn effort_options(&self, study: CatalogStudy) -> Div {
        let choice = study.selection();
        let codex = choice.agent == "Codex";
        let efforts = if codex {
            &EFFORTS[..4]
        } else if study == CatalogStudy::Copilot {
            &EFFORTS[..3]
        } else {
            &EFFORTS
        };
        let ranked = study != CatalogStudy::Copilot;
        let head =
            self.heading().child(self.detail("Effort")).child(grow()).when(ranked, |r| r.child(self.detail("Level")));
        let rows = efforts.iter().enumerate().map(|(i, &effort)| {
            let active = choice.effort == effort;
            let level = if ranked { level_for(choice.agent, choice.model, effort) } else { None };
            look::list_row(("effort", i), RowSize::Small)
                .chosen(active)
                .child(self.label(effort).when(active, |v| v.text_color(look::colors(self.cx).current)))
                .child(grow())
                .children(level.map(|n| self.number(n, active)))
        });
        v_flex().gap(Space::XSmall).child(head).children(rows)
    }

    fn options(&self, study: CatalogStudy) -> Div {
        let choice = study.selection();
        let codex = choice.agent == "Codex";
        let speeds: &[_] = if codex { &["Standard", "Fast", "Ultra fast"] } else { &["Standard", "Fast"] };
        let speed_menu = codex && self.narrow_picker;
        let speed = v_flex()
            .pt(Space::XSmall)
            .gap(Space::XSmall)
            .child(self.detail("Speed").pl(Space::Small))
            .when(study == CatalogStudy::Copilot, |r| r.child(self.heading().child(self.detail("Standard only"))))
            .when(speed_menu, |r| r.child(h_flex().child(pick("speed", study.speed()))))
            .when(!speed_menu && study != CatalogStudy::Copilot, |r| {
                r.child(h_flex().child(segments(speeds, study.speed())))
            });
        v_flex().w(self.options_width()).h_full().justify_between().child(self.effort_options(study)).child(speed)
    }
}
