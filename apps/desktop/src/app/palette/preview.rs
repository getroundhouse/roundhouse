use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Div, InteractiveElement as _, ParentElement as _, Pixels, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, div, relative,
};
use look::{ButtonKind, ControlSize, Corner, Lined as _, RowSize, Shaped as _, Space, Type, Typeset as _};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::client::log::Exchange;
use protocol::find::transcript::TranscriptQuery;

use super::controls::{detail, highlighted, icon};
use super::search::step;
use super::{Palette, Search, choices};

pub(super) const GO_TO_MESSAGE: &str = "Go to message";
pub(super) const NEXT_MATCH: &str = "Next match";

impl Palette {
    pub(super) fn results(&self, height: Pixels, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some(search) = &self.search else { return div() };
        let Some(group) = self.group(self.at) else {
            let message = if self.text.trim().is_empty() {
                "Search prompts and replies across workspaces"
            } else if let Some(error) = &search.error {
                error.as_str()
            } else if search.matches.is_none() {
                "Searching transcripts…"
            } else {
                "No matching messages"
            };
            return div().h(height).child(look::nothing_to_show(message.to_owned()).id("transcript-search-status"));
        };
        let Some(workspace) = self.records.workspace(&group.workspace) else { return div() };
        if self.showing_preview(window) {
            // Match the height of five results, including their heading and padding.
            let page = Self::two_lines(window) * 5.0 + RowSize::Regular.height(window) + Space::Small.size() * 2.0;
            return self.exchange(workspace, search, window, cx).h(height.min(page));
        }
        let label = self.summary();
        if Self::narrow(window) {
            let heading = h_flex()
                .id("transcript-results")
                .test_support()
                .px(Space::Small)
                .h(RowSize::Regular.height(window))
                .justify_between()
                .child(detail(window, cx).emphasis().child("Transcripts"))
                .child(detail(window, cx).child(label));
            let count = f32::from(u16::try_from(self.rows.len()).unwrap_or(u16::MAX));
            let rows = self.list((Self::two_lines(window) * count).min(height), window, cx);
            return v_flex().p(Space::Small).child(heading).child(rows);
        }
        let summary = detail(window, cx).px(Space::Large).py(Space::Small).line_under(cx).child(label);
        let rows = self.list(height - Space::Small.size() * 2.0, window, cx);
        let list = v_flex().w(relative(0.35)).flex_none().p(Space::Small).line_right(cx).child(rows);
        let preview = self.exchange(workspace, search, window, cx).min_w_0().flex_1();
        v_flex().child(summary).child(h_flex().items_stretch().h(height).child(list).child(preview))
    }

    fn summary(&self) -> String {
        let count = self.rows.len();
        let total: u64 = (0..count).filter_map(|i| self.group(i)).map(|g| g.count).sum();
        format!(
            "{total} {} in {count} {}",
            if total == 1 { "match" } else { "matches" },
            if count == 1 { "workspace" } else { "workspaces" }
        )
    }

    fn exchange(&self, w: &WorkspaceRow, search: &Search, window: &Window, cx: &mut Context<Self>) -> Div {
        let narrow = Self::narrow(window);
        let preview = v_flex()
            .bg(look::colors(cx).inset)
            .p(if narrow { Space::Large } else { Space::XLarge })
            .gap(Space::Large)
            .child(self.preview_header(w, window, cx));
        let (Some(exchange), Some(found)) = (&search.exchange, &search.matches) else {
            let message = search.error.clone().unwrap_or_else(|| "Loading message…".into());
            return preview.child(look::nothing_to_show(message).id("transcript-search-status"));
        };
        let body = div()
            .id(format!("exchange-{}-{}", exchange.chat, exchange.place.get()))
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .child(exchange_text(exchange, &found.query, window, cx));
        preview.child(body).when(!narrow, |preview| {
            preview.child(
                Self::status(h_flex().gap(Space::Small), w, window, cx).child(div().flex_1()).child(Self::jump(cx)),
            )
        })
    }

