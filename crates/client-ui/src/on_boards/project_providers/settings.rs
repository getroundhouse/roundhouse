use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, Styled as _, Window, div, px};
use look::{BarSize, ButtonKind, ControlSize, IconSize, IconSizing as _, Lined as _, Space, Type, Typeset as _};

use super::{Build, ProviderPage, management, project, provider, provider_list, sidebar};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    App,
    HubProviders,
    StudioProjects,
    Repositories,
    Provider(ProviderPage),
    ProvidersBeforeSetup,
    ProviderList,
    SwitchingHubs,
}

impl SettingsPage {
    pub(super) fn in_project(self) -> bool {
        matches!(
            self,
            Self::Provider(_)
                | Self::ProvidersBeforeSetup
                | Self::ProviderList
                | Self::Repositories
                | Self::SwitchingHubs
        )
    }
}

/// The gallery supplies the top of the sidebar, including the hub switcher and its open menu.
#[derive(IntoElement)]
pub struct SettingsWindow {
    chrome: Vec<AnyElement>,
    pub(super) page: SettingsPage,
    pub(super) studio: bool,
    pub(super) management: Option<management::View>,
}

pub fn settings_window(page: SettingsPage) -> SettingsWindow {
    SettingsWindow { chrome: Vec::new(), page, studio: false, management: None }
}

impl SettingsWindow {
    #[must_use]
    pub fn on_studio(mut self) -> Self {
        self.studio = true;
        self
    }

    pub(super) fn hub_name(&self) -> &'static str {
        if self.studio { "Mac Studio" } else { "This Mac" }
    }
}

impl ParentElement for SettingsWindow {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.chrome.extend(children);
    }
}

impl RenderOnce for SettingsWindow {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let page = self.page;
        let height = if page == SettingsPage::SwitchingHubs { 231.0 } else { 80.0 };
        let chrome = div().w(px(289.0)).h(px(height)).overflow_hidden().children(std::mem::take(&mut self.chrome));
        let navigation = sidebar::navigation(&self, chrome, window, cx);
        if let Some(view) = self.management {
            return view.window(navigation, &self, window, cx);
        }
        let colors = look::colors(cx);
        let settings = h_flex()
            .w(px(1280.0))
            .h(px(800.0))
            .bg(colors.pane)
            .text_color(colors.text)
            .typeset(Type::Body, window)
            .child(navigation)
            .children(sidebar::secondary(&self, window, cx));
        let content = match page {
            SettingsPage::App => project::app(window, cx),
            SettingsPage::StudioProjects => project::studio_projects(window, cx),
            SettingsPage::HubProviders => provider_list::hub(window, cx),
            SettingsPage::Repositories => project::repositories(window, cx),
            SettingsPage::ProvidersBeforeSetup | SettingsPage::ProviderList => provider_list::page(&self, window, cx),
            SettingsPage::Provider(detail) => provider::detail(detail, window, cx),
            SettingsPage::SwitchingHubs => provider::detail(ProviderPage::Image(Build::Ready), window, cx),
        };
        let body = h_flex()
            .w_full()
            .min_w_0()
            .justify_center()
            .child(div().flex_1().min_w_0().max_w(px(848.0)).p(Space::XXLarge).child(content));
        let main = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(path(page, window, cx))
            .child(h_flex().items_start().flex_1().child(body));
        settings.child(main)
    }
}

fn path(page: SettingsPage, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let next = || Icon::new(Lucide::ChevronRight).sized(IconSize::Small, window).text_color(colors.text_faint);
    let path = h_flex().gap(Space::Small).text_color(colors.text_muted).child("Settings").child(next());
    let path = match page {
        SettingsPage::App => path.child("App on this device"),
        SettingsPage::HubProviders => path.child("Hub on this Mac"),
        SettingsPage::StudioProjects => path.child("Mac Studio").child(next()).child("Projects"),
        SettingsPage::Provider(_) | SettingsPage::SwitchingHubs => h_flex().child(
            look::button("all-providers", ButtonKind::Quiet, ControlSize::Regular, "All machine providers")
                .icon(Lucide::ArrowLeft),
        ),
        SettingsPage::Repositories | SettingsPage::ProvidersBeforeSetup | SettingsPage::ProviderList => {
            path.child(Icon::new(Lucide::Folder).sized(IconSize::Regular, window)).child("roundhouse")
        }
    };
    h_flex()
        .h(BarSize::Regular.height(window))
        .pl(Space::XLarge)
        .pr(Space::Medium)
        .justify_between()
        .line_under(cx)
        .child(path)
        .child(
            look::icon_button("close", ButtonKind::Quiet, ControlSize::Regular, Lucide::Close)
                .tooltip("Close settings"),
        )
}
