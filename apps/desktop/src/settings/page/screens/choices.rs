//! Picker entries retain the connection ID even when two display names match.
use gpui_kit::{App, Window};
use protocol::client::providers::Configurations;
use protocol::model::{ConfiguredProvider, ProviderName};

use super::super::provider_rows;

struct Entry {
    id: ProviderName,
    label: String,
    details: Option<String>,
    selected: bool,
}

pub(super) struct Choices(Vec<Entry>);

impl Choices {
    pub(super) fn new<'a>(
        list: &Configurations,
        providers: impl Iterator<Item = &'a ConfiguredProvider>,
        selected: Option<&ProviderName>,
    ) -> Self {
        Self(
            providers
                .map(|p| Entry {
                    id: p.name.clone(),
                    label: p.label().to_owned(),
                    details: provider_rows::details(list, p, false),
                    selected: Some(&p.name) == selected,
                })
                .collect(),
        )
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn append(
        &self,
        mut menu: look::Menu,
        choose: impl Fn(ProviderName, &mut Window, &mut App) + Clone + 'static,
    ) -> look::Menu {
        for entry in &self.0 {
            let mut row = look::menu_row(entry.label.clone()).chosen(entry.selected);
            if let Some(info) = &entry.details {
                row = row.note(info.clone(), look::NoteKind::Detail);
            }
            let (id, current, choose) = (entry.id.clone(), entry.selected, choose.clone());
            menu = menu.row(row.on_choose(move |window, cx| {
                if !current {
                    choose(id.clone(), window, cx);
                }
            }));
        }
        menu
    }
}
