use client_ui::PromptLayout;
use client_ui::workspace_start::{self as start, Destination, StartPane};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    TestSupportExt as _, Window, px,
};
use protocol::client::providers::Configurations;

use super::{NewWorkspacePane, StartEvent};
use crate::composing::{ModelHost as _, NewPrompt, Plan};

impl Render for NewWorkspacePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.composer(window, cx);
        let records = &self.offer.models.0;
        let providers = self.providers.configurations(records).ok().flatten();
        let header = self.header(providers.as_ref().map(|list| list.value.as_ref()), cx);
        let mut page = StartPane::new(body).destination(header);
        let width = if self.pane.size.width > px(0.0) { self.pane.size.width } else { window.viewport_size().width };
        if let Some(opening) = &self.opening {
            page = opening.draw(page, window, cx);
        } else if let Some(message) = &self.failure {
            let retry =
                look::button("retry-create", look::ButtonKind::Borderless, look::ControlSize::Regular, "Try again")
                    .off(!self.can_create())
                    .on_click(cx.listener(|t, _, _, cx| {
                        if t.empty(cx) {
                            cx.emit(StartEvent::Create { empty: true });
                        } else {
                            t.create(cx);
                        }
                    }));
            page = page.notice(start::feedback(message.clone(), retry, window, cx));
        }
        let this = cx.entity();
        page.draw(width, window)
            .capture_key_down(cx.listener(|t, event: &gpui_kit::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape"
                    && t.opening.is_none()
                    && t.model_picker.is_none()
                    && !t.prompt.dictation.read(cx).is_dictating()
                {
                    cx.stop_propagation();
                    cx.emit(StartEvent::Dismiss);
                }
            }))
            .on_prepaint(move |bounds, _, cx| {
                this.update(cx, |t, cx| {
                    if bounds.size.width != width {
                        cx.notify();
                    }
                    t.pane = bounds;
                });
            })
    }
}

impl NewWorkspacePane {
    fn composer(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (background, edge) = self.colors(cx);
        let target =
            v_flex().id("new-workspace").test_support().w_full().bg(background).border(look::EDGE).border_color(edge);
        let composer = NewPrompt {
            layout: PromptLayout::NewWorkspace,
            readonly: false,
            field: &self.prompt,
            files: &self.attached,
            links: &self.links,
            plan: if self.opening.is_none() && self.can_plan() { Plan::of(self.planning()) } else { Plan::Unavailable },
            toggle: Self::toggle_plan_mode,
            attach: Self::attach,
            remove: Self::remove_attached,
        };
        let target = composer.surface(target, self.planning(), self, cx);
        let warning = (self.has_available_agents()
            && !self.models_waiting()
            && self.needs_selection_check()
            && !self.selection_available())
        .then_some("The saved model or effort is unavailable. Choose again to create this workspace.");
        let body = composer.body(target, warning, |bar, cx| self.footer(bar, window, cx), window, cx);
        let this = cx.entity();
        body.on_prepaint(move |bounds, _, cx| this.update(cx, |t, _| t.bounds = bounds))
    }

    fn header(&self, providers: Option<&Configurations>, cx: &mut Context<Self>) -> Destination {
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
        let mut header = Destination::new(start::project(name).menu(Anchor::TopLeft, menu));
        if let Some(repo) = self.repository_picker(cx) {
            header = header.repository(repo);
        }
        if let Some(provider) = providers.and_then(|list| self.provider_picker(list, cx)) {
            header = header.provider(provider);
        }
        if self.opening.is_none() && self.empty(cx) {
            let empty = start::create_empty()
                .off(!self.can_create())
                .on_click(cx.listener(|_, _, _, cx| cx.emit(StartEvent::Create { empty: true })));
            header = header.empty(empty);
        }
        header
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
        Some(start::provider(label).menu(
            Anchor::TopLeft,
            move |mut menu: look::Menu, _: &mut Window, _: &mut gpui_kit::App| {
                for (name, label) in &choices {
                    let chosen = (Some(name) != default.as_ref()).then(|| name.clone());
                    let this = this.clone();
                    menu = menu.row(look::menu_row(label.clone()).chosen(*name == current).on_choose(move |_, cx| {
                        let _ = this.update(cx, |t, cx| t.choose_provider(chosen.clone(), cx));
                    }));
                }
                menu
            },
        ))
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
        Some(start::repository(label).menu(
            Anchor::TopLeft,
            move |mut menu: look::Menu, _: &mut Window, _: &mut gpui_kit::App| {
                for (id, name, github) in &choices {
                    let (this, id) = (this.clone(), id.clone());
                    let icon =
                        if *github { gpui_kit::assets::IconName::Github } else { gpui_kit::assets::IconName::Folder };
                    menu = menu.row(look::menu_row(name.clone()).icon(icon).chosen(id == selected).on_choose(
                        move |_, cx| {
                            let _ = this.update(cx, |t, cx| t.select_repository(id.clone(), cx));
                        },
                    ));
                }
                menu
            },
        ))
    }

    fn footer(&self, bar: Div, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let picker = self.model_control(window, cx);
        let create = look::icon_button(
            "new-workspace-create",
            look::ButtonKind::Main,
            look::ControlSize::Small,
            IconName::ArrowUp,
        )
        .tooltip("Send")
        .accessibility_label("Send")
        .off(!self.ready(false, cx))
        .on_click(cx.listener(|t, _, _, cx| t.create(cx)));
        bar
            // A row, so the picker keeps its own width and its caret stays beside what it says.
            .child(h_flex().flex_1().min_w_0().child(picker).children(self.models_status(cx)))
            .children(crate::dictating::microphone(&self.prompt.dictation, cx))
            .child(create)
            .into_any_element()
    }
}
