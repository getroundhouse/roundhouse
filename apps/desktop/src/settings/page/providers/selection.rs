use std::rc::Rc;

use gpui_kit::{App, Div, ParentElement as _, Pixels, Window};
use protocol::client::machines::{ChooseLocalCli, ProviderChange};

use super::super::machine_info::Machine;
use super::super::screens::{Connections, Installation, ProviderAction, ProviderPage};
use super::management::Editor;

impl Editor {
    fn installations(&self, info: Option<&protocol::client::machines::MachineInfo>) -> Vec<Installation> {
        info.into_iter()
            .flat_map(|i| &i.installations)
            .filter_map(|item| {
                let agent = self.records.agents().named().find(|a| a.kind == item.agent)?;
                Some(Installation {
                    agent: item.agent,
                    name: agent.name.clone(),
                    choice: item.source,
                    managed_version: agent.managed_version.clone(),
                    system_path: item.path.clone(),
                })
            })
            .collect()
    }

    pub(super) fn content(&self, width: Pixels, window: &mut Window, cx: &mut App) -> Div {
        let hub = self.asking.as_ref().map(|a| &a.hub);
        let machine = Machine::read(&format!("providers-{}", self.within.provider.entity_id()), hub, window, cx);
        let state = machine.read(cx);
        let info = state.info.as_ref();
        let installations = self.installations(info);
        let editor = self.clone();
        let target = machine.clone();
        let selected = self.within.provider.read(cx).clone();
        let hub_name = info.map_or_else(|| self.within.hub_name.clone(), |m| m.name.clone());
        let error = state.error.clone();
        let view = Connections {
            records: &self.records,
            providers: &self.providers,
            selected: &selected,
            hub: &hub_name,
            installations: &installations,
            disabled: self.disabled(cx) || (state.saving && info.is_some()),
            handle: Rc::new(move |action, window, cx| {
                let change = |name, change, cx: &mut App| {
                    if let Some(p) = editor.providers.get(&name) {
                        editor.change(p, change, cx);
                    }
                };
                match action {
                    ProviderAction::Add => editor.add(window, cx),
                    ProviderAction::Open(page) => editor.open(page, cx),
                    ProviderAction::Test(name) => change(name, ProviderChange::Test, cx),
                    ProviderAction::MakeDefault(name) => change(name, ProviderChange::MakeDefault, cx),
                    ProviderAction::ChooseCli(agent, choice) => {
                        let Some(asking) = &editor.asking else {
                            return;
                        };
                        let request = ChooseLocalCli { agent, source: choice };
                        target.update(cx, |state, cx| {
                            state.request(&asking.hub, Some(request), cx);
                            cx.notify();
                        });
                    }
                    ProviderAction::ProjectDefault(_) | ProviderAction::Configure(_) => {}
                }
            }),
        };
        let feedback = self.state.read(cx).feedback.clone();
        let mut external = false;
        let body = view.draw_with_feedback(width, window, cx, &feedback, |p, window, cx| {
            external = !p.name.is_local();
            if external {
                self.detail(p, window, cx)
            } else if selected == ProviderPage::Git {
                self.github_access(window, cx)
            } else {
                self.general(p, window, cx)
            }
        });
        let body = if external { body } else { body.children(feedback.message(cx)) };
        body.children(error.map(|why| look::banner(look::BannerKind::Error).child(why)))
    }
}
