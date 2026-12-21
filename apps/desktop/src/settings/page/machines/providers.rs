use client_core::Hub;
use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, Entity, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div};
use look::{ButtonKind, ControlSize, Space, TabWidth, Type, Typeset as _};
use protocol::client::machines::{ChangeMachine, MachineChange};
use protocol::client::providers::Configurations;
use protocol::model::{ConfiguredProvider, ImageBuild, ImageState, InstanceId, MachineSettings, Project, ProviderName};

use super::super::{Body, OfHub, Page, PageId, Within, layout, provider_rows};
use super::{builds, scripts};

pub(in super::super) fn page(project: &Project, hub: &OfHub) -> Page {
    let host = Providers {
        opened: hub.opened.clone(),
        project: project.clone(),
        records: hub.records.clone(),
        hub: hub.asking.as_ref().map(|a| a.hub.clone()),
    };
    Page {
        id: PageId::Machines(project.id.clone()),
        name: project.name.clone().into(),
        icon: Lucide::Cpu,
        body: Body::Own {
            about: "Machines Machine providers Workspace size Base image Build history",
            draw: Box::new(move |within| {
                ProviderPage { host: host.clone(), within: within.clone() }.into_any_element()
            }),
        },
    }
}

pub(crate) type Opened = std::rc::Rc<dyn Fn(protocol::client::new_workspace::NewWorkspaceMade, &mut Window, &mut App)>;

#[derive(IntoElement)]
struct ProviderPage {
    within: Within,
    host: Providers,
}

#[derive(Clone)]
pub(super) struct Providers {
    pub(super) opened: Opened,
    pub(super) project: Project,
    pub(super) records: Snapshot,
    pub(super) hub: Option<Hub>,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Tab {
    #[default]
    Image,
    History,
}

#[derive(Default)]
pub(super) struct Detail {
    tab: Tab,
    pub(super) writing: bool,
    pub(super) confirm: Option<InstanceId>,
    pub(super) log: Option<builds::OpenLog>,
    pub(super) busy: bool,
    pub(super) error: Option<String>,
    pub(super) drafts: Option<scripts::Drafts>,
}

#[derive(Clone)]
pub(super) struct Machine {
    pub(super) name: ProviderName,
    pub(super) saved: MachineSettings,
    pub(super) view: Entity<Detail>,
    pub(super) host: Providers,
}

impl RenderOnce for ProviderPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (providers, fresh) = match self.within.configurations(&self.host.records, window, cx) {
            Ok(list) => (list.value, list.fresh),
            Err(message) => return div().child(message),
        };
        let mut host = self.host;
        if !fresh {
            host.hub = None;
        }
        let selected = window.use_keyed_state(format!("machine-{}", host.project.id), cx, |_, _| None::<ProviderName>);
        let chosen = selected.read(cx).clone();
        let provider =
            providers.items.iter().find(|p| p.available_to(&host.project.id) && Some(&p.name) == chosen.as_ref());
        let body = if let Some(provider) = provider {
            let name = provider.name.clone();
            let view =
                window.use_keyed_state(format!("machine-{}-{name}", host.project.id), cx, |_, _| Detail::default());
            let saved = host.project.machines.get(&name).cloned().unwrap_or_default();
            let machine = Machine { name, saved, view, host };
            let back = look::button("all-providers", ButtonKind::Quiet, ControlSize::Regular, "Machines")
                .icon(Lucide::ArrowLeft)
                .on_click(move |_, _, cx| {
                    selected.update(cx, |chosen, cx| {
                        *chosen = None;
                        cx.notify();
                    });
                });
            v_flex().gap(Space::Large).child(h_flex().child(back)).child(machine.detail(
                provider,
                &providers,
                &self.within,
                window,
                cx,
            ))
        } else {
            host.list(&providers, &selected, &self.within, window, cx)
        };
        v_flex()
            .w_full()
            .max_w(layout::RECORDS)
            .text_color(look::colors(cx).text)
            .typeset(Type::Body, window)
            .child(body)
    }
}

impl Machine {
    pub(super) fn builds(&self) -> impl Iterator<Item = &ImageBuild> {
        self.host.project.images.iter().filter(|image| image.provider == self.name)
    }

    pub(super) fn busy(&self, cx: &App) -> bool {
        self.host.hub.is_none() || self.view.read(cx).busy || self.builds().any(|b| b.state == ImageState::Building)
    }

    pub(super) fn change(&self, change: MachineChange, cx: &mut App) {
        let Some(hub) = &self.host.hub else { return };
        if self.busy(cx) {
            return;
        }
        let project = &self.host.project;
        let answer = hub.ask(ChangeMachine {
            project: project.id.clone(),
            provider: self.name.clone(),
            expected: project.rev,
            change,
        });
        self.view.update(cx, |view, cx| {
            view.busy = true;
            view.error = None;
            view.confirm = None;
            // The project can update before the reply, leaving time to open even the same log again.
            if let Some(log) = &mut view.log {
                log.close_on_success = true;
            }
            cx.notify();
            cx.spawn(async move |this, cx| {
                let outcome = answer.recv().await;
                let _ = this.update(cx, |view, cx| {
                    view.busy = false;
                    match outcome {
                        Ok(_) => {
                            view.writing = false;
                            view.log.take_if(|log| log.close_on_success);
                        }
                        Err(error) => view.error = Some(error.to_string()),
                    }
                    cx.notify();
                });
            })
            .detach();
        });
    }

    fn detail(
        &self,
        provider: &ConfiguredProvider,
        providers: &Configurations,
        within: &Within,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let display = providers.display.get(&self.name);
        let images = display.is_some_and(|d| d.base_images);
        let sizes = display.is_some_and(|d| d.sizes);
        let (title, kind) = provider_rows::identity(providers, provider, true);
        let label = v_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::Small)
            .child(div().typeset(Type::PageTitle, window).truncate().child(title))
            .children(kind.map(|kind| div().text_color(look::colors(cx).text_muted).child(kind)));
        let within = within.clone();
        let name = self.name.clone();
        let header = h_flex().child(label).child(within.hub_link("provider-settings", Some(name)));
        let error = self.view.read(cx).error.clone();
        let tab = self.view.read(cx).tab;
        let body = images.then(|| match tab {
            Tab::Image => self.image(window, cx),
            Tab::History => self.history(client_ui::build_history::Layout::for_width(within.width), window, cx),
        });
        let content = v_flex()
            .gap(if tab == Tab::History { Space::Small } else { Space::XLarge })
            .children(images.then(|| self.tabs(tab)))
            .children(error.map(|why| look::banner(look::BannerKind::Error).child(why)))
            .children(body);
        v_flex()
            .gap(Space::XLarge)
            .child(header)
            .children(sizes.then(|| self.size(provider, window, cx)))
            .child(content)
    }

    fn tabs(&self, selected: Tab) -> look::Bar {
        let mut tabs = look::bar(look::BarKind::Tabs, look::BarSize::Regular);
        for (tab, label) in [(Tab::Image, "Base image"), (Tab::History, "Build history")] {
            let view = self.view.clone();
            tabs = tabs.child(look::tab(label, label, TabWidth::Fits).showing(tab == selected).on_click(
                move |_, _, cx| {
                    view.update(cx, |view, cx| {
                        view.tab = tab;
                        view.confirm = None;
                        view.log = None;
                        cx.notify();
                    });
                },
            ));
        }
        tabs
    }
}
