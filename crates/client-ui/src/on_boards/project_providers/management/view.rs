use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Div, IntoElement, ParentElement as _, Styled as _, Window, div, px,
};
use look::{
    Button, ButtonKind, ControlSize, Dialog, IconSize, IconSizing as _, Lined as _, Menu, Space, Type, Typeset as _,
};

use super::super::{SettingsPage, SettingsWindow, settings_window, sidebar};
use super::{hub, lists, project};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProviderView {
    Hub,
    Shared,
    HubDefault,
    Connection,
    Sizes,
    SaveSize,
    Saved,
    Kind,
    Add,
    Availability,
    Denied,
    Tested,
    Account,
    Remove,
    Setup,
    Default,
    Dedicated,
    Other,
    Image,
    Size,
    Custom,
    Larger,
    Resized,
    History,
    Scripts,
    Local,
}

type Populate = Box<dyn Fn(Menu, &mut Window, &mut App) -> Menu>;
type ShowMenu = fn(&mut Window, &mut App, Populate) -> AnyView;
type ShowDialog = fn(Dialog, &Window, &App) -> AnyElement;

#[derive(Clone, Copy)]
pub(in super::super) struct View {
    pub(super) page: ProviderView,
    pub(super) menu: ShowMenu,
    pub(super) dialog: ShowDialog,
}

pub fn machine_providers(page: ProviderView, menu: ShowMenu, dialog: ShowDialog) -> SettingsWindow {
    use ProviderView as P;
    let project = matches!(
        page,
        P::Setup
            | P::Default
            | P::Dedicated
            | P::Other
            | P::Image
            | P::Size
            | P::Custom
            | P::Larger
            | P::Resized
            | P::History
            | P::Scripts
            | P::Local
    );
    let scope = if project { SettingsPage::ProviderList } else { SettingsPage::HubProviders };
    let mut settings = settings_window(scope).on_studio();
    settings.management = Some(View { page, menu, dialog });
    settings
}

impl View {
    pub(in super::super) fn project_name(self) -> &'static str {
        if self.page == ProviderView::Other { "timetable" } else { "roundhouse" }
    }

    pub(in super::super) fn window(
        self,
        sidebar: Div,
        settings: &SettingsWindow,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        use ProviderView as P;
        let content = match self.page {
            P::Hub | P::Shared | P::HubDefault => lists::hub(self.page, window, cx),
            P::Saved | P::Connection | P::Sizes | P::SaveSize => hub::linux(self.page, window, cx),
            P::Kind => hub::kind(window, cx),
            P::Add | P::Tested | P::Availability | P::Denied | P::Account | P::Remove => {
                hub::account(self.page, window, cx)
            }
            P::Resized | P::Setup | P::Default | P::Dedicated | P::Other => lists::project(self, window, cx),
            P::Image | P::Size | P::Custom | P::Larger | P::Scripts | P::Local | P::History => {
                project::detail(self.page, window, cx)
            }
        };
        let colors = look::colors(cx);
        let main = v_flex().w_full().max_w(px(720.0)).pt(px(56.0)).child(content);
        let pane = h_flex().flex_1().min_w_0().px(Space::XXLarge).h_full().items_start().justify_center().child(main);
        let body = h_flex().size_full().child(sidebar).children(sidebar::secondary(settings, window, cx)).child(pane);
        div()
            .relative()
            .w(px(1320.0))
            .h(px(860.0))
            .overflow_hidden()
            .bg(colors.pane)
            .text_color(colors.text)
            .typeset(Type::Body, window)
            .child(body)
            .children(self.overlay(window, cx))
    }
}

pub(super) fn heading(s: &'static str, window: &Window) -> Div {
    div().typeset(Type::Heading, window).child(s)
}

pub(super) fn muted(s: &'static str, cx: &App) -> Div {
    div().text_color(look::colors(cx).text_muted).child(s)
}

pub(super) fn hint(s: &'static str, window: &Window, cx: &App) -> Div {
    muted(s, cx).typeset(Type::Detail, window)
}

pub(super) fn title(s: &'static str, window: &Window) -> Div {
    div().flex_1().typeset(Type::PageTitle, window).child(s)
}

pub(super) fn button(id: &'static str, kind: ButtonKind, s: &'static str) -> Button {
    look::button(id, kind, ControlSize::Regular, s)
}

pub(super) fn back(label: &'static str) -> Button {
    button("back-list", ButtonKind::Quiet, label).icon(Lucide::ArrowLeft)
}

pub(super) fn select(id: &'static str, label: &'static str, window: &Window) -> Button {
    button(id, ButtonKind::Outlined, label).after(Icon::new(Lucide::ChevronDown).sized(IconSize::Small, window))
}

pub(super) fn input(id: &'static str, value: &'static str, window: &mut Window, cx: &mut App) -> Div {
    let field = cx.new(|cx| InputState::new(window, cx).default_value(value));
    div().w_full().child(look::field(id, &field, look::FieldKind::Boxed, ControlSize::Regular))
}

pub(super) fn setting(
    label: &'static str,
    note: &'static str,
    control: impl IntoElement,
    window: &Window,
    cx: &App,
) -> Div {
    let text = v_flex()
        .flex_1()
        .min_w_0()
        .gap(Space::XSmall)
        .child(div().emphasis().child(label))
        .children((!note.is_empty()).then(|| hint(note, window, cx)));
    h_flex().gap(Space::Large).py(Space::Large).line_under(cx).child(text).child(control)
}

pub(super) fn status(label: &'static str, ok: bool, window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    let (icon, ink) = if ok { (Lucide::CircleCheck, c.done) } else { (Lucide::TriangleAlert, c.warning) };
    h_flex().gap(Space::Small).child(Icon::new(icon).sized(IconSize::Regular, window).text_color(ink)).child(label)
}
