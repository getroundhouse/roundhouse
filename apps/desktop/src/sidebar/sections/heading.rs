use client_ui::sidebar::{Folds, GroupHeading};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{Hand as _, RightClickMenu as _};
use protocol::client::sidebar::Icon as Chosen;

use super::super::{drag, plus};
use super::{dialogs, dragging};
use crate::app::AppView;

pub(in super::super) fn row(
    app: &AppView,
    index: usize,
    fold: Folds,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let section = &app.sidebar.sections.sections[index];
    let id = &section.id;
    let editable = app.sidebar.editable;
    let toggled = id.clone();
    let heading = GroupHeading {
        id: format!("section-{id}").into(),
        name: section.name.clone().into(),
        icon: section.icon.and_then(symbol).map(Icon::new),
        attention: app.sidebar.counts[index].attention,
        fold: Some(fold),
    };
    let available = editable && !app.records().projects().is_empty();
    let new_in = id.clone();
    let button = ElementId::Name(format!("new-in-section-{id}").into());
    let row = plus::heading(heading, button, window, cx, |button, cx| {
        button
            .tooltip("New workspace")
            .accessibility_label(format!("New workspace in {}", section.name))
            .off(!available)
            .keeps_its_press()
            .on_click(cx.listener(move |app, _, window, cx| app.new_in_section(new_in.clone(), window, cx)))
    })
    .when(editable, |row| drag::heading(row, drag::Dragged::Section(id.clone()), cx))
    .hand_while(!editable)
    .on_click(cx.listener(move |app, _, _, cx| app.toggle_section(toggled.clone(), cx)))
    .test_support();
    if !editable {
        return row.into_any_element();
    }
    let element = div()
        .id(ElementId::Name(format!("section-menu-{id}").into()))
        .w_full()
        .child(row)
        .right_click_menu(dialogs::menu(id, cx), window)
        .into_any_element();
    dragging::drop_target(element, Some(id.clone()), cx)
}

pub(super) fn symbol(icon: Chosen) -> Option<Lucide> {
    Some(match icon {
        Chosen::Route => Lucide::Route,
        Chosen::ListChecks => Lucide::ListChecks,
        Chosen::Star => Lucide::Star,
        Chosen::Flag => Lucide::Flag,
        Chosen::Bookmark => Lucide::Bookmark,
        Chosen::Unknown => return None,
    })
}
