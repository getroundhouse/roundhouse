//! A project follows the provider, picks one of its named sizes, or keeps a private custom size.
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{Anchor, App, AppContext as _, Div, Entity, ParentElement as _, Styled as _, Window, div};
use look::{ButtonKind, ControlSize, FieldKind, Space, Type, Typeset as _};
use protocol::client::machines::MachineChange;
use protocol::model::ConfiguredProvider;
use protocol::provider::Size;

use super::super::provider_rows;
use super::Machine;

impl Machine {
    pub(super) fn size(&self, provider: &ConfiguredProvider, window: &Window, cx: &App) -> Div {
        let machine = self.clone();
        let profile = provider.settings.clone().unwrap_or_default();
        let current = self.saved.preset.as_ref().or(profile.default_size.as_ref());
        let resolved = profile.size(self.saved.preset.as_deref());
        let choice = if let Some(size) = self.saved.size {
            format!("Custom  ·  {}", label(Some(size)))
        } else {
            self.saved.preset.clone().unwrap_or_else(|| "Use provider default".to_owned())
        };
        let note = match (current, resolved) {
            (Some(name), Some(size)) if self.saved.size.is_none() => format!("{name}  ·  {}", label(Some(size))),
            _ => format!("Applies to new {} workspaces on {}.", self.host.project.name, provider.label()),
        };
        let button = provider_rows::select("size", choice).off(self.busy(cx) || self.image_changed(cx)).menu(
            Anchor::TopRight,
            move |mut menu, _, _| {
                let saved = &machine.saved;
                let mut follow =
                    look::menu_row("Use provider default").chosen(saved.size.is_none() && saved.preset.is_none());
                if let Some(name) = &profile.default_size {
                    follow = follow.note(name.clone(), look::NoteKind::Detail);
                }
                let m = machine.clone();
                menu = menu.row(follow.on_choose(move |_, cx| m.choose_size(None, None, cx)));
                let mut presets = profile.sizes.iter().collect::<Vec<_>>();
                presets.sort_by_key(|(_, size)| (size.cpus, size.memory_mib));
                if !presets.is_empty() {
                    menu = menu.separator();
                }
                for (name, size) in presets {
                    let m = machine.clone();
                    let choice = name.clone();
                    menu = menu.row(
                        look::menu_row(name.clone())
                            .note(label(Some(*size)), look::NoteKind::Detail)
                            .chosen(saved.preset.as_ref() == Some(name))
                            .on_choose(move |_, cx| m.choose_size(None, Some(choice.clone()), cx)),
                    );
                }
                if !saved.sizes.is_empty() {
                    menu = menu.separator().label("This project");
                }
                for size in saved.sizes.iter().copied() {
                    let m = machine.clone();
                    menu = menu.row(
                        look::menu_row(label(Some(size)))
                            .chosen(saved.size == Some(size))
                            .on_choose(move |_, cx| m.choose_size(Some(size), None, cx)),
                    );
                }
                let machine = machine.clone();
                menu.separator()
                    .row(look::menu_row("Custom size…").on_choose(move |window, cx| machine.add_size(window, cx)))
            },
        );
        provider_rows::setting("Workspace size", note, button, window, cx)
    }

    fn choose_size(&self, size: Option<Size>, preset: Option<String>, cx: &mut App) {
        let mut settings = self.saved.clone();
        if size == settings.size && preset == settings.preset {
            return;
        }
        for requested in [settings.size, size].into_iter().flatten() {
            if !settings.sizes.contains(&requested) {
                settings.sizes.push(requested);
            }
        }
        settings.size = size;
        settings.preset = preset;
        self.change(MachineChange::Save { settings }, cx);
    }

    fn add_size(&self, window: &mut Window, cx: &mut App) {
        let cpus = cx.new(|cx| InputState::new(window, cx));
        let memory = cx.new(|cx| InputState::new(window, cx));
        let focus = cpus.clone();
        let machine = self.clone();
        let name = self
            .host
            .records
            .providers()
            .iter()
            .find(|p| p.name == self.name)
            .map_or(self.name.as_str(), ConfiguredProvider::label);
        let lead = format!(
            "Only new {} workspaces on {name} will use this size. Existing workspaces keep their size.",
            self.host.project.name
        );
        look::open_dialog(window, cx, move |window, cx| {
            let machine = machine.clone();
            let count = cpus.read(cx).value();
            let gib = memory.read(cx).value();
            let size = requested(&count, &gib);
            let mut error = None;
            if !count.trim().is_empty() && !gib.trim().is_empty() && size.is_none() {
                error = Some("Enter a positive whole CPU count and at least 1 MiB of memory in GiB.");
            } else if size.is_some_and(|s| machine.saved.sizes.contains(&s) || machine.saved.size == Some(s)) {
                error = Some("This size is already in the menu.");
            }
            let fields = h_flex()
                .w_full()
                .gap(Space::Large)
                .child(field("size-cpus", "CPUs", &cpus, window))
                .child(field("size-memory", "Memory (GiB)", &memory, window));
            let valid = size.is_some() && error.is_none() && !machine.busy(cx);
            look::dialog("Custom size")
                .lead(lead.clone())
                .child(fields)
                .children(error.map(|message| div().text_color(look::colors(cx).warning).child(message)))
                .closes(look::button("size-cancel", ButtonKind::Edged, ControlSize::Large, "Cancel"))
                .confirms(look::button("size-add", ButtonKind::Main, ControlSize::Large, "Use size").off(!valid))
                .on_confirm(move |_, cx| {
                    if valid {
                        machine.choose_size(size, None, cx);
                    }
                    valid
                })
        });
        focus.update(cx, |input, cx| input.focus(window, cx));
    }
}

pub(in super::super) fn field(
    id: &'static str,
    title: &'static str,
    input: &Entity<InputState>,
    window: &Window,
) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap(Space::Small)
        .child(div().typeset(Type::Body, window).child(title))
        .child(look::field(id, input, FieldKind::Boxed, ControlSize::Large).accessibility_label(title))
}

pub(in super::super) fn label(size: Option<Size>) -> String {
    let Some(size) = size else { return "Provider default".into() };
    let unit = if size.cpus == 1 { "CPU" } else { "CPUs" };
    format!("{} {unit}  ·  {}", size.cpus, memory(size))
}

pub(in super::super) fn memory(size: Size) -> String {
    let gib = format!("{:.3}", f64::from(size.memory_mib) / 1024.0);
    let gib = gib.trim_end_matches('0').trim_end_matches('.');
    format!("{gib} GiB")
}

pub(in super::super) fn requested(cpus: &str, memory: &str) -> Option<Size> {
    let cpus = cpus.trim().parse::<u32>().ok()?;
    let memory = memory.trim();
    if cpus == 0 || !memory.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let mib = memory.parse::<f64>().ok()? * 1024.0;
    if !(1.0..=f64::from(u32::MAX)).contains(&mib) {
        return None;
    }
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "range checked above")]
    let memory_mib = mib.round() as u32;
    Some(Size { cpus, memory_mib })
}
