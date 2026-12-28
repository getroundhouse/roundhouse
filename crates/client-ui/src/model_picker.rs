use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Anchor, App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div};
use protocol::capability::settings::{Effort, EffortOffer, ModelCatalog, Settings};
use protocol::model::ModelName;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    Model(ModelName),
    Effort(Effort),
}

impl Picked {
    /// Another model takes the effort `catalog` says goes with it from the one the chat is at.
    pub fn change(self, catalog: Option<&ModelCatalog>, effort: &Effort) -> Settings {
        match self {
            Picked::Model(model) => {
                let effort = catalog.map(|catalog| catalog.effort_for_choice(&model, Some(effort)));
                Settings { model: Some(model), effort, ..Settings::default() }
            }
            Picked::Effort(effort) => Settings { effort: Some(effort), ..Settings::default() },
        }
    }
}

pub fn model_label(model: &ModelName, catalog: Option<&ModelCatalog>) -> String {
    catalog.and_then(|catalog| catalog.label(model)).unwrap_or_else(|| model.family_label())
}

#[derive(Debug, PartialEq, Eq)]
struct Offered {
    models: Vec<(ModelName, SharedString)>,
    efforts: Vec<EffortOffer>,
}

impl Offered {
    /// What the picker offers from `catalog`. Before the hub has supplied one, that's only what the chat runs now,
    /// since nothing else is known to be one it takes.
    fn to(catalog: Option<&ModelCatalog>, model: &ModelName, effort: Effort) -> Offered {
        let Some(catalog) = catalog else {
            let models = vec![(model.clone(), SharedString::from(model.family_label()))];
            return Offered {
                models,
                efforts: effort.as_str().is_some().then_some(effort).map(EffortOffer::Id).into_iter().collect(),
            };
        };
        let models = catalog.selectors().map(|(id, offer)| (id.clone(), offer.label_for(id).into())).collect();
        Offered { models, efforts: catalog.effort_offers(model) }
    }
}

/// Pointing at another model says `switching`, where there's something to say of it, such as what the chat's cache
/// costs to write again.
pub fn model_picker(
    id: &'static str,
    catalog: Option<&ModelCatalog>,
    model: &ModelName,
    effort: Effort,
    switching: Option<String>,
    on_pick: impl Fn(Picked, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    ModelPicker {
        id,
        label: model_label(model, catalog),
        model: model.clone(),
        effort: effort.clone(),
        offered: Offered::to(catalog, model, effort),
        switching: switching.map(Into::into),
        on_pick: Rc::new(on_pick),
    }
}

type OnPick = Rc<dyn Fn(Picked, &mut Window, &mut App)>;

#[derive(IntoElement)]
struct ModelPicker {
    id: &'static str,
    label: String,
    model: ModelName,
    effort: Effort,
    offered: Offered,
    switching: Option<SharedString>,
    on_pick: OnPick,
}

impl RenderOnce for ModelPicker {
    /// As `Opus  Extra high`, or only the model with a level this build can't name.
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let effort = self
            .offered
            .efforts
            .iter()
            .find(|e| e.id() == &self.effort)
            .and_then(|e| e.label())
            .or_else(|| self.effort.label())
            .map(str::to_owned);
        let muted = look::colors(cx).text_muted;
        let (offered, model, chosen, switching, on_pick) =
            (self.offered, self.model, self.effort, self.switching, self.on_pick);
        look::button(self.id, look::ButtonKind::Borderless, look::ControlSize::Small, self.label)
            .when_some(effort, |button, effort| button.after(div().text_color(muted).child(effort)))
            .menu(Anchor::BottomLeft, move |menu, _, _| {
                menu_of(menu, &offered, &model, &chosen, switching.as_ref(), &on_pick)
            })
    }
}

fn menu_of(
    mut menu: look::Menu,
    offered: &Offered,
    model: &ModelName,
    effort: &Effort,
    switching: Option<&SharedString>,
    on_pick: &OnPick,
) -> look::Menu {
    for (id, label) in offered.models.iter().cloned() {
        let row = look::menu_row(label).chosen(id == *model);
        let row = row.when_some(switching.filter(|_| id != *model).cloned(), look::MenuRow::tooltip);
        menu = menu.row(picks(row, Picked::Model(id), on_pick));
    }
    if offered.efforts.is_empty() {
        return menu;
    }
    menu = menu.separator().label("Effort");
    for level in &offered.efforts {
        let label = level.label().unwrap_or_default().to_owned();
        menu = menu.row(picks(
            look::menu_row(label).chosen(effort == level.id()),
            Picked::Effort(level.id().clone()),
            on_pick,
        ));
    }
    menu
}

fn picks(row: look::MenuRow, picked: Picked, on_pick: &OnPick) -> look::MenuRow {
    let on_pick = on_pick.clone();
    row.on_choose(move |window, cx| on_pick(picked.clone(), window, cx))
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::offer;

    use super::*;

    const OPUS: ModelName = ModelName::named("opus");

    /// A catalog offering Opus, at two levels this build can name and one it can't, and Fable.
    fn catalog() -> ModelCatalog {
        let offered = vec![
            offer("opus", "Opus", &[Effort::High, Effort::Unknown, Effort::Max], Effort::High),
            offer("fable", "Fable", &[Effort::High], Effort::High),
        ];
        ModelCatalog { offered, default_model: Some(OPUS) }
    }

    #[test]
    fn a_model_is_called_what_its_catalog_calls_it_and_any_other_by_its_family() {
        let named = |id, models: Option<&ModelCatalog>| model_label(&ModelName::named(id), models);

        assert_eq!(named("fable", Some(&catalog())), "Fable");
        assert_eq!(named("claude-opus-5-5", Some(&catalog())), "Opus 5.5", "a full ID not offered");
        assert_eq!(named("opus", None), "Opus", "with no catalog");
        assert_eq!(named("gpt-6.2-sol", None), "gpt-6.2-sol", "a name with no family to read");
    }

    #[test]
    fn the_menu_offers_what_the_catalog_offers_that_this_build_can_name() {
        let offered = Offered::to(Some(&catalog()), &ModelName::named("claude-opus-5-5"), Effort::Low);

        let models: Vec<_> = offered.models.iter().map(|(model, label)| (model.as_str(), label.as_ref())).collect();
        assert_eq!(models, [("opus", "Opus"), ("fable", "Fable")]);
        assert_eq!(offered.efforts.iter().map(EffortOffer::id).collect::<Vec<_>>(), [&Effort::High, &Effort::Max]);
    }

    #[test]
    fn with_no_catalog_the_menu_offers_only_what_the_chat_runs() {
        let offered = Offered::to(None, &OPUS, Effort::Xhigh);
        assert_eq!(
            offered,
            Offered { models: vec![(OPUS, "Opus".into())], efforts: vec![EffortOffer::Id(Effort::Xhigh)] }
        );

        let newer = Offered::to(None, &OPUS, Effort::Unknown);
        assert!(newer.efforts.is_empty(), "a level from a newer hub can't be named, so it isn't offered");
    }

    #[test]
    fn every_level_has_a_name_and_one_from_a_newer_hub_has_none() {
        let names: Vec<_> = Effort::ALL.iter().map(Effort::label).collect();
        assert_eq!(names, [Some("Low"), Some("Medium"), Some("High"), Some("Extra high"), Some("Max"), Some("Ultra")]);
        assert_eq!(Effort::Unknown.label(), None);
    }
}
