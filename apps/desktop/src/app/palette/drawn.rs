use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{MoveDown, MoveUp};
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px,
    uniform_list,
};
use look::{BarSize, ButtonKind, ControlSize, FieldKind, Lined as _, RowSize, Space, Type, Typeset as _};

use super::controls::{detail, key};
use super::{Choice, Palette, choices};

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let expanded = self.search.is_some();
        let mut panel = look::over(cx)
            .id("command-palette")
            .key_context("Palette")
            .w_full()
            .flex()
            .flex_col()
            .typeset(Type::Body, window)
            .capture_action(cx.listener(|t, _: &MoveDown, _, cx| {
                t.step(1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|t, _: &MoveUp, _, cx| {
                t.step(-1, cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|t, _: &crate::ExpandPalette, window, cx| t.expand(window, cx)))
            .on_action(cx.listener(|t, _: &crate::SearchTranscripts, window, cx| t.expand(window, cx)))
            .on_action(cx.listener(|t, _: &crate::OpenPalette, window, cx| t.return_to_quick(window, cx)))
            .on_action(cx.listener(|t, _: &crate::LeavePalette, window, cx| {
                if t.back.is_some() {
                    t.return_to_quick(window, cx);
                } else {
                    look::close_dialog(window, cx);
                }
            }))
            .on_action(cx.listener(|t, _: &crate::FindNext, _, cx| t.next_match(true, cx)))
            .on_action(cx.listener(|t, _: &crate::FindPrevious, _, cx| t.next_match(false, cx)))
            .child(self.header(cx));
        let available = (window.viewport_size().height * 0.7 - px(154.0)).max(px(80.0));
        if expanded {
            panel = panel.child(self.results(available.min(px(440.0)), window, cx));
        } else {
            let n = self.scrolling();
            let rows = uniform_list(
                "quick-choices",
                n,
                cx.processor(|p, range: std::ops::Range<usize>, window, cx| {
                    range.map(|at| p.row(at, window, cx)).collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.scroll);
            let count = f32::from(u16::try_from(n).unwrap_or(u16::MAX));
            let height = (RowSize::Regular.height(window) * count).min(available);
            let quick = v_flex()
                .p(Space::Small)
                .gap(Space::Small)
                .child(rows.h(height).w_full())
                .when(n < self.rows.len(), |d| d.child(look::line()).child(self.row(n, window, cx)));
            panel = panel.child(quick);
        }
        panel.child(self.footer(window, cx))
    }
}

impl Palette {
    fn header(&self, cx: &mut Context<Self>) -> Div {
        let expanded = self.search.is_some();
        let back = self.back.is_some();
        let field = look::field("palette-search", &self.field, FieldKind::Bare, ControlSize::Large)
            .accessibility_label("Search")
            .icon(IconName::Search)
            .grows();
        h_flex()
            .pr(Space::Large)
            .pl(Space::XSmall)
            .py(Space::Medium)
            .gap(Space::Small)
            .line_under(cx)
            .when(back, |row| {
                row.pl(Space::Medium).child(
                    look::icon_button("palette-back", ButtonKind::Quiet, ControlSize::Regular, Lucide::ArrowLeft)
                        .accessibility_label("Back to results")
                        .on_click(cx.listener(|t, _, window, cx| t.return_to_quick(window, cx))),
                )
            })
            .when(expanded, |row| row.child(div().ml(Space::Small).emphasis().child("Transcripts")))
            .child(field)
            .when(expanded || !self.text.trim_start().starts_with('>'), |row| row.child(self.filters(cx)))
            .when(!back, |row| row.child(key("escape")))
    }

    fn footer(&self, window: &Window, cx: &App) -> Div {
        let action = match self.rows.get(self.at) {
            Some(Choice::Workspace(_)) if self.search.is_some() => {
                self.search.as_ref().and_then(|s| s.exchange.as_ref()).map(|_| "Go to message")
            }
            Some(Choice::Workspace(id)) if self.records.workspace(id).is_some_and(choices::archived) => {
                Some("View workspace")
            }
            Some(Choice::Workspace(_)) => Some("Open workspace"),
            Some(Choice::Search) => Some("Search transcripts"),
            Some(Choice::Commands) => Some("All commands"),
            Some(Choice::Run(i)) => Some(self.commands[*i].name.as_str()),
            Some(Choice::Heading(_)) | None => None,
        };
        let hint = |binding: &str, label: &str| {
            h_flex()
                .min_w_0()
                .gap(Space::Small)
                .child(key(binding.to_owned()))
                .child(div().truncate().child(label.to_owned()))
        };
        let mut row = h_flex()
            .h(BarSize::Regular.height(window))
            .px(Space::Large)
            .line_over(cx)
            .gap(Space::Large)
            .typeset(Type::Detail, window)
            .text_color(look::colors(cx).text_muted);
        if self.rows.iter().filter(|r| !matches!(r, Choice::Heading(_))).take(2).count() > 1 {
            let movement = if self.search.is_some() { "Workspace" } else { "Move" };
            row = row.child(h_flex().gap(Space::XSmall).child(key("up")).child(key("down")).child(movement));
        }
        if self.search.is_some() {
            if self.group(self.at).is_some_and(|g| g.count > 1) {
                row = row.children(crate::keys::primary(&crate::FindNext, cx).map(|key| hint(&key, "Next match")));
            }
            if self.back.is_some() {
                row = row.child(hint("escape", "Back"));
            } else {
                row = row.children(
                    crate::keys::primary(&crate::OpenPalette, cx).map(|key| hint(&key, "Workspaces and commands")),
                );
            }
        } else if self.text.trim_start().starts_with('>') {
            row = row.child(hint("escape", "Close"));
        } else {
            row = row.child(hint("tab", "Filters"));
        }
        row.child(div().flex_1())
            .when_some(action, |row, action| row.child(hint("enter", action).text_color(look::colors(cx).text)))
    }

    pub(super) fn heading(title: &str, window: &Window, cx: &App) -> Div {
        h_flex()
            .h(RowSize::Regular.height(window))
            .px(Space::Small)
            .child(detail(window, cx).emphasis().child(title.to_owned()))
    }
}
