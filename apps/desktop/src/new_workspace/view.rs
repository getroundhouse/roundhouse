use client_ui::model_picker;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    Window, div, transparent_black,
};
use look::Shaped as _;
use protocol::client::providers::Configurations;

use super::NewWorkspaceDialog;
use crate::composing::{Composer, Layout, Plan};

impl Render for NewWorkspaceDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A second edge inside the dialog's, which shows only while files are dragged over it.
        let target = v_flex().id("new-workspace").w_full().border(look::EDGE).border_color(transparent_black());
        let composer = Composer {
            layout: Layout::NewWorkspace,
            field: &self.prompt,
            files: &self.attached,
            links: &self.links,
            plan: if self.can_plan() { Plan::of(self.planning()) } else { Plan::Unavailable },
            toggle: Self::toggle_plan_mode,
            attach: |_, reading, cx| Self::attach(reading, cx),
            remove: Self::remove_attached,
        };
        let target = composer.surface(target, self.planning(), cx);
        let warning = (self.base_agent().is_some_and(protocol::model::AgentDescription::discovers_models)
            && self.agent().is_some()
            && !self.selection_available())
        .then_some("The saved model or effort is unavailable. Choose again to create this workspace.");
        let body = composer.body(v_flex().w_full().relative(), warning, |bar, cx| self.footer(bar, cx), window, cx);
        let records = &self.offer.models.0;
        let providers = crate::hub_list::providers(self.keeping.hub(), cx.entity_id(), records, window, cx).ok();
        let header = self.header(providers.as_ref().map(|list| list.value.as_ref()), window, cx);
        let target = target.child(header).child(body);
        // The composer's surface, corners and edge, since it's where a prompt is written.
        let (background, edge) = self.colors(cx);
        div().w_full().bg(background).border(look::EDGE).border_color(edge).corners(look::Corner::Card).child(target)
    }
}

impl NewWorkspaceDialog {
    fn header(&self, providers: Option<&Configurations>, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let projects = &self.offer.projects;
        let name = projects.iter().find(|(id, _)| *id == self.project).map_or_default(|(_, name)| name.clone());
        let (choices, current, this) = (projects.clone(), self.project.clone(), cx.weak_entity());
        let menu = move |mut menu: look::Menu, _: &mut Window, _: &mut gpui_kit::App| {
            for (id, name) in &choices {
                let (this, id) = (this.clone(), id.clone());
                let checked = id == current;
                menu = menu.row(look::menu_row(name.clone()).chosen(checked).on_choose(move |_, cx| {
                    let _ = this.update(cx, |t, cx| t.set_project(id.clone(), cx));
                }));
            }
            menu
        };
        h_flex()
            .w_full()
            .h(look::BarSize::Regular.height(window))
            .pl(look::BarKind::Words.start())
            .pr(look::BarKind::END)
            .border_b(look::EDGE)
            .border_color(self.colors(cx).1)
            .child(
                look::button("new-workspace-repo", look::ButtonKind::Borderless, look::ControlSize::Regular, name)
                    // So the project's name starts where a bar's words do, rather than its button's room in from there.
                    .stands_out(&[look::Side::Left])
                    .menu(Anchor::TopLeft, menu),
            )
            .children(self.repository_picker(cx))
            .children(providers.and_then(|list| self.provider_picker(list, cx)))
    }

