use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{MoveDown, MoveUp};
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, App, Context, Div, InteractiveElement as _, IntoElement, ListOffset, ParentElement as _, Pixels, Render,
    Styled as _, Window, div, list, px,
};
use look::{BarSize, ButtonKind, ControlSize, FieldKind, Lined as _, RowSize, Space, Type, Typeset as _};

use super::controls::{detail, key};
use super::preview::{GO_TO_MESSAGE, NEXT_MATCH};
use super::{Choice, Palette, Search, choices};

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh_if_needed(cx);
        let panel = look::over(cx)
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
            .on_action(cx.listener(|t, _: &crate::SearchTranscripts, window, cx| {
                if t.search.is_none() {
                    t.expand(window, cx);
                }
            }))
            .on_action(cx.listener(|t, _: &crate::OpenPalette, window, cx| t.return_to_quick(window, cx)))
            .on_action(cx.listener(|t, _: &crate::LeavePalette, window, cx| t.leave(window, cx)))
            .on_action(cx.listener(|t, _: &crate::FindNext, window, cx| t.next_match(true, window, cx)))
            .on_action(cx.listener(|t, _: &crate::FindPrevious, window, cx| t.next_match(false, window, cx)))
            .child(self.header(window, cx));
        let height = window.viewport_size().height;
        let available = (height * 0.7 - px(154.0)).max(px(80.0));
        let body = if self.search.is_some() {
            self.results(available.min(px(440.0)), window, cx)
        } else {
            // Two-line workspaces need more of the window. Leave the search action and footer in view.
            let limit = if Self::narrow(window) { (height * 0.85 - px(200.0)).max(px(80.0)) } else { available };
            self.quick_list(limit, window, cx)
        };
        panel.child(body).child(self.footer(window, cx))
    }
}

impl Palette {
    pub(super) fn narrow(window: &Window) -> bool {
        window.viewport_size().width < px(700.0)
    }

    pub(super) fn two_lines(window: &Window) -> Pixels {
        window.pixel_snap(Type::Body.default_lines(window))
            + window.pixel_snap(Type::Detail.default_lines(window))
            + Space::XSmall.size()
            + Space::Small.size() * 2.0
    }

    pub(super) fn stacked_workspaces(&self, window: &Window) -> bool {
        self.search.is_some() || Self::narrow(window)
    }

    fn row_height(&self, choice: &Choice, window: &Window) -> Pixels {
        if matches!(choice, Choice::Workspace(_)) && self.stacked_workspaces(window) {
            Self::two_lines(window)
        } else {
            RowSize::Regular.height(window)
        }
    }

    pub(super) fn list(&self, height: Pixels, window: &Window, cx: &mut Context<Self>) -> gpui_kit::List {
        if self.at < self.scrolling() && self.scroll.viewport_bounds().size.height.round() != height.round() {
            self.fit_selection(height, window);
        }
        list(self.scroll.clone(), cx.processor(|p, at, window, cx| p.row(at, window, cx))).w_full().h(height)
    }

    // On resize the list keeps its top row but still has the old row heights. Count back from the selection
    // with the new heights and move the top only as far as needed to keep the selection in view.
    fn fit_selection(&self, mut room: Pixels, window: &Window) {
        let top = self.scroll.logical_scroll_top();
        for at in (top.item_ix..=self.at).rev() {
            room -= self.row_height(&self.rows[at], window);
            if room < px(0.0) {
                if at > top.item_ix || -room > top.offset_in_item {
                    self.scroll.scroll_to(ListOffset { item_ix: at, offset_in_item: -room });
                }
                break;
            }
        }
    }

    fn quick_list(&self, limit: Pixels, window: &Window, cx: &mut Context<Self>) -> Div {
        let n = self.scrolling();
        let mut height = px(0.0);
        for choice in &self.rows[..n] {
            height += self.row_height(choice, window);
            if height >= limit {
                break;
            }
        }
        v_flex()
            .p(Space::Small)
            .gap(Space::Small)
            .child(self.list(height.min(limit), window, cx))
            .when(n < self.rows.len(), |d| d.child(look::line()).child(self.row(n, window, cx)))
    }

