use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::InputState;
use gpui_kit::{App, AppContext as _, Context, ParentElement as _, WeakEntity, Window};
use look::{ButtonKind, ControlSize};
use protocol::client::sidebar::{Edit, Icon, SectionId};
use protocol::model::{Title, TitleError};

use super::heading::symbol;
use crate::app::AppView;

pub(in super::super) fn add(app: &WeakEntity<AppView>, window: &mut Window, cx: &mut App) {
    edit(app, None, window, cx);
}

pub(super) fn menu(
    id: &SectionId,
    cx: &Context<AppView>,
) -> impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + 'static {
    let (id, app) = (id.clone(), cx.weak_entity());
    move |menu, _, _| {
        let (edited, editor) = (id.clone(), app.clone());
        let (target, remover) = (id.clone(), app.clone());
        menu.row(look::menu_row("Edit section…").icon(Lucide::Pencil).on_choose(move |window, cx| {
            edit(&editor, Some(&edited), window, cx);
        }))
        .row(look::menu_row("Remove section…").icon(Lucide::Trash).removes().on_choose(move |window, cx| {
            remove(&remover, &target, window, cx);
        }))
    }
}

fn details(app: &WeakEntity<AppView>, id: &SectionId, cx: &App) -> Option<(String, Option<Icon>)> {
    let app = app.upgrade()?;
    let section = app.read(cx).sidebar.sections.sections.iter().find(|section| &section.id == id)?;
    Some((section.name.clone(), section.icon.filter(|icon| symbol(*icon).is_some())))
}

fn edit(app: &WeakEntity<AppView>, id: Option<&SectionId>, window: &mut Window, cx: &mut App) {
    let (title, confirm, name, icon) = match id {
        Some(id) => {
            let Some((name, icon)) = details(app, id, cx) else { return };
            ("Edit section", "Save", name, icon)
        }
        None => ("Add section", "Add section", String::new(), None),
    };
    let input = cx.new(|cx| InputState::new(window, cx).placeholder("Section name").default_value(name));
    let (app, id, field) = (app.clone(), id.cloned(), input.clone());
    let choice = Rc::new(Cell::new(icon));
    look::open_dialog(window, cx, move |_, cx| {
        let valid = Title::typed(&field.read(cx).value());
        let dialog = look::dialog(title);
        let dialog = match valid {
            Err(TitleError::TooLong { most }) => {
                dialog.lead(format!("Use up to {most} characters for the section name."))
            }
            Ok(_) | Err(TitleError::Empty) => dialog,
        };
        let (app, id, name, icon) = (app.clone(), id.clone(), field.clone(), choice.clone());
        dialog
            .child(
                look::field("section-name", &field, look::FieldKind::Boxed, ControlSize::Large)
                    .accessibility_label("Section name"),
            )
            .child(icons(&choice))
            .closes(cancel())
            .confirms(
                look::button("section-confirm", ButtonKind::Main, ControlSize::Large, confirm).off(valid.is_err()),
            )
            .on_confirm(move |_, cx| {
                let Some(edit) = named(id.clone(), &name.read(cx).value(), icon.get()) else { return false };
                let _ = app.update(cx, |app, cx| app.edit_sidebar(edit, cx));
                true
            })
    });
    input.update(cx, |input, cx| {
        input.select_all(window, cx);
        input.focus(window, cx);
    });
}

fn named(id: Option<SectionId>, text: &str, icon: Option<Icon>) -> Option<Edit> {
    let name = Title::typed(text).ok()?.to_string();
    Some(match id {
        Some(id) => Edit::Rename { id, name, icon },
        None => Edit::Create { name, icon },
    })
}

fn icons(choice: &Rc<Cell<Option<Icon>>>) -> look::Switch {
    let choose = |icon| {
        let choice = choice.clone();
        move |window: &mut Window, _: &mut App| {
            choice.set(icon);
            window.refresh();
        }
    };
    let mut icons = look::switch(look::SwitchKind::Tracked).words(
        "section-icon-none",
        "No icon",
        choice.get().is_none(),
        choose(None),
    );
    for (icon, id, label) in [
        (Icon::Route, "section-icon-route", "Route"),
        (Icon::ListChecks, "section-icon-list-checks", "Checklist"),
        (Icon::Star, "section-icon-star", "Star"),
        (Icon::Flag, "section-icon-flag", "Flag"),
        (Icon::Bookmark, "section-icon-bookmark", "Bookmark"),
    ] {
        if let Some(symbol) = symbol(icon) {
            icons = icons.icon(id, symbol, label, choice.get() == Some(icon), choose(Some(icon)));
        }
    }
    icons
}

fn cancel() -> look::Button {
    look::button("section-cancel", ButtonKind::Edged, ControlSize::Large, "Cancel")
}

fn remove(app: &WeakEntity<AppView>, id: &SectionId, window: &mut Window, cx: &mut App) {
    let Some((name, _)) = details(app, id, cx) else { return };
    let (app, id) = (app.clone(), id.clone());
    look::open_dialog(window, cx, move |_, _| {
        let (app, id) = (app.clone(), id.clone());
        look::dialog(format!("Remove “{name}”?"))
            .lead("Its workspaces will return to Unsorted.")
            .careful()
            .closes(cancel())
            .confirms(look::button("remove-section-confirm", ButtonKind::Removes, ControlSize::Large, "Remove section"))
            .on_confirm(move |_, cx| {
                let _ = app.update(cx, |app, cx| app.edit_sidebar(Edit::Remove { id: id.clone() }, cx));
                true
            })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_and_editing_save_the_chosen_icon_or_clear_it() {
        let id = SectionId::from("routes");
        let name = String::from("New routes");

        assert_eq!(
            named(None, "  New routes ", Some(Icon::Route)),
            Some(Edit::Create { name: name.clone(), icon: Some(Icon::Route) })
        );
        assert_eq!(named(Some(id.clone()), "New routes", None), Some(Edit::Rename { id, name, icon: None }));
        assert_eq!(named(None, "  ", Some(Icon::Flag)), None);
    }
}
