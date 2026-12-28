use gpui_kit::component::v_flex;
use gpui_kit::{Anchor, App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{Lined as _, Space};
use protocol::model::{Account, AgentKind};

use super::accounts::List;
use super::{AgentAction, AgentPage, Agents, layout, navigation, rows};

#[derive(Clone, Copy)]
struct SwitchRow {
    id: &'static str,
    title: &'static str,
    note: &'static str,
    enabled: bool,
    action: fn(bool) -> AgentAction,
}

impl List<'_> {
    fn default_account(&self) -> Option<&Account> {
        self.hub.iter().copied().find(|a| self.is_default(a))
    }

    fn switches(&self) -> impl Iterator<Item = SwitchRow> + use<> {
        let credit_models = self.credit_models.map(|enabled| SwitchRow {
            id: "credit-models",
            title: "Use models that need usage credits",
            note: "Claude Pro runs some models, such as Fable, only on usage credits. Each turn with one spends them without asking.",
            enabled,
            action: AgentAction::CreditModels,
        });
        let skip_checks = self.skip_checks.map(|enabled| SwitchRow {
            id: "skip-checks",
            title: "Skip Claude’s safety checks",
            note: "With full access, Claude can run commands it flags as potentially destructive without asking.",
            enabled,
            action: AgentAction::SkipChecks,
        });
        let codex_apps = self.codex_apps.map(|enabled| SwitchRow {
            id: "codex-apps",
            title: "Allow Codex apps",
            note: "Let Codex chats on a machine login use ChatGPT’s hosted apps. In full access, Codex calls them without asking. Takes effect on the next start.",
            enabled,
            action: AgentAction::CodexApps,
        });
        [credit_models, skip_checks, codex_apps].into_iter().flatten()
    }

    fn label(&self, view: &Agents<'_>) -> (String, bool) {
        match self.default {
            Some(d) if d.automatic => ("Automatic".into(), false),
            Some(_) => self.default_account().map_or_else(
                || ("Loading account…".into(), false),
                |a| (crate::names::called(view.records, a), !a.works_for(view.agent, view.now_ms)),
            ),
            None => ("Machine login".into(), false),
        }
    }
}

impl Agents<'_> {
    pub(super) fn preferences_row(&self, list: &List<'_>, window: &Window, cx: &App) -> look::ListRow {
        let (label, blocked) = list.label(self);
        let summary = if blocked {
            format!("Default unavailable · {label}")
        } else if list.default.is_none() {
            "New chats use the machine login".into()
        } else if list.default.is_some_and(|d| d.automatic) {
            "New chats · Automatic".into()
        } else if self.agent == AgentKind::Codex && list.beside() {
            format!("Default · {label}")
        } else {
            format!("New chats use {label}")
        };
        navigation::settings(
            &format!("{} settings", list.agent.name),
            &summary,
            list.beside(),
            self.page == &AgentPage::Settings,
            self.open(AgentPage::Settings),
            window,
            cx,
        )
    }

    pub(super) fn preferences(&self, list: &List<'_>, window: &Window, cx: &App) -> Div {
        let title = v_flex()
            .gap(Space::Small)
            .child(layout::title(format!("{} settings", list.agent.name), window).flex_none())
            .child(div().text_color(look::colors(cx).text_muted).child("Applies to every project on this hub."));
        let mut fields = v_flex().line_over(cx);
        if !list.hub.is_empty() {
            let (label, blocked) = list.label(self);
            let note = if blocked {
                format!(
                    "Renew {label} to resume its chats. To start new {} chats, renew it or choose another default.",
                    list.agent.name
                )
            } else if list.default.is_some_and(|d| d.automatic) {
                format!(
                    "For each new {} chat, the hub weighs usage left after reserves, reset times and active chats.",
                    list.agent.name
                )
            } else {
                "New chats use this account. Existing chats keep theirs.".into()
            };
            fields = fields.child(rows::preference(
                "Default account".into(),
                note,
                self.picker(list, label),
                blocked,
                window,
                cx,
            ));
        }
        for row in list.switches() {
            fields = fields.child(self.switch(row, window, cx));
        }
        v_flex().gap(Space::XLarge).child(title).child(fields)
    }

    fn switch(&self, row: SwitchRow, window: &Window, cx: &App) -> Div {
        let handle = self.handle.clone();
        let action = row.action;
        let control = look::toggle(row.id, row.enabled)
            .accessibility_label(row.title)
            .off(self.disabled)
            .on_flip(move |on, window, cx| handle(action(*on), window, cx));
        rows::setting(row.title, row.note, control, window, cx)
    }

    fn picker(&self, list: &List<'_>, label: String) -> impl gpui_kit::IntoElement + use<> {
        let accounts = list
            .hub
            .iter()
            .filter(|a| a.works_for(self.agent, self.now_ms))
            .map(|a| {
                let note = crate::limits::week_left(self.limits, a, self.now_ms).map(|v| format!("{v} left"));
                (a.id.clone(), crate::names::called(self.records, a), list.is_default(a), note)
            })
            .collect::<Vec<_>>();
        let automatic = list.default.is_some_and(|d| d.automatic);
        let claude = self.agent == AgentKind::Claude;
        let handle = self.handle.clone();
        look::button(
            format!("account-default-{}", self.agent.as_str()),
            look::ButtonKind::Outlined,
            look::ControlSize::Regular,
            label,
        )
        .width(if claude { px(176.0) } else { px(216.0) })
        .off(self.disabled || accounts.is_empty())
        .menu(Anchor::TopRight, move |menu, _, _| {
            let mut menu = menu.width(px(240.0));
            if claude {
                let handle = handle.clone();
                let row = look::menu_row("Automatic")
                    .note("Most to spare", look::NoteKind::Detail)
                    .chosen(automatic)
                    .on_choose(move |window, cx| handle(AgentAction::Automatic, window, cx));
                menu = menu.row(row).separator();
            }
            for (id, name, selected, note) in &accounts {
                let mut row = look::menu_row(name.clone()).chosen(*selected);
                if let Some(note) = note {
                    row = row.note(note.clone(), look::NoteKind::Detail);
                }
                let (handle, id) = (handle.clone(), id.clone());
                menu = menu
                    .row(row.on_choose(move |window, cx| handle(AgentAction::ChooseDefault(id.clone()), window, cx)));
            }
            menu
        })
    }
}