    fn header(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let expanded = self.search.is_some();
        let back = self.back.is_some();
        let field = look::field("palette-search", &self.field, FieldKind::Bare, ControlSize::Large)
            .accessibility_label("Search")
            .icon(IconName::Search)
            .grows();
        let narrow = Self::narrow(window);
        let preview = self.showing_preview(window);
        let filters = expanded || !self.text.trim_start().starts_with('>');
        let first = h_flex()
            .pr(Space::Large)
            .pl(Space::XSmall)
            .pt(Space::Medium)
            .pb(if narrow && filters { Space::XSmall } else { Space::Medium })
            .gap(Space::Small)
            .when(back && !preview, |row| {
                row.pl(Space::Medium).child(
                    look::icon_button("palette-back", ButtonKind::Quiet, ControlSize::Regular, Lucide::ArrowLeft)
                        .accessibility_label("Back to the palette")
                        .on_click(cx.listener(|t, _, window, cx| t.return_to_quick(window, cx))),
                )
            })
            .when(expanded && !narrow, |row| row.child(div().ml(Space::Small).emphasis().child("Transcripts")))
            .child(field)
            .when(filters && !narrow, |row| row.child(self.filters(cx)))
            .when(!back && !preview, |row| row.child(key("escape")));
        let header = v_flex().line_under(cx).child(first);
        if !narrow || !filters {
            return header;
        }
        let second = h_flex().px(Space::Small).pb(Space::Small).gap(Space::Small);
        if preview {
            let previous = look::button("to-results", ButtonKind::Quiet, ControlSize::Small, "Results")
                .icon(Lucide::ArrowLeft)
                .on_click(cx.listener(|p, _, window, cx| p.show_results(window, cx)));
            return header.child(self.match_controls(second.child(previous).child(div().flex_1()), window, cx));
        }
        header.child(second.child(self.filters(cx)))
    }

    fn footer(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let mut row = h_flex()
            .h(BarSize::Regular.height(window))
            .px(Space::Large)
            .line_over(cx)
            .gap(Space::Large)
            .typeset(Type::Detail, window)
            .text_color(look::colors(cx).text_muted);
        if let Some(search) = &self.search {
            return self.transcript_footer(row, search, window, cx);
        }
        if self.rows.iter().filter(|r| !matches!(r, Choice::Heading(_))).take(2).count() > 1 {
            row = row.child(arrows("Move"));
        }
        let action = match self.rows.get(self.at) {
            Some(Choice::Workspace(id)) if self.records.workspace(id).is_some_and(choices::archived) => {
                Some("View workspace")
            }
            Some(Choice::Workspace(_)) => Some("Open workspace"),
            Some(Choice::Search) => Some("Search transcripts"),
            Some(Choice::Commands) => Some("All commands"),
            Some(Choice::Run(i)) => Some(self.commands[*i].name.as_str()),
            Some(Choice::Heading(_)) | None => None,
        };
        let hint = if self.text.trim_start().starts_with('>') { hint("escape", "Close") } else { filters_hint() };
        enter(row.child(hint), action, cx)
    }

    fn transcript_footer(&self, row: Div, search: &Search, window: &Window, cx: &Context<Self>) -> Div {
        let narrow = Self::narrow(window);
        let group = self.group(self.at);
        let commands = || shortcut(&crate::OpenPalette, "Workspaces and commands", cx);
        if narrow && group.is_none() {
            return row.child(filters_hint()).child(div().flex_1()).children(commands());
        }
        let back = || hint("escape", "Back");
        let next = || group.filter(|g| g.count > 1).and_then(|_| shortcut(&crate::FindNext, NEXT_MATCH, cx));
        if self.showing_preview(window) {
            return row.child(back()).children(next()).child(div().flex_1()).when(search.exchange.is_some(), |row| {
                row.child(Self::jump(cx).after(look::key(look::KeyKind::Plain, "enter")))
            });
        }
        let row = row.when(self.rows.len() > 1, |row| row.child(arrows(if narrow { "Move" } else { "Workspace" })));
        let row = if narrow {
            row.children(shortcut(&crate::ExpandPalette, "Preview", cx))
        } else {
            row.children(next()).children(if self.back.is_some() { Some(back()) } else { commands() })
        };
        // The separate list can open a result while its exchange is still loading.
        enter(row, (narrow || search.exchange.is_some()).then_some(GO_TO_MESSAGE), cx)
    }

    pub(super) fn heading(title: &str, window: &Window, cx: &App) -> Div {
        h_flex()
            .h(RowSize::Regular.height(window))
            .px(Space::Small)
            .child(detail(window, cx).emphasis().child(title.to_owned()))
    }
}

fn arrows(label: &'static str) -> Div {
    h_flex().gap(Space::XSmall).child(key("up")).child(key("down")).child(label)
}

fn enter(row: Div, action: Option<&str>, cx: &App) -> Div {
    row.child(div().flex_1())
        .when_some(action, |row, label| row.child(hint("enter", label).text_color(look::colors(cx).text)))
}

fn filters_hint() -> Div {
    hint("tab", "Filters")
}

fn shortcut(action: &dyn Action, label: &str, cx: &App) -> Option<Div> {
    crate::keys::primary(action, cx).map(|key| hint(&key, label))
}

fn hint(binding: &str, label: &str) -> Div {
    h_flex().min_w_0().gap(Space::Small).child(key(binding.to_owned())).child(div().truncate().child(label.to_owned()))
}
