use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{Anchor, App, AppContext as _, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{ButtonKind, ControlSize, Lined as _, Space, Type, Typeset as _};
use protocol::model::ConfiguredProvider;

use super::super::machines::sizing;
use super::management::Editor;
use super::provider_rows;

impl Editor {
    pub(super) fn sizes(&self, p: &ConfiguredProvider, window: &Window, cx: &App) -> Div {
        let (editor, provider) = (self.clone(), p.clone());
        let colors = look::colors(cx);
        let header = h_flex()
            .gap(Space::Medium)
            .child(
                div()
                    .flex_1()
                    .text_color(colors.text_muted)
                    .child(format!("Saved sizes are available to every project using {}.", p.label())),
            )
            .child(
                look::button("add-size", ButtonKind::Outlined, ControlSize::Regular, "Add size")
                    .icon(Lucide::Plus)
                    .off(p.settings.is_none() || self.disabled(cx))
                    .on_click(move |_, window, cx| editor.edit_size(&provider, None, window, cx)),
            );
        let mut table = v_flex().child(
            h_flex()
                .typeset(Type::Detail, window)
                .text_color(colors.text_muted)
                .pb(Space::Small)
                .line_under(cx)
                .child(div().flex_1().child("Name"))
                .child(div().w(px(94.0)).child("CPUs"))
                .child(div().w(px(142.0)).child("Memory")),
        );
        let profile = p.settings.clone().unwrap_or_default();
        let mut sizes = profile.sizes.iter().collect::<Vec<_>>();
        sizes.sort_by_key(|(_, size)| (size.cpus, size.memory_mib));
        for (name, size) in sizes {
            table = table.child(
                h_flex()
                    .line_under(cx)
                    .py(Space::Medium)
                    .child(div().flex_1().min_w_0().truncate().emphasis().child(name.clone()))
                    .child(div().w(px(94.0)).child(size.cpus.to_string()))
                    .child(div().w(px(114.0)).child(sizing::memory(*size)))
                    .child(self.size_actions(p, name, cx)),
            );
        }
        if profile.sizes.is_empty() {
            table = table.child(look::nothing_to_show("No saved sizes"));
        }
        let default = self.default_size(p, window, cx);
        v_flex().gap(Space::XLarge).child(default).child(v_flex().gap(Space::Large).child(header).child(table))
    }

    fn default_size(&self, p: &ConfiguredProvider, window: &Window, cx: &App) -> Div {
        let (editor, provider) = (self.clone(), p.clone());
        let settings = p.settings.clone().unwrap_or_default();
        let label = settings.default_size.clone().unwrap_or_else(|| "Provider default".into());
        let button = provider_rows::select("default-size", label)
            .off(self.disabled(cx) || settings.sizes.is_empty())
            .menu(Anchor::TopRight, move |mut menu, _, _| {
                for key in std::iter::once(None).chain(settings.sizes.keys().cloned().map(Some)) {
                    let mut item = look::menu_row(key.clone().unwrap_or_else(|| "Provider default".into()))
                        .chosen(settings.default_size == key);
                    if let Some(size) = key.as_ref().and_then(|name| settings.sizes.get(name)) {
                        item = item.note(sizing::label(Some(*size)), look::NoteKind::Detail);
                    }
                    let (editor, p, mut profile) = (editor.clone(), provider.clone(), settings.clone());
                    profile.default_size = key;
                    menu = menu.row(item.on_choose(move |_, cx| editor.save(&p, profile.clone(), cx)));
                }
                menu
            });
        provider_rows::setting(
            "Default size",
            "Projects can choose a different size for new workspaces.",
            button,
            window,
            cx,
        )
    }

    fn size_actions(&self, p: &ConfiguredProvider, name: &str, cx: &App) -> look::MenuButton {
        let (editor, p, name) = (self.clone(), p.clone(), name.to_owned());
        look::icon_button(format!("size-{name}"), ButtonKind::Quiet, ControlSize::Regular, Lucide::Ellipsis)
            .tooltip("Size actions")
            .off(self.disabled(cx))
            .menu(Anchor::TopRight, move |menu, _, _| {
                let (edit, p1, key) = (editor.clone(), p.clone(), name.clone());
                let (remove, p2, mut profile) = (editor.clone(), p.clone(), p.settings.clone().unwrap_or_default());
                profile.sizes.remove(&name);
                let in_use =
                    profile.default_size.as_ref() == Some(&name)
                        || editor.records.projects().iter().any(|project| {
                            project.machines.get(&p.name).and_then(|m| m.preset.as_ref()) == Some(&name)
                        });
                menu.row(
                    look::menu_row("Edit size…")
                        .on_choose(move |window, cx| edit.edit_size(&p1, Some(&key), window, cx)),
                )
                .row(
                    look::menu_row("Remove size")
                        .removes()
                        .off(in_use)
                        .on_choose(move |_, cx| remove.save(&p2, profile.clone(), cx)),
                )
            })
    }

    fn edit_size(&self, p: &ConfiguredProvider, key: Option<&str>, window: &mut Window, cx: &mut App) {
        let editing = key.is_some();
        let profile = p.settings.clone().unwrap_or_default();
        let previous = key.and_then(|key| profile.sizes.get(key));
        let name = cx.new(|cx| InputState::new(window, cx).default_value(key.unwrap_or_default().to_owned()));
        let cpus =
            cx.new(|cx| InputState::new(window, cx).default_value(previous.map_or_default(|s| s.cpus.to_string())));
        let memory = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(previous.map_or_default(|s| sizing::memory(*s).trim_end_matches(" GiB").to_owned()))
        });
        let focus = if editing { cpus.clone() } else { name.clone() };
        let (editor, p) = (self.clone(), p.clone());
        look::open_dialog(window, cx, move |window, cx| {
            let label = name.read(cx).value().trim().to_string();
            let size = sizing::requested(&cpus.read(cx).value(), &memory.read(cx).value());
            let taken = !editing && profile.sizes.keys().any(|n| n.eq_ignore_ascii_case(&label));
            let valid = !label.is_empty() && !taken && size.is_some();
            let values = h_flex()
                .gap(Space::Large)
                .child(sizing::field("size-cpus", "CPUs", &cpus, window))
                .child(sizing::field("size-memory", "Memory (GiB)", &memory, window));
            let fields = v_flex()
                .gap(Space::Medium)
                .children((!editing).then(|| sizing::field("size-name", "Name", &name, window)))
                .children(
                    taken
                        .then(|| div().text_color(look::colors(cx).warning).child("That size name is already in use.")),
                )
                .child(values);
            let (editor, p, profile) = (editor.clone(), p.clone(), profile.clone());
            let title = if editing { format!("Edit {label}") } else { "Add size".into() };
            let note = size_note(editing, &label, &p);
            look::dialog(title)
                .lead(note)
                .child(fields)
                .closes(look::button("size-cancel", ButtonKind::Quiet, ControlSize::Large, "Cancel"))
                .confirms(
                    look::button(
                        "size-add",
                        ButtonKind::Main,
                        ControlSize::Large,
                        if editing { "Save" } else { "Add size" },
                    )
                    .off(!valid),
                )
                .on_confirm(move |_, cx| {
                    if valid && let Some(size) = size {
                        let mut profile = profile.clone();
                        profile.sizes.insert(label.clone(), size);
                        editor.save(&p, profile, cx);
                    }
                    valid
                })
        });
        focus.update(cx, |input, cx| input.focus(window, cx));
    }
}
fn size_note(editing: bool, label: &str, p: &ConfiguredProvider) -> String {
    if editing {
        format!("New workspaces in every project using {label} will use these values.")
    } else {
        format!("Every project using {} can choose this size. Defaults stay the same.", p.label())
    }
}
