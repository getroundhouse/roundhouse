use protocol::capability::settings::Speed;
use protocol::model::{AgentKind, ModelName};
use protocol::model_scale::{
    ModelChoice, ModelPreferences, ModelSpeed, START_LEVEL, ScaleLevel, ScaleLevelId, recommended,
};

use super::super::Choices;

#[derive(Clone, Copy)]
pub(in crate::model_selection) enum Assignment {
    Add(usize),
    Edit(usize, usize),
    New(usize),
}

impl Assignment {
    pub(super) fn index(self) -> usize {
        match self {
            Self::Add(i) | Self::Edit(i, _) | Self::New(i) => i,
        }
    }

    pub(super) fn title(self) -> String {
        let n = self.index() + 1;
        match self {
            Self::Add(_) => format!("Add a model to level {n}"),
            Self::Edit(_, _) => format!("Edit a model at level {n}"),
            Self::New(_) => format!("Default model for level {n}"),
        }
    }

    pub(super) fn plan(self, prefs: &ModelPreferences, choice: &ModelChoice, names: &Choices) -> Plan {
        let at = self.index();
        let origin = prefs
            .levels
            .iter()
            .enumerate()
            .find_map(|(i, l)| l.choices.iter().position(|c| c == choice).map(|j| (i, j)));
        let (verb, note) = match self {
            Self::Edit(_, _) => ("Save".to_owned(), String::new()),
            Self::Add(_) => (
                format!("Add to {}", at + 1),
                names.default_at(&prefs.levels[at]).map_or_else(
                    || format!("This will be the default at {}.", at + 1),
                    |first| format!("{} stays the default at {}.", names.title(first), at + 1),
                ),
            ),
            Self::New(_) => ("Choose model".into(), String::new()),
        };
        let Some((i, j)) = origin else { return Plan { verb, note, allowed: true } };
        let n = i + 1;
        let verb = format!("Move to {}", at + 1);
        if i == at && !matches!(self, Self::New(_)) {
            return Plan { verb: "Save".into(), note: format!("Already at level {n}."), allowed: false };
        }
        let source = &prefs.levels[i];
        let Some(next) = names.shown(source).find(|&k| k != j) else {
            return Plan {
                verb,
                note: format!("Add another model at level {n} before moving its only choice."),
                allowed: false,
            };
        };
        let note = if j < next {
            format!("{} will become the default at level {n}.", names.title(&source.choices[next]))
        } else {
            format!("Moves from level {n}.")
        };
        Plan { verb, note, allowed: true }
    }

    pub(super) fn apply(self, prefs: &mut ModelPreferences, choice: ModelChoice) -> ScaleLevelId {
        for level in &mut prefs.levels {
            level.choices.retain(|c| *c != choice);
        }
        match self {
            Self::Add(i) => prefs.levels[i].choices.push(choice),
            Self::Edit(i, j) => prefs.levels[i].choices[j] = choice,
            Self::New(i) => {
                // A custom level must never be mistaken for a restored Roundhouse level.
                const FIRST_CUSTOM: u32 = 8;
                let mut id = ScaleLevelId(
                    u32::try_from(prefs.rev.get()).unwrap_or_default().wrapping_add(FIRST_CUSTOM).max(FIRST_CUSTOM),
                );
                while prefs.level(id).is_some() {
                    id.0 = id.0.wrapping_add(1).max(FIRST_CUSTOM);
                }
                prefs.levels.insert(i, ScaleLevel { id, choices: vec![choice] });
            }
        }
        prefs.levels[self.index()].id
    }
}

pub(in crate::model_selection) struct Plan {
    pub verb: String,
    pub note: String,
    pub allowed: bool,
}

pub(super) fn restored(prefs: &ModelPreferences) -> ModelPreferences {
    let mut next = ModelPreferences { custom: false, levels: recommended(), ..prefs.clone() };
    if next.level(next.start_level_id).is_none() {
        next.start_level_id = START_LEVEL;
    }
    next
}

pub(super) fn speed(prefs: &mut ModelPreferences, agent: AgentKind, model: ModelName, speed: Speed) {
    prefs.speeds.retain(|s| s.agent != agent || s.model != model);
    if !speed.is_standard() {
        prefs.speeds.push(ModelSpeed { agent, model, speed });
    }
}

pub(super) fn reorder<T>(items: &mut Vec<T>, from: usize, to: usize) {
    let item = items.remove(from);
    items.insert(to, item);
}
