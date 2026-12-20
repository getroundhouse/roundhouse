use std::time::Duration;

use protocol::event::ModelReroute;
use protocol::model::ModelName;

use super::super::turn_times;
use crate::model_names::turn_model_name;

pub(crate) fn reported(route: &ModelReroute) -> Option<String> {
    route.after_ms.map(|ms| format!("{} in", turn_times::took(Duration::from_millis(ms))))
}

/// The same model can answer a plan, then receive a rerouted request during the work. Position each report
/// by how many models had answered when it arrived, before combining names that look alike.
pub(super) fn rows(models: &[ModelName], reroutes: &[ModelReroute]) -> Vec<(&'static str, String)> {
    let mut card = ModelRows::default();
    let mut replies = (0_u64..).zip(models).peekable();
    for route in reroutes {
        while let Some((_, model)) = replies.next_if(|(index, _)| *index < route.after_models) {
            card.used(model);
        }
        card.rerouted(route);
    }
    for (_, model) in replies {
        card.used(model);
    }
    if reroutes.is_empty()
        && let [only] = card.rows.as_mut_slice()
    {
        only.0 = "Model";
    }
    card.rows
}

#[derive(Default)]
struct ModelRows {
    shown: Vec<String>,
    rows: Vec<(&'static str, String)>,
}

impl ModelRows {
    fn used(&mut self, model: &ModelName) {
        let name = turn_model_name(model);
        if !self.shown.contains(&name) {
            let label = if self.shown.is_empty() { "First used" } else { "Also used" };
            self.shown.push(name.clone());
            self.rows.push((label, name));
        }
    }

    fn rerouted(&mut self, route: &ModelReroute) {
        let (from, to) = (turn_model_name(&route.from), turn_model_name(&route.to));
        if !self.shown.contains(&from) {
            self.rows.push(("Requested", from));
        }
        self.shown.push(to.clone());
        self.rows.push(("Rerouted to", to));
        if let Some(when) = reported(route) {
            self.rows.push(("Reported", when));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LUNA: ModelName = ModelName::named("gpt-6-luna");
    const SOL: ModelName = ModelName::named("gpt-6.2-sol");
    const TERRA: ModelName = ModelName::named("gpt-6.1-terra");
    const ROUTE: ModelReroute = ModelReroute { from: LUNA, to: SOL, after_models: 0, after_ms: Some(18_000) };

    #[test]
    fn the_models_that_replied_are_named_once_even_when_two_ids_have_the_same_name() {
        assert!(rows(&[], &[]).is_empty());
        let opus = [ModelName::named("claude-opus-5-5"), ModelName::named("claude-opus-5-5[1m]")];
        assert_eq!(rows(&opus, &[]), [("Model", "Opus 5.5".into())]);
        assert_eq!(rows(&[LUNA, SOL], &[]), [("First used", "GPT-6 Luna".into()), ("Also used", "GPT-6.2 Sol".into())]);
    }

    #[test]
    fn a_reroute_names_which_model_was_asked_and_whether_it_replied_first() {
        for (models, after_models, label) in [(vec![SOL], 0, "Requested"), (vec![LUNA, SOL], 1, "First used")] {
            assert_eq!(
                rows(&models, &[ModelReroute { after_models, ..ROUTE }]),
                [(label, "GPT-6 Luna".into()), ("Rerouted to", "GPT-6.2 Sol".into()), ("Reported", "18s in".into())]
            );
        }
    }

    #[test]
    fn after_a_plan_a_request_can_go_back_to_the_first_model() {
        let back = ModelReroute { from: SOL, to: LUNA, after_models: 2, after_ms: Some(18_000) };
        assert_eq!(
            rows(&[LUNA, SOL], &[back]),
            [
                ("First used", "GPT-6 Luna".into()),
                ("Also used", "GPT-6.2 Sol".into()),
                ("Rerouted to", "GPT-6 Luna".into()),
                ("Reported", "18s in".into()),
            ]
        );
    }

    #[test]
    fn the_same_two_models_can_also_mean_the_plan_was_rerouted_before_either_replied() {
        let first = ModelReroute { from: SOL, to: LUNA, after_models: 0, after_ms: None };
        assert_eq!(
            rows(&[LUNA, SOL], &[first]),
            [
                ("Requested", "GPT-6.2 Sol".into()),
                ("Rerouted to", "GPT-6 Luna".into()),
                ("Also used", "GPT-6.2 Sol".into()),
            ]
        );
    }

    #[test]
    fn a_second_reroute_after_planning_keeps_both_reports_and_leaves_out_an_unknown_time() {
        let second = ModelReroute { from: SOL, to: TERRA, after_models: 1, after_ms: None };
        assert_eq!(
            rows(&[SOL, TERRA], &[ROUTE, second]),
            [
                ("Requested", "GPT-6 Luna".into()),
                ("Rerouted to", "GPT-6.2 Sol".into()),
                ("Reported", "18s in".into()),
                ("Rerouted to", "GPT-6.1 Terra".into()),
            ]
        );
    }
}