    /// Only for a project that can run on more than one.
    fn provider_picker(&self, list: &Configurations, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let choices = list.usable_by(&self.project).map(|p| (p.name.clone(), p.label().to_owned())).collect::<Vec<_>>();
        if choices.len() < 2 {
            return None;
        }
        let default = list.default_for(self.offer.models.0.project(&self.project)?).cloned();
        let current = self.provider.clone().or_else(|| default.clone())?;
        let label =
            choices.iter().find(|(name, _)| *name == current).map_or_else(|| current.to_string(), |c| c.1.clone());
        let this = cx.weak_entity();
        Some(
            look::button("new-workspace-provider", look::ButtonKind::Borderless, look::ControlSize::Regular, label)
                .tooltip("Where the workspace runs")
                .menu(Anchor::TopLeft, move |mut menu: look::Menu, _: &mut Window, _: &mut gpui_kit::App| {
                    for (name, label) in &choices {
                        let chosen = (Some(name) != default.as_ref()).then(|| name.clone());
                        let this = this.clone();
                        menu =
                            menu.row(look::menu_row(label.clone()).chosen(*name == current).on_choose(move |_, cx| {
                                let _ = this.update(cx, |t, cx| t.choose_provider(chosen.clone(), cx));
                            }));
                    }
                    menu
                }),
        )
    }

    fn repository_picker(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let records = &self.offer.models.0;
        let choices = records
            .repositories(&self.project)
            .map(|r| (r.id.clone(), records.repository_label(r).to_owned(), r.link.github().is_some()))
            .collect::<Vec<_>>();
        if choices.len() < 2 {
            return None;
        }
        let selected = self.selected_repository()?;
        let label = choices.iter().find(|(id, _, _)| id == &selected)?.1.clone();
        let this = cx.weak_entity();
        Some(
            look::button("new-workspace-repository", look::ButtonKind::Borderless, look::ControlSize::Regular, label)
                .menu(Anchor::TopLeft, move |mut menu: look::Menu, _: &mut Window, _: &mut gpui_kit::App| {
                    for (id, name, github) in &choices {
                        let (this, id) = (this.clone(), id.clone());
                        let icon = if *github {
                            gpui_kit::assets::IconName::Github
                        } else {
                            gpui_kit::assets::IconName::Folder
                        };
                        menu = menu.row(look::menu_row(name.clone()).icon(icon).chosen(id == selected).on_choose(
                            move |_, cx| {
                                let _ = this.update(cx, |t, cx| t.select_repository(id.clone(), cx));
                            },
                        ));
                    }
                    menu
                }),
        )
    }

    fn footer(&self, bar: Div, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        // Only once there's something to show.
        let agent = self.agent();
        let picker = self.shown().filter(|_| !self.models_waiting()).map(|(model, effort)| {
            model_picker("new-workspace-model", agent.as_ref(), &model, effort, None, move |picked, _, cx| {
                let _ = this.update(cx, |t, cx| t.pick(picked, cx));
            })
            .into_any_element()
        });
        let agents: Vec<_> = self.offer.agents.to_choose_from().into_iter().map(|a| (a.kind, a.name.clone())).collect();
        let agent_picker = (!agents.is_empty()).then(|| {
            let this = cx.weak_entity();
            let current = self.base_agent().map(|a| a.kind);
            let name = self.base_agent().map_or("Agent", |a| a.name.as_str()).to_string();
            look::button("new-workspace-agent", look::ButtonKind::Borderless, look::ControlSize::Small, name).menu(
                Anchor::TopLeft,
                move |mut menu: look::Menu, _, _| {
                    for (kind, name) in &agents {
                        let (kind, this) = (*kind, this.clone());
                        menu = menu.row(look::menu_row(name.clone()).chosen(current == Some(kind)).on_choose(
                            move |_, cx| {
                                let _ = this.update(cx, |t, cx| t.pick_agent(kind, cx));
                            },
                        ));
                    }
                    menu
                },
            )
        });
        let create = look::button("new-workspace-create", look::ButtonKind::Main, look::ControlSize::Regular, "Create")
            .after(look::key(look::KeyKind::Plain, "enter"))
            .off(!self.can_create())
            .on_click(cx.listener(|t, _, _, cx| t.create(cx)));
        bar
            // A row, so the picker keeps its own width and its caret stays beside what it says.
            .child(h_flex().flex_1().min_w_0().children(agent_picker).children(picker).children(self.models_status(cx)))
            .children(crate::dictating::microphone(&self.prompt.dictation, cx))
            .child(create)
            .into_any_element()
    }
}