    fn preview_header(&self, w: &WorkspaceRow, window: &Window, cx: &mut Context<Self>) -> Div {
        let project = self.records.project(&w.project_id).map_or("", |p| p.name.as_str());
        let title = div().typeset(Type::Heading, window).child(w.label().to_owned());
        if Self::narrow(window) {
            let info = h_flex()
                .gap(Space::Small)
                .child(detail(window, cx).min_w_0().truncate().child(format!("{project}  /  {}", w.name)))
                .child(div().flex_1());
            return v_flex().gap(Space::XSmall).child(Self::status(info, w, window, cx)).child(title.line_clamp(2));
        }
        let source = if w.branch.as_str() == w.name || w.label() == w.name {
            format!("{project}  /  {}", w.branch)
        } else {
            format!("{project}  /  {}  /  {}", w.name, w.branch)
        };
        let labels = v_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::XSmall)
            .child(detail(window, cx).truncate().child(source))
            .child(title.truncate());
        self.match_controls(h_flex().flex_none().gap(Space::Small).child(labels), window, cx)
    }

    fn status(row: Div, w: &WorkspaceRow, window: &Window, cx: &App) -> Div {
        if choices::archived(w) {
            let label = if Self::narrow(window) { "Read only" } else { "Archived   ·   Read only" };
            row.child(icon(Lucide::Archive, window, cx)).child(detail(window, cx).child(label))
        } else if let Some(number) = client_core::workspace_order::search::number(w) {
            let row = row.child(icon(Lucide::GitPullRequest, window, cx));
            if Self::narrow(window) { row.child(detail(window, cx).child(number)) } else { row.child(number) }
        } else {
            row
        }
    }

    pub(super) fn jump(cx: &Context<Self>) -> look::Button {
        look::button("go-to-message", ButtonKind::Outlined, ControlSize::Small, GO_TO_MESSAGE)
            .on_click(cx.listener(|p, _, window, cx| p.choose(window, cx)))
    }

    pub(super) fn match_controls(&self, row: Div, window: &Window, cx: &Context<Self>) -> Div {
        let (Some(group), Some(search)) = (self.group(self.at), &self.search) else { return row };
        let button = |id: &'static str, symbol, label: &'static str, forward| {
            look::icon_button(id, ButtonKind::Quiet, ControlSize::Small, symbol)
                .off(step(search.offset, group.count, forward).is_none())
                .accessibility_label(label)
                .on_click(cx.listener(move |p, _, window, cx| p.next_match(forward, window, cx)))
        };
        // Past the last match there's no position to give, and the preview says the match has gone.
        row.when(search.offset < group.count, |row| {
            row.child(detail(window, cx).child(format!("{} of {}", search.offset + 1, group.count)))
        })
        .child(button("prev-match", Lucide::ChevronUp, "Previous match", false))
        .child(button("next-match", Lucide::ChevronDown, NEXT_MATCH, true))
    }
}

fn exchange_text(exchange: &Exchange, query: &TranscriptQuery, window: &Window, cx: &App) -> Div {
    let message = |text: &str, hit: bool| {
        let ranges = if hit { query.highlights(text) } else { Vec::new() };
        highlighted(text, ranges.into_iter(), cx)
    };
    let speaker = |name: &'static str, hit: bool| {
        if !hit {
            return detail(window, cx).child(name);
        }
        let age = look::ago(exchange.at_ms, look::now_ms(cx));
        let time = look::day_and_time(exchange.at_ms, cx).map_or_else(String::new, |when| format!("   ·   {when}"));
        detail(window, cx).child(format!("{name}   ·   {age}{time}"))
    };
    v_flex()
        .gap(Space::Large)
        .when_some(exchange.prompt.as_deref(), |col, text| {
            col.child(
                v_flex()
                    .gap(Space::Small)
                    .child(speaker(if exchange.from_agent { "Agent" } else { "You" }, !exchange.matched_reply))
                    .child(
                        div()
                            .p(Space::Medium)
                            .corners(Corner::Card)
                            .bg(look::colors(cx).prompt)
                            .child(message(text, !exchange.matched_reply)),
                    ),
            )
        })
        .when_some(exchange.reply.as_deref(), |col, text| {
            col.child(
                v_flex()
                    .gap(Space::Small)
                    .child(speaker("Agent", exchange.matched_reply))
                    .child(message(text, exchange.matched_reply)),
            )
        })
}
