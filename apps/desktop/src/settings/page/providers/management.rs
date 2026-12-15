use std::time::Duration;

use client_core::records::Snapshot;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{Anchor, App, Div, Entity, ParentElement as _, Styled as _, Task, Window, div};
use look::{ButtonKind, ControlSize, Space, Type, Typeset as _};
use protocol::client::machines::{ChangeProvider, ProviderChange};
use protocol::model::{ConfiguredProvider, Observed, ProviderName, ProviderSettings};
use protocol::provider::Feature;

use super::feedback::Feedback;
use super::{Asking, provider_rows};

const SHOW_PASS: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(super) struct State {
    pub(super) sizes: bool,
    pub(super) feedback: Feedback,
    action: Option<Task<()>>,
}

#[derive(Clone)]
pub(super) struct Editor {
    pub(super) hub_name: String,
    pub(super) records: Snapshot,
    pub(super) asking: Option<Asking>,
    pub(super) selection: Entity<Option<ProviderName>>,
    pub(super) state: Entity<State>,
}

impl Editor {
    pub(super) fn disabled(&self, cx: &App) -> bool {
        self.asking.is_none() || self.state.read(cx).feedback.busy()
    }

    pub(super) fn save(&self, p: &ConfiguredProvider, settings: ProviderSettings, cx: &mut App) {
        self.change(p, ProviderChange::Save { settings }, cx);
    }

    pub(super) fn change(&self, p: &ConfiguredProvider, change: ProviderChange, cx: &mut App) {
        self.send(ChangeProvider { name: p.name.clone(), expected: Some(p.rev), change }, cx);
    }

    pub(super) fn send(&self, request: ChangeProvider, cx: &mut App) {
        let Some(asking) = &self.asking else {
            return;
        };
        if self.state.read(cx).feedback.busy() {
            return;
        }
        let testing = request.change == ProviderChange::Test;
        let hub = asking.hub.clone();
        let reply = hub.ask(request);
        self.state.update(cx, |state, cx| {
            state.feedback = if testing { Feedback::Testing } else { Feedback::Working };
            cx.notify();
            // Replacing this task also cancels the previous test's return to the live status.
            state.action = Some(cx.spawn(async move |this, cx| {
                let answer = reply.recv().await;
                let passed = testing && answer.is_ok();
                let _ = this.update(cx, |state, cx| {
                    state.feedback = match (testing, answer) {
                        (true, Ok(())) => Feedback::Passed,
                        (true, Err(error)) => Feedback::TestFailed(error.to_string()),
                        (false, Ok(())) => Feedback::Idle,
                        (false, Err(error)) => Feedback::Error(error.to_string()),
                    };
                    cx.notify();
                });
                if passed {
                    cx.background_executor().timer(SHOW_PASS).await;
                    let _ = this.update(cx, |state, cx| {
                        state.feedback = Feedback::Idle;
                        cx.notify();
                    });
                }
            }));
        });
    }

    pub(super) fn open(&self, name: Option<ProviderName>, cx: &mut App) {
        self.selection.update(cx, |selection, cx| {
            *selection = name;
            cx.notify();
        });
        self.state.update(cx, |state, cx| {
            state.sizes = false;
            if !matches!(state.feedback, Feedback::Working) {
                state.action = None;
                state.feedback = Feedback::Idle;
            }
            cx.notify();
        });
    }

    pub(super) fn default_row(&self, window: &Window, cx: &App) -> Div {
        let active = self
            .records
            .providers()
            .iter()
            .find(|p| p.is_default)
            .map_or_else(|| "Choose provider".to_owned(), |p| provider_rows::choice(&self.records, p));
        let editor = self.clone();
        let button = provider_rows::select("hub-default", active)
            .off(self.disabled(cx) || !self.records.providers().iter().any(|p| p.settings.is_some()))
            .menu(Anchor::TopRight, move |mut menu, _, _| {
                for p in provider_rows::ordered(editor.records.providers())
                    .into_iter()
                    .filter(|p| p.settings.as_ref().is_some_and(|s| s.project.is_none()))
                {
                    let editor = editor.clone();
                    let p = p.clone();
                    let mut row = look::menu_row(p.label().to_owned()).chosen(p.is_default);
                    if let Some(detail) = provider_rows::details(&editor.records, &p, false) {
                        row = row.note(detail, look::NoteKind::Detail);
                    }
                    menu = menu.row(row.on_choose(move |_, cx| {
                        if !p.is_default {
                            editor.change(&p, ProviderChange::MakeDefault, cx);
                        }
                    }));
                }
                menu
            });
        provider_rows::setting(
            "Hub default",
            "Projects use this provider unless they choose another.",
            button,
            window,
            cx,
        )
    }

    pub(super) fn detail(&self, p: &ConfiguredProvider, window: &mut Window, cx: &mut App) -> Div {
        let (title, kind) = provider_rows::identity(&self.records, p, true);
        let (editor, provider) = (self.clone(), p.clone());
        let header = h_flex()
            .gap(Space::Large)
            .child(div().flex_1().min_w_0().truncate().typeset(Type::PageTitle, window).child(title))
            .child(self.state.read(cx).feedback.connection(p.status, window, cx))
            .child(
                look::button("test-provider", ButtonKind::Outlined, ControlSize::Regular, "Test connection")
                    .off(self.disabled(cx) || p.settings.is_none())
                    .on_click(move |_, _, cx| editor.change(&provider, ProviderChange::Test, cx)),
            );
        let offers = match self.records.provider_declaration(&p.name) {
            Observed::Current { value } | Observed::AsOf { value, .. } => value.capabilities.has(Feature::Sizes),
            Observed::Unknown | Observed::NotKnown => false,
        };
        let mut body = v_flex()
            .gap(Space::XLarge)
            .child(
                v_flex()
                    .gap(Space::Small)
                    .child(header)
                    .children(kind.map(|kind| div().text_color(look::colors(cx).text_muted).child(kind))),
            )
            .children(self.state.read(cx).feedback.message(cx));
        let sizes = offers && self.state.read(cx).sizes;
        if offers {
            let mut tabs = look::bar(look::BarKind::Tabs, look::BarSize::Regular);
            for (tab, label) in [(false, "General"), (true, "Machine sizes")] {
                let state = self.state.clone();
                tabs = tabs.child(look::tab(label, label, look::TabWidth::Fits).showing(tab == sizes).on_click(
                    move |_, _, cx| {
                        state.update(cx, |s, cx| {
                            s.sizes = tab;
                            cx.notify();
                        });
                    },
                ));
            }
            body = body.child(tabs);
        }
        body.child(if sizes { self.sizes(p, window, cx) } else { self.general(p, window, cx) })
    }
}
