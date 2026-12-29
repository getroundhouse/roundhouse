use client_core::records::Snapshot;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{Anchor, App, Div, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{ButtonKind, ControlSize, Lined as _, RowSize, Space, TabWidth};
use navigation::click;
use protocol::model::{AgentKind, ConfiguredProvider, ProviderName};

use super::super::providers::Feedback;
use super::super::{layout, provider_rows};
use super::{Cli, Handle, Installation, navigation};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ProviderPage {
    #[default]
    List,
    Settings,
    General(ProviderName),
    Credentials,
    Installations(Option<AgentKind>),
}

#[derive(Clone, Debug)]
pub enum ProviderAction {
    Open(ProviderPage),
    Add,
    Test(ProviderName),
    MakeDefault(ProviderName),
    ChooseCli(AgentKind, Cli),
    ProjectDefault(Option<ProviderName>),
    Configure(ProviderName),
}

pub struct Connections<'a> {
    pub hub: &'a str,
    pub providers: &'a protocol::client::providers::Configurations,
    pub records: &'a Snapshot,
    pub installations: &'a [Installation],
    pub selected: &'a ProviderPage,
    pub disabled: bool,
    pub handle: Handle<ProviderAction>,
}

impl Connections<'_> {
    pub fn draw(
        &self,
        width: Pixels,
        window: &mut Window,
        cx: &mut App,
        detail: impl FnOnce(&ConfiguredProvider, &mut Window, &mut App) -> Div,
    ) -> Div {
        self.draw_with_feedback(width, window, cx, &Feedback::Idle, detail)
    }

    pub(in super::super) fn draw_with_feedback(
        &self,
        width: Pixels,
        window: &mut Window,
        cx: &mut App,
        feedback: &Feedback,
        detail: impl FnOnce(&ConfiguredProvider, &mut Window, &mut App) -> Div,
    ) -> Div {
        let providers = navigation::ordered(&self.providers.items);
        let default = providers.iter().copied().find(|p| p.is_default);
        let beside = layout::fits_beside_list(width);
        let settings = self.selected == &ProviderPage::Settings;
        let selected = match self.selected {
            ProviderPage::General(id) => providers.iter().copied().find(|p| &p.name == id),
            ProviderPage::Credentials | ProviderPage::Installations(_) => {
                providers.iter().copied().find(|p| p.name.is_local())
            }
            ProviderPage::List | ProviderPage::Settings => None,
        };
        let active = selected.or_else(|| beside.then(|| default.or_else(|| providers.first().copied())).flatten());
        let summary = default.map_or_else(|| "Choose a default".into(), |p| format!("Default · {}", p.label()));
        let prefs = navigation::settings(
            "Provider settings",
            &summary,
            beside,
            settings,
            self.open(ProviderPage::Settings),
            window,
            cx,
        );
        let header = self.header(window);
        let rail = layout::provider_width(width);
        let limit = if beside { rail + Space::XXLarge.size() + layout::FORM } else { layout::FORM };
        let page = layout::page(limit);
        let body = if settings {
            self.preferences(&providers, default, window, cx)
        } else if let Some(p) = active {
            if p.name.is_local() { self.local(p, window, cx, feedback, detail) } else { detail(p, window, cx) }
        } else {
            let rows = self.table(&providers, width, window, cx);
            return page.gap(Space::XLarge).child(header).child(div().line_under(cx).child(prefs)).child(rows);
        };
        if !beside {
            let back = look::button("all-connections", ButtonKind::Quiet, ControlSize::Regular, "Machine providers")
                .icon(IconName::ArrowLeft)
                .on_click(self.open(ProviderPage::List));
            return page.gap(Space::XLarge).child(h_flex().child(back)).child(body);
        }
        let chosen = active.filter(|_| !settings);
        let entries = providers
            .into_iter()
            .map(|p| {
                let item = provider_rows::summary(self.providers, p);
                let row = look::list_row(format!("provider-{}", p.name), RowSize::Regular)
                    .chosen(chosen.is_some_and(|active| active.name == p.name))
                    .on_click(self.open(ProviderPage::General(p.name.clone())));
                (item, row)
            })
            .collect();
        let initial = chosen.filter(|_| selected.is_none()).map(|p| p.name.as_str());
        let (rows, reveal) =
            client_ui::collections::connections(entries, rail - Space::XLarge.size() - look::EDGE, initial, window, cx);
        page.child(header).child(navigation::split(Some(prefs), rows, body, reveal, (rail, px(260.0)), window, cx))
    }

    fn header(&self, window: &Window) -> Div {
        let add = look::button("add-provider", ButtonKind::Main, ControlSize::Regular, "Add provider")
            .icon(IconName::Plus)
            .off(self.disabled)
            .on_click(click(&self.handle, ProviderAction::Add));
        layout::header("Machine providers", add, window)
    }

    fn open(&self, page: ProviderPage) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + use<> {
        click(&self.handle, ProviderAction::Open(page))
    }

    fn table(&self, providers: &[&ConfiguredProvider], width: Pixels, window: &Window, cx: &App) -> Div {
        let mut rows = v_flex();
        if providers.is_empty() {
            return rows.child(look::nothing_to_show("No providers available"));
        }
        let columns = provider_rows::Columns::connections(width);
        rows = rows.child(columns.headings(window, cx));
        for p in providers {
            let name = &p.name;
            let access = p.settings.as_ref().and_then(|s| s.project.as_ref()).map_or_else(
                || "All projects".into(),
                |id| {
                    self.records
                        .project(id)
                        .map_or_else(|| "Missing project".into(), |project| format!("{} only", project.name))
                },
            );
            let open = self.open(ProviderPage::General(name.clone()));
            let state = provider_rows::connection_in_list(p.status, window, cx);
            let content = provider_rows::row_with_status(self.providers, p, (access, state), columns, window, cx, open);
            rows = rows.child(if name.is_local() && providers.len() > 1 { content.mb(Space::Medium) } else { content });
        }
        rows
    }

    fn preferences(
        &self,
        providers: &[&ConfiguredProvider],
        default: Option<&ConfiguredProvider>,
        window: &Window,
        cx: &App,
    ) -> Div {
        let title = v_flex().gap(Space::Small).child(layout::title("Provider settings", window).flex_none()).child(
            div().text_color(look::colors(cx).text_muted).child(format!("Applies to every project on {}.", self.hub)),
        );
        let active = default.map_or_else(|| "Choose provider".to_owned(), |p| provider_rows::choice(self.providers, p));
        let shared = providers.iter().copied().filter(|p| p.settings.as_ref().is_some_and(|s| s.project.is_none()));
        let options = super::choices::Choices::new(self.providers, shared, default.map(|p| &p.name));
        let action = self.handle.clone();
        let button = provider_rows::select("hub-default", active).off(self.disabled || options.len() == 0).menu(
            Anchor::TopRight,
            move |menu, _, _| {
                let action = action.clone();
                options.append(menu, move |id, window, cx| action(ProviderAction::MakeDefault(id), window, cx))
            },
        );
        let row = provider_rows::setting(
            "Hub default",
            "Projects use this provider unless they choose another.",
            button,
            window,
            cx,
        );
        v_flex().gap(Space::XLarge).child(title).child(v_flex().line_over(cx).child(row))
    }

    fn local(
        &self,
        p: &ConfiguredProvider,
        window: &mut Window,
        cx: &mut App,
        feedback: &Feedback,
        detail: impl FnOnce(&ConfiguredProvider, &mut Window, &mut App) -> Div,
    ) -> Div {
        let status = feedback.connection(p.status, window, cx);
        let header = h_flex().gap(Space::Large).child(layout::title(p.label().to_owned(), window)).child(status).child(
            look::button("test-provider", ButtonKind::Outlined, ControlSize::Regular, "Test connection")
                .off(self.disabled || p.settings.is_none())
                .on_click(click(&self.handle, ProviderAction::Test(p.name.clone()))),
        );
        let title = v_flex()
            .gap(Space::Small)
            .child(header)
            .child(div().text_color(look::colors(cx).text_muted).child("On this hub"));
        let installs = matches!(self.selected, ProviderPage::Installations(_)) && !self.installations.is_empty();
        let credentials = self.selected == &ProviderPage::Credentials;
        let mut tabs = look::bar(look::BarKind::Tabs, look::BarSize::Regular)
            .child(
                look::tab("General", "General", TabWidth::Fits)
                    .showing(!installs && !credentials)
                    .on_click(self.open(ProviderPage::General(p.name.clone()))),
            )
            .child(
                look::tab("local-credentials", "Credentials", TabWidth::Fits)
                    .showing(credentials)
                    .on_click(self.open(ProviderPage::Credentials)),
            );
        if !self.installations.is_empty() {
            tabs = tabs.child(
                look::tab("Agent installations", "Agent installations", TabWidth::Fits)
                    .showing(installs)
                    .on_click(self.open(ProviderPage::Installations(None))),
            );
        }
        let content = if installs { self.installations(window, cx) } else { detail(p, window, cx) };
        v_flex().gap(Space::XLarge).child(title).child(tabs).child(content)
    }
}
