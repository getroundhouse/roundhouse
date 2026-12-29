//! The transcript reader can stall before its first window or while a person reads an older reply.

use client_ui::chat_column;
use client_ui::workspace_start::{SetupState, setup};
use gpui_kit::assets::IconName;
use gpui_kit::base::Tabs;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, StatefulInteractiveElement as _, Styled as _, Window,
    div, px,
};
use look::on_boards::Undecided;
use look::{BarKind, BarSize, ButtonKind, ControlSize, Signal, Size, Space, TabWidth, Type, Typeset as _};

use crate::transcript::connection;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChatTab {
    Disconnected,
    Open,
    Retrying,
    CrowdedOpen,
    Crowded,
    Hovered,
    CaughtUp,
}

fn close(id: &'static str) -> look::Button {
    look::icon_button(id, ButtonKind::Borderless, ControlSize::Small, gpui_kit::component::IconName::Close)
        .tooltip("Close chat")
}

fn affected(state: ChatTab, window: &Window, cx: &App) -> look::Tab {
    let warning =
        connection::warning(matches!(state, ChatTab::Open | ChatTab::Retrying | ChatTab::CrowdedOpen), window, cx);
    let tab = look::tab("sidebar", "The sidebar should show each workspace’s PR state", TabWidth::Even)
        .mark(look::chat_mark(Signal::Idle, Size::Inline, cx))
        .showing(true)
        .when(matches!(state, ChatTab::Crowded | ChatTab::Hovered | ChatTab::CrowdedOpen), |tab| {
            tab.after(look::cache_mark(look::CacheMark::Clock, look::colors(cx).text_muted))
        })
        .when(state != ChatTab::CaughtUp, |tab| tab.after(warning));
    let close = close("close-sidebar-chat");
    if state == ChatTab::Hovered {
        // Show the reserved Close slot in a still. A tab without a hover control has extra end padding.
        tab.after(div().flex_none().mr(-Space::XSmall.size()).child(close))
    } else {
        tab.closes(close)
    }
}

fn tabs(first: look::Tab, history: Option<IconName>, cx: &App) -> look::Bar {
    let tabs = Tabs::new("chat-tabs").flex().h_full().min_w_0().overflow_x_scroll().child(first).when(
        history.is_some(),
        |tabs| {
            let next = look::tab("colours", "Which colours does GitHub use?", TabWidth::Even)
                .mark(look::chat_mark(Signal::Idle, Size::Inline, cx))
                .closes(close("close-colours"));
            tabs.child(next)
        },
    );
    look::bar(BarKind::Tabs, BarSize::Regular)
        .child(tabs)
        .child(look::icon_button("new-tab", ButtonKind::Borderless, ControlSize::Regular, IconName::Plus))
        .when_some(history, |bar, icon| {
            bar.end(look::icon_button("closed-chats", ButtonKind::Quiet, ControlSize::Regular, icon))
        })
}

/// Keep the transcript at the same scroll position as its tab changes and the popover opens over it.
#[derive(IntoElement)]
pub struct ConnectionView {
    state: ChatTab,
    scene: Div,
}

pub fn connection_view(state: ChatTab) -> ConnectionView {
    ConnectionView { state, scene: div() }
}

impl ParentElement for ConnectionView {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.scene.extend(children);
    }
}

impl RenderOnce for ConnectionView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state;
        let full = state == ChatTab::Disconnected;
        let open = matches!(state, ChatTab::Open | ChatTab::Retrying);
        let bar = tabs(affected(state, window, cx), None, cx);
        let row = div()
            .absolute()
            .left_0()
            .right_0()
            .bg(look::colors(cx).pane)
            .top(if full { BarSize::Regular.height(window) } else { px(0.0) })
            .child(bar);
        let card = div()
            .absolute()
            .w(px(296.0))
            .left(Space::Medium)
            .top(BarSize::Regular.height(window))
            .child(connection_popover(state == ChatTab::Retrying));
        // Match the board’s conversation cuts, excluding the scene caption.
        div()
            .relative()
            .overflow_hidden()
            .w(px(598.0))
            .h(if full { px(860.0) } else { px(236.0) })
            .child(self.scene)
            .child(row)
            .when(open, |pane| pane.child(card))
    }
}

pub fn connection_tabs(state: ChatTab, history: IconName) -> Undecided {
    Undecided::new(move |window, cx| {
        let history = matches!(state, ChatTab::Crowded | ChatTab::Hovered | ChatTab::CrowdedOpen).then_some(history);
        tabs(affected(state, window, cx), history, cx).into_any_element()
    })
}

pub fn connection_popover(waiting: bool) -> Undecided {
    Undecided::new(move |window, cx| connection::card(connection::retry(waiting), window, cx).into_any_element())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FirstRead {
    Unconfirmed,
    Saved,
    Retrying,
    Loaded,
}

pub fn first_read(state: FirstRead) -> Undecided {
    Undecided::new(move |window, cx| {
        let (name, signal) = if state == FirstRead::Unconfirmed {
            ("New chat", Signal::Idle)
        } else {
            ("Keep the PR badge visible", Signal::SettingUp)
        };
        let first = look::tab("first", name, TabWidth::Even)
            .mark(look::chat_mark(signal, Size::Inline, cx))
            .showing(true)
            .closes(close("close-first"));
        let mut rows = v_flex().w_full().pt(chat_column::top(window));
        if state == FirstRead::Loaded {
            rows = rows
                .child(div().opacity(0.6).child(super::yours("Keep the PR badge visible when the sidebar is narrow.")));
        } else {
            rows = rows.child(
                connection::status(
                    state != FirstRead::Unconfirmed,
                    connection::retry(state == FirstRead::Retrying),
                    window,
                    cx,
                )
                .pb(chat_column::ROW_GAP),
            );
        }
        if state != FirstRead::Unconfirmed {
            rows = rows.child(setup(SetupState::Running, None));
        }
        v_flex()
            .w_full()
            .typeset(Type::Body, window)
            .child(tabs(first, None, cx))
            .child(crate::in_column(rows))
            .into_any_element()
    })
}
