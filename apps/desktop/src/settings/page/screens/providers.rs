use client_core::records::Snapshot;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{Anchor, App, Div, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Lined as _, RowSize, Space, TabWidth};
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
        let alone = matches!(providers.as_slice(),[only] if only.name.is_local());
        let beside = !alone && layout::fits_beside_list(width);
        let settings = !alone && self.selected == &ProviderPage::Settings;
        let selected = match self.selected {
            ProviderPage::General(id) => providers.iter().copied().find(|p| &p.name == id),
            ProviderPage::Installations(_) => providers.iter().copied().find(|p| p.name.is_local()),
            ProviderPage::List | ProviderPage::Settings => None,
        };
        let active =
            selected.or_else(|| (beside || alone).then(|| default.or_else(|| providers.first().copied())).flatten());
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
        let header = layout::header(
            "Machine providers",
            look::button("add-provider", ButtonKind::Main, ControlSize::Regular, "Add provider")
                .icon(IconName::Plus)
                .off(self.disabled)
                .on_click(click(&self.handle, ProviderAction::Add)),
            window,
        );
        let limit = if beside { layout::LIST_WIDTH + Space::XXLarge.size() + layout::FORM } else { layout::FORM };
        let page = layout::page(limit);
        let body = if settings {
            self.preferences(&providers, default, window, cx)
        } else if let Some(p) = active {
            if p.name.is_local() { self.local(p, window, cx, feedback, detail) } else { detail(p, window, cx) }
        } else {
            let rows = self.rows(&providers, None, Some(width), window, cx);
            return page.gap(Space::XLarge).child(header).child(div().line_under(cx).child(prefs)).child(rows);
        };
        if alone {
            return page.child(header).child(body);
        }
        if !beside {
            let back = look::button("all-connections", ButtonKind::Quiet, ControlSize::Regular, "Machine providers")
                .icon(IconName::ArrowLeft)
                .on_click(self.open(ProviderPage::List));
            return page.gap(Space::XLarge).child(h_flex().child(back)).child(body);
        }
        let chosen = active.filter(|_| !settings);
        let rows = self.rows(&providers, chosen, None, window, cx);
        let reveal =
            chosen.filter(|_| selected.is_none()).and_then(|a| providers.iter().position(|p| p.name == a.name));
        page.child(header).child(navigation::split(Some(prefs), rows, body, reveal, px(260.0), window, cx))
    }

    fn open(&self, page: ProviderPage) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + use<> {
        click(&self.handle, ProviderAction::Open(page))
    }

    fn rows(
        &self,
        providers: &[&ConfiguredProvider],
        chosen: Option<&ConfiguredProvider>,
        width: Option<Pixels>,
        window: &Window,
        cx: &App,
    ) -> Div {
        let mut rows = v_flex();
        if providers.is_empty() {
            return rows.child(look::nothing_to_show("No providers available"));
        }
        let columns = width.map(provider_rows::Columns::connections);
        if let Some(columns) = columns {
            rows = rows.child(columns.headings(false, window, cx));
        } else {
            rows = rows.gap(Space::XSmall);
        }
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
            let content = if let Some(columns) = columns {
                let state = provider_rows::connection_in_list(p.status, window, cx);
                provider_rows::row_with_status(self.providers, p, (access, state), columns, window, cx, open)
            } else {
                let status = provider_rows::connection(p.status);
                let (title, _) = provider_rows::identity(self.providers, p, false);
                let info = provider_rows::details(self.providers, p, false).unwrap_or_else(|| access.clone());
                let icon = if name.is_local() { IconName::HardDrive } else { IconName::Server };
                let label = format!("{title}, {info}, {status}");
                let cells = h_flex()
                    .gap(Space::Medium)
                    .flex_1()
                    .min_w_0()
                    .child(Icon::new(icon).sized(IconSize::Large, window).text_color(look::colors(cx).text_muted))
                    .child(navigation::caption(title, info, window, cx))
                    .children(provider_rows::warning_icon(status, window, cx));
                div().child(
                    look::list_row(format!("provider-{name}"), RowSize::Large)
                        .listed(label.clone())
                        .tooltip(label)
                        .chosen(chosen.is_some_and(|active| active.name == *name))
                        .wraps()
                        .on_click(open)
                        .child(cells),
                )
            };
            rows = rows.child(if name.is_local() && providers.len() > 1 {
                if width.is_some() {
                    content.mb(Space::Medium)
                } else {
                    content.child(div().mx(Space::Medium).my(Space::Small).line_under(cx))
                }
            } else {
                content
            });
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
        if self.installations.is_empty() {
            return v_flex().gap(Space::XLarge).child(title).child(detail(p, window, cx));
        }
        let installs = matches!(self.selected, ProviderPage::Installations(_));
        let tabs = look::bar(look::BarKind::Tabs, look::BarSize::Regular)
            .child(
                look::tab("General", "General", TabWidth::Fits)
                    .showing(!installs)
                    .on_click(self.open(ProviderPage::General(p.name.clone()))),
            )
            .child(
                look::tab("Agent installations", "Agent installations", TabWidth::Fits)
                    .showing(installs)
                    .on_click(self.open(ProviderPage::Installations(None))),
            );
        let content = if installs { self.installations(window, cx) } else { detail(p, window, cx) };
        v_flex().gap(Space::XLarge).child(title).child(tabs).child(content)
    }
}
