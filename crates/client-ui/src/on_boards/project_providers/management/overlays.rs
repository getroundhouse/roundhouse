use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{ButtonKind, Dialog, Menu, NoteKind, Space, menu_row};

use super::{ProviderView as P, View, button, input};

impl View {
    pub(super) fn overlay(self, window: &mut Window, cx: &mut App) -> Option<Div> {
        let page = self.page;
        let (right, top) = match page {
            P::Availability => (155.0, 353.0),
            P::HubDefault => (155.0, 161.0),
            P::Default => (45.0, 161.0),
            P::Size => (45.0, 259.0),
            P::Remove | P::Custom | P::SaveSize => {
                let form = if page == P::Remove { remove() } else { size(page, window, cx) };
                return Some(
                    h_flex()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .bg(look::colors(cx).dim())
                        .justify_center()
                        .child((self.dialog)(form, window, cx)),
                );
            }
            P::Hub
            | P::Shared
            | P::Connection
            | P::Sizes
            | P::Saved
            | P::Kind
            | P::Add
            | P::Denied
            | P::Tested
            | P::Account
            | P::Setup
            | P::Dedicated
            | P::Other
            | P::Image
            | P::Larger
            | P::Resized
            | P::History
            | P::Scripts
            | P::Local => return None,
        };
        let popup = (self.menu)(window, cx, Box::new(move |menu, _, _| options(page, menu)));
        Some(div().absolute().right(px(right)).top(px(top)).child(popup))
    }
}

fn options(page: P, menu: Menu) -> Menu {
    if page == P::Availability {
        menu.row(menu_row("All projects").chosen(true))
            .separator()
            .label("One project")
            .row(menu_row("roundhouse"))
            .row(menu_row("timetable"))
            .row(menu_row("dispatch"))
    } else if page == P::HubDefault {
        menu.row(menu_row("Linux sandbox").chosen(true)).row(menu_row("Local")).row(menu_row("Build farm"))
    } else if page == P::Default {
        menu.row(menu_row("Use hub default").chosen(true).note("Linux sandbox", NoteKind::Detail))
            .separator()
            .row(menu_row("Linux sandbox"))
            .row(menu_row("Local"))
            .row(menu_row("Build farm"))
            .row(menu_row("Release builds"))
    } else {
        menu.row(menu_row("Use provider default").chosen(true).note("Standard", NoteKind::Detail))
            .separator()
            .row(menu_row("Small").note("2 CPUs  ·  4 GiB", NoteKind::Detail))
            .row(menu_row("Standard").note("4 CPUs  ·  8 GiB", NoteKind::Detail))
            .row(menu_row("Build").note("6 CPUs  ·  12 GiB", NoteKind::Detail))
            .row(menu_row("Large").note("8 CPUs  ·  16 GiB", NoteKind::Detail))
            .separator()
            .row(menu_row("Custom size…"))
    }
}

fn remove() -> Dialog {
    look::dialog("Remove Release builds?")
        .lead("This deletes the scripts and size settings saved for this connection across all projects. Projects that use it as their default will use the hub default.")
        .closes(button("cancel", ButtonKind::Quiet, "Cancel"))
        .confirms(button("confirm", ButtonKind::Removes, "Remove provider"))
}

fn size(page: P, window: &mut Window, cx: &mut App) -> Dialog {
    let mut fields = v_flex().gap(Space::Large);
    let (title, note, action) = if page == P::SaveSize {
        fields = fields.child(v_flex().gap(Space::Small).child("Name").child(input("name", "Build", window, cx)));
        (
            "Add size",
            "Every project using Linux sandbox will be able to choose this size. Defaults stay the same.",
            "Add size",
        )
    } else {
        (
            "Custom size",
            "Only new roundhouse workspaces on Linux sandbox will use this size. They’ll use the same base image.",
            "Use size",
        )
    };
    let mut values = h_flex().gap(Space::Large);
    for (label, value) in [("CPUs", "6"), ("Memory (GiB)", if page == P::SaveSize { "12" } else { "10" })] {
        values = values
            .child(v_flex().flex_1().min_w_0().gap(Space::Small).child(label).child(input(label, value, window, cx)));
    }
    look::dialog(title)
        .lead(note)
        .child(fields.child(values))
        .closes(button("cancel", ButtonKind::Quiet, "Cancel"))
        .confirms(button("confirm", ButtonKind::Main, action))
}
