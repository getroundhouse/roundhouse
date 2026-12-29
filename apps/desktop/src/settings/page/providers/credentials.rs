//! Whose logins workspaces on Local use for each service: the machine's, or each project's.

use gpui_kit::component::v_flex;
use gpui_kit::{
    Anchor, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, TestSupportExt as _,
    Window, div,
};
use look::{NoteKind, Space};

use super::super::hub_lists::Preference;
use super::super::rows;
use super::management::Editor;

pub(super) struct Login {
    /// Such as the machine's name.
    pub(super) whose: String,
    /// `None` when there's no one account to name.
    pub(super) account: Option<String>,
    pub(super) note: String,
}

/// A service workspaces on Local sign in to.
pub(super) struct Service<'a> {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
    /// `None` on a hub that offers no choice.
    pub(super) of_projects: Option<&'a Preference>,
    pub(super) machine: Login,
    pub(super) projects: Login,
}

impl Editor {
    pub(super) fn credentials(&self, window: &mut Window, cx: &mut App) -> Div {
        let can_change = self.local_github.is_some() || self.local_aws.is_some();
        let applies =
            can_change.then(|| rows::small("Changes apply when local workspaces start or restart.", window, cx));
        let services = v_flex().child(self.github(window, cx)).children(self.aws(window, cx));
        v_flex().gap(Space::Large).child(services).children(applies)
    }

    /// `None` on a hub that offers no choice, such as one that can't have the public address AWS needs.
    fn aws(&self, window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
        let setting = self.local_aws.as_ref()?;
        let service = Service {
            id: "local-aws",
            name: "AWS",
            of_projects: Some(setting),
            machine: Login { whose: self.machine(), account: None, note: "Uses this computer’s AWS login.".into() },
            projects: Login {
                whose: "Project roles".into(),
                account: None,
                note: "Projects without a role use this computer’s login.".into(),
            },
        };
        let id = if setting.on { "local-aws-project" } else { "local-aws-machine" };
        Some(div().id(id).test_support().child(self.service(service, window, cx)))
    }

    /// What the hub's machine is called here.
    pub(super) fn machine(&self) -> String {
        if self.within.hub_name.is_empty() { "Hub computer".into() } else { self.within.hub_name.clone() }
    }

    pub(super) fn service(&self, service: Service<'_>, window: &Window, cx: &App) -> Div {
        let Service { id, name, of_projects, machine, projects } = service;
        let on = of_projects.is_some_and(|setting| setting.on);
        let chosen = if on { &projects } else { &machine };
        let (label, note) = (chosen.label(), chosen.note.clone());
        let Some(setting) = of_projects.cloned() else {
            let label = div().text_color(look::colors(cx).text_muted).child(label);
            return rows::setting(name, note, label, window, cx);
        };
        let status = setting.save.status(cx);
        let refused = status
            .failure()
            .map(|why| rows::problem(why.to_owned(), window, cx).id(format!("{id}-refused")).test_support());
        let picker = rows::select(id, label.clone())
            .accessibility_label(format!("{name}: {label}"))
            .off(self.asking.is_none() || setting.stale || status.is_waiting())
            .menu(Anchor::TopRight, move |menu, _, _| {
                menu.row(machine.choice(&setting, false)).row(projects.choice(&setting, true))
            });
        rows::setting(name, note, picker, window, cx).children(refused)
    }
}

impl Login {
    fn label(&self) -> String {
        match &self.account {
            Some(account) => format!("{}  ·  {account}", self.whose),
            None => self.whose.clone(),
        }
    }

    fn choice(&self, setting: &Preference, on: bool) -> look::MenuRow {
        let row = look::menu_row(self.whose.clone()).chosen(setting.on == on);
        let row = match &self.account {
            Some(account) => row.note(account.clone(), NoteKind::Detail),
            None => row,
        };
        let setting = setting.clone();
        row.on_choose(move |_, cx| {
            if setting.on != on {
                setting.set(on, cx);
            }
        })
    }
}
