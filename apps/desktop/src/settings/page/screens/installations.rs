use gpui_kit::component::v_flex;
use gpui_kit::{Anchor, App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{Lined as _, NoteKind, Space};
use protocol::model::AgentKind;
pub use protocol::model::CliSource as Cli;

use super::super::{layout, rows};
use super::{Connections, ProviderAction, ProviderPage};

pub struct Installation {
    pub agent: AgentKind,
    pub name: String,
    pub choice: Cli,
    pub managed_version: Option<String>,
    pub system_path: Option<String>,
}

impl Installation {
    fn description(&self, hub: &str) -> String {
        let version = |v: &String| format!("Version {v}");
        match self.choice {
            Cli::Managed => self.managed_version.as_ref().map_or_else(|| "Supplied by Roundhouse".into(), version),
            Cli::System => self
                .system_path
                .clone()
                .unwrap_or_else(|| format!("{} wasn’t found on {hub}. Install it or choose Managed.", self.name)),
            Cli::Unknown => "Update Roundhouse to manage this installation.".into(),
        }
    }
}

impl Connections<'_> {
    pub(super) fn installations(&self, window: &mut Window, cx: &mut App) -> Div {
        let hint = format!(
            "Each project on {} uses these CLIs for new local launches. Running agents keep their versions.",
            self.hub
        );
        let mut list = v_flex().line_over(cx);
        for item in self.installations {
            list = list.child(rows::preference(
                item.name.clone().into(),
                item.description(self.hub),
                self.cli_picker(item, window, cx),
                item.system_path.is_none() && item.choice == Cli::System,
                window,
                cx,
            ));
        }
        v_flex()
            .child(div().pb(Space::Large).max_w(layout::HELP).text_color(look::colors(cx).text_muted).child(hint))
            .child(list)
    }

    fn cli_picker(&self, item: &Installation, window: &mut Window, cx: &mut App) -> look::MenuButton {
        let (agent, choice) = (item.agent, item.choice);
        let managed =
            item.managed_version.as_ref().map_or_else(|| "Roundhouse".into(), |v| format!("Roundhouse · {v}"));
        let missing = item.system_path.is_none();
        let path = item.system_path.clone().unwrap_or_else(|| format!("Not found on {}", self.hub));
        let selected = match choice {
            Cli::Managed => "Managed",
            Cli::System => "System",
            Cli::Unknown => "Unknown",
        };
        let handle = self.handle.clone();
        let id = format!("cli-{}", agent.as_str());
        let mut picker = look::button(id.clone(), look::ButtonKind::Outlined, look::ControlSize::Regular, selected)
            .accessibility_label(format!("{} installation, {selected}", item.name))
            .width(px(132.0))
            .off(self.disabled);
        if !self.disabled && self.selected == &ProviderPage::Installations(Some(agent)) {
            // The link from Agents targets this picker once, leaving later Tab presses alone.
            let target = window.use_keyed_state(id, cx, |window, cx| {
                let focus = cx.focus_handle();
                let picker = focus.clone();
                window.defer(cx, move |window, cx| picker.focus(window, cx));
                focus
            });
            picker = picker.track_focus(target.read(cx));
        }
        picker.menu(Anchor::TopRight, move |menu, _, _| {
            let row = |label: &'static str, source, note: String| {
                let handle = handle.clone();
                look::menu_row(label)
                    .chosen(choice == source)
                    .note(note, NoteKind::Detail)
                    .off(source == Cli::System && missing)
                    .on_choose(move |window, cx| {
                        if choice != source {
                            handle(ProviderAction::ChooseCli(agent, source), window, cx);
                        }
                    })
            };
            menu.width(px(318.0)).row(row("Managed", Cli::Managed, managed.clone())).row(row(
                "System",
                Cli::System,
                path.clone(),
            ))
        })
    }
}
