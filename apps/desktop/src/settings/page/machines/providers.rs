use client_core::Hub;
use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, Entity, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div};
use look::{ButtonKind, ControlSize, IconSizing as _, Space, TabWidth, Type, Typeset as _};
use protocol::client::machines::{ChangeMachine, MachineChange};
use protocol::model::{
    ConfiguredProvider, ImageBuild, ImageState, InstanceId, MachineSettings, Observed, Project, ProviderName,
};
use protocol::provider::Feature;

use super::super::account_row::COLUMN_WIDTH;
use super::super::{Body, OfHub, Page, PageId};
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
            about: "Machine providers Base image Build history Workspace scripts Setup Archive",
            draw: Box::new(move |within| {
                let history = client_ui::build_history::Layout::for_width(within.width);
                ProviderPage { host: host.clone(), history }.into_any_element()
            }),
        },
    }
}

pub(crate) type Opened = std::rc::Rc<dyn Fn(protocol::client::new_workspace::NewWorkspaceMade, &mut Window, &mut App)>;

#[derive(IntoElement)]
struct ProviderPage {
    host: Providers,
    history: client_ui::build_history::Layout,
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
    Scripts,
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

impl Providers {
    pub(super) fn offers(&self, name: &ProviderName, feature: Feature) -> bool {
        match self.records.provider_declaration(name) {
            Observed::Current { value } | Observed::AsOf { value, .. } => value.capabilities.has(feature),
            Observed::NotKnown | Observed::Unknown => false,
        }
    }

    fn list(&self, selection: &Entity<Option<ProviderName>>, window: &Window, cx: &App) -> Div {
        let colors = look::colors(cx);
        let mut rows = v_flex().p(look::ROWS_INSET);
        for provider in self.records.providers() {
            let selection = selection.clone();
            let name = provider.name.clone();
            let status = if self.offers(&name, Feature::BaseImages) {
                self.project
                    .images
                    .iter()
                    .find(|build| {
                        build.provider == name && !matches!(build.state, ImageState::Removed | ImageState::Available)
                    })
                    .map_or("No image yet", |build| builds::state(build.state))
            } else if name.is_local() {
                "On this hub"
            } else {
                "Workspace scripts"
            };
            let (title, kind) = identity(provider);
            let label = h_flex()
                .flex_1()
                .min_w_0()
                .gap(Space::Medium)
                .child(div().emphasis().truncate().child(title.clone()))
                .children(kind.map(|kind| div().text_color(colors.text_muted).truncate().child(kind)))
                .children(provider.is_default.then(|| {
                    div().flex_none().typeset(Type::Detail, window).text_color(colors.text_muted).child("Default")
                }));
            let row = look::list_row(format!("provider-{name}"), look::RowSize::Large)
                .link(title)
                .on_click(move |_, _, cx| {
                    selection.update(cx, |chosen, cx| {
                        *chosen = Some(name.clone());
                        cx.notify();
                    });
                })
                .child(
                    Icon::new(if provider.name.is_local() { Lucide::Laptop } else { Lucide::Server })
                        .sized(look::IconSize::Large, window),
                )
                .child(label)
                .child(div().flex_none().text_color(colors.text_muted).child(status))
                .child(
                    Icon::new(Lucide::ChevronRight)
                        .sized(look::IconSize::Regular, window)
                        .text_color(colors.text_faint),
                );
            rows = rows.child(row);
        }
        v_flex()
            .gap(Space::Large)
            .child(div().typeset(Type::PageTitle, window).child("Machine providers"))
            .child(
                div()
                    .text_color(look::colors(cx).text_muted)
                    .child(format!("Choose how new workspaces for {} start on each provider.", self.project.name)),
            )
            .child(rows)
            .children(self.records.providers().is_empty().then(|| look::nothing_to_show("No providers available")))
    }
}

fn identity(provider: &ConfiguredProvider) -> (String, Option<String>) {
    let label = |name: &str| match name {
        "aws" => "AWS".to_owned(),
        "microsandbox" => "Microsandbox".to_owned(),
        "local" => "Local".to_owned(),
        other => other.to_owned(),
    };
    let title = label(provider.name.as_str());
    let kind = provider.kind.as_deref().map(label).filter(|kind| !title.eq_ignore_ascii_case(kind));
    (title, kind)
}

impl RenderOnce for ProviderPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let selected =
            window.use_keyed_state(format!("machine-{}", self.host.project.id), cx, |_, _| None::<ProviderName>);
        let chosen = selected.read(cx).clone();
        let provider = self.host.records.providers().iter().find(|p| Some(&p.name) == chosen.as_ref());
        let body = if let Some(provider) = provider {
            let name = provider.name.clone();
            let view = window
                .use_keyed_state(format!("machine-{}-{name}", self.host.project.id), cx, |_, _| Detail::default());
            let saved = self.host.project.machines.get(&name).cloned().unwrap_or_default();
            let machine = Machine { name, view, saved, host: self.host.clone() };
            let back = look::button("all-providers", ButtonKind::Quiet, ControlSize::Small, "All machine providers")
                .icon(Lucide::ArrowLeft)
                .on_click(move |_, _, cx| {
                    selected.update(cx, |chosen, cx| {
                        *chosen = None;
                        cx.notify();
                    });
                });
            v_flex().gap(Space::Large).child(h_flex().child(back)).child(machine.detail(
                provider,
                self.history,
                window,
                cx,
            ))
        } else {
            self.host.list(&selected, window, cx)
        };
        v_flex()
            .w_full()
            .max_w(COLUMN_WIDTH)
            .pt(crate::app::TOP_STRIP.height(window))
            .pb(Space::XXLarge)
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
            cx.notify();
            cx.spawn(async move |this, cx| {
                let outcome = answer.recv().await;
                let _ = this.update(cx, |view, cx| {
                    view.busy = false;
                    match outcome {
                        Ok(_) => {
                            view.writing = false;
                            view.log = None;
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
        history: client_ui::build_history::Layout,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let images = self.host.offers(&self.name, Feature::BaseImages);
        let sizes = self.host.offers(&self.name, Feature::Sizes);
        let (title, kind) = identity(provider);
        let label = v_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::Small)
            .child(div().typeset(Type::PageTitle, window).truncate().child(title))
            .children(kind.map(|kind| div().text_color(look::colors(cx).text_muted).child(kind)));
        let header = h_flex().child(label).children(sizes.then(|| self.size(cx)));
        let error = self.view.read(cx).error.clone();
        let tab = if images { self.view.read(cx).tab } else { Tab::Scripts };
        let body = match tab {
            Tab::Image => self.image(window, cx),
            Tab::History => self.history(history, window, cx),
            Tab::Scripts => self.scripts(window, cx),
        };
        let content = v_flex()
            .gap(if tab == Tab::History { Space::Small } else { Space::XLarge })
            .children(images.then(|| self.tabs(tab)))
            .children(self.name.is_local().then(|| {
                div()
                    .text_color(look::colors(cx).text_muted)
                    .child("Workspaces run directly on the hub’s computer and share the tools installed there.")
            }))
            .children(error.map(|why| look::banner(look::BannerKind::Error).child(why)))
            .child(body);
        v_flex().gap(Space::XLarge).child(header).child(content)
    }

    fn tabs(&self, selected: Tab) -> look::Bar {
        let mut tabs = look::bar(look::BarKind::Tabs, look::BarSize::Regular);
        for (tab, label) in
            [(Tab::Image, "Base image"), (Tab::History, "Build history"), (Tab::Scripts, "Workspace scripts")]
        {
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
