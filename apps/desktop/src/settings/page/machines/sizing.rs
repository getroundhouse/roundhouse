//! A project's sizes belong to its named provider. Choosing the provider default keeps the sizes for later.
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{Anchor, App, AppContext as _, Div, Entity, ParentElement as _, Styled as _, Window, div};
use look::{ButtonKind, ControlSize, FieldKind, Space, Type, Typeset as _};
use protocol::client::machines::MachineChange;
use protocol::provider::{Feature, Size};

use super::Machine;

impl Machine {
    pub(super) fn size(&self, cx: &App) -> Div {
        let machine = self.clone();
        let button = look::button("size", ButtonKind::Outlined, ControlSize::Regular, label(self.saved.size))
            .off(self.busy(cx) || self.image_changed(cx))
            .menu(Anchor::TopRight, move |mut menu, _, _| {
                let mut sizes = machine.saved.sizes.clone();
                if let Some(active) = machine.saved.size
                    && !sizes.contains(&active)
                {
                    sizes.push(active);
                }
                for size in std::iter::once(None).chain(sizes.into_iter().map(Some)) {
                    let item = look::menu_row(label(size)).chosen(size == machine.saved.size);
                    let machine = machine.clone();
                    menu = menu.row(item.on_choose(move |_, cx| machine.choose_size(size, cx)));
                }
                let machine = machine.clone();
                menu.separator().row(look::menu_row("Add size…").on_choose(move |window, cx| {
                    machine.add_size(window, cx);
                }))
            });
        h_flex()
            .gap(Space::Medium)
            .child(div().text_color(look::colors(cx).text_muted).child("Workspace size"))
            .child(button)
    }

    fn choose_size(&self, size: Option<Size>, cx: &mut App) {
        let mut settings = self.saved.clone();
        if size == settings.size {
            return;
        }
        for requested in [settings.size, size].into_iter().flatten() {
            if !settings.sizes.contains(&requested) {
                settings.sizes.push(requested);
            }
        }
        settings.size = size;
        self.change(MachineChange::Save { settings }, cx);
    }

    fn add_size(&self, window: &mut Window, cx: &mut App) {
        let cpus = cx.new(|cx| InputState::new(window, cx));
        let memory = cx.new(|cx| InputState::new(window, cx));
        let focus = cpus.clone();
        let machine = self.clone();
        let images = self.host.offers(&self.name, Feature::BaseImages);
        let effect =
            if images { "This starts a new base image build." } else { "Existing workspaces keep their size." };
        let lead = format!("Set the default for new {} workspaces on {}. {effect}", self.host.project.name, self.name);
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
            let action = if !images {
                "Add size"
            } else if machine.builds().next().is_none() {
                "Add and build"
            } else {
                "Add and rebuild"
            };
            let valid = size.is_some() && error.is_none() && !machine.busy(cx);
            look::dialog("Add workspace size")
                .lead(lead.clone())
                .child(fields)
                .children(error.map(|message| div().text_color(look::colors(cx).warning).child(message)))
                .closes(look::button("size-cancel", ButtonKind::Edged, ControlSize::Large, "Cancel"))
                .confirms(look::button("size-add", ButtonKind::Main, ControlSize::Large, action).off(!valid))
                .on_confirm(move |_, cx| {
                    if valid {
                        machine.choose_size(size, cx);
                    }
                    valid
                })
        });
        focus.update(cx, |input, cx| input.focus(window, cx));
    }
}

fn field(id: &'static str, title: &'static str, input: &Entity<InputState>, window: &Window) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap(Space::Small)
        .child(div().typeset(Type::Body, window).child(title))
        .child(look::field(id, input, FieldKind::Boxed, ControlSize::Large).accessibility_label(title))
}

fn label(size: Option<Size>) -> String {
    let Some(size) = size else { return "Provider default".into() };
    let unit = if size.cpus == 1 { "CPU" } else { "CPUs" };
    let gib = format!("{:.3}", f64::from(size.memory_mib) / 1024.0);
    let gib = gib.trim_end_matches('0').trim_end_matches('.');
    format!("{} {unit}  ·  {gib} GiB", size.cpus)
}

fn requested(cpus: &str, memory: &str) -> Option<Size> {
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
