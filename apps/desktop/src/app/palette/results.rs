use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    StatefulInteractiveElement as _, Styled as _, Window, div, relative, rems, uniform_list,
};
use look::{
    ButtonKind, ControlSize, Corner, Lined as _, ListRow, RowSize, Shaped as _, Size, Space, Type, Typeset as _,
};
use protocol::client::log::Exchange;
use protocol::find::transcript::TranscriptQuery;
use protocol::model::Workspace;

use super::controls::{detail, highlighted, icon, key, matched};
use super::{Choice, Palette, choices};

impl Palette {
    pub(super) fn row(&self, at: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(choice) = self.rows.get(at) else { return div().into_any_element() };
        let query = self.text.trim().trim_start_matches('>').trim();
        let row = look::list_row(("palette-choice", at), RowSize::Regular)
            .chosen(at == self.at)
            .on_click(cx.listener(move |p, event, window, cx| p.click(at, event, window, cx)));
        let command = |row: ListRow, name: &str, symbol, binding: Option<String>| {
            row.listed(name.to_owned())
                .child(icon(symbol, window, cx))
                .child(div().flex_1().min_w_0().truncate().child(matched(name, query, cx)))
                .children(binding.map(key))
        };
        match choice {
            Choice::Heading(title) => Self::heading(title, window, cx).into_any_element(),
            Choice::Run(i) => {
                let c = &self.commands[*i];
                command(row, &c.name, c.icon, c.binding.clone()).into_any_element()
            }
            Choice::Commands => command(row, "All commands…", Lucide::Menu, Some(">".into())).into_any_element(),
            Choice::Search if query.is_empty() || self.text.trim_start().starts_with('>') => {
                command(row, "Search transcripts…", Lucide::Search, crate::keys::primary(&crate::SearchTranscripts, cx))
                    .into_any_element()
            }
            Choice::Search => command(
                row,
                &format!("Search transcripts for “{query}”"),
                Lucide::Search,
                crate::keys::primary(&crate::ExpandPalette, cx),
            )
            .into_any_element(),
            Choice::Workspace(id) => self.workspace_row(id, row, at, window, cx),
        }
    }

    fn workspace_row(
        &self,
        id: &protocol::model::WorkspaceId,
        row: ListRow,
        at: usize,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let query = self.text.trim();
        let Some(w) = self.records.workspace(id) else { return div().into_any_element() };
        let project = self.records.project(&w.project_id).map_or("", |p| p.name.as_str());
        let place = format!("{project}  /  {}", w.name);
        let compact = self.group(at);
        let size = if compact.is_some() { Size::Inline } else { Size::Row };
        let mark = if choices::archived(w) {
            h_flex().w(size.width(window)).justify_center().child(icon(Lucide::Archive, window, cx)).into_any_element()
        } else {
            let work = client_ui::recorded_work(&self.records.workspace_pull_request(id));
            look::mark(client_ui::workspace_signal(w, self.records.sessions(id)), work, size, cx).into_any_element()
        };
        let row = row.listed(format!("{} {place}", w.label()));
        if let Some(group) = compact {
            let count = h_flex()
                .flex_none()
                .gap(Space::Small)
                .child(icon(Lucide::MessagesSquare, window, cx))
                .child(detail(window, cx).child(group.count.to_string()));
            let title = h_flex()
                .gap(Space::Small)
                .child(mark)
                .child(div().min_w_0().flex_1().truncate().emphasis().child(w.label().to_owned()))
                .child(count);
            let origin = detail(window, cx).min_w_0().flex_1().truncate().child(format!("{project}  /  {}", w.branch));
            let age = detail(window, cx).flex_none().child(look::ago(group.newest_ms, look::now_ms(cx)));
            let info = h_flex().gap(Space::Small).child(origin).child(age);
            row.wraps()
                .child(v_flex().min_w_0().flex_1().gap(Space::XSmall).child(title).child(info))
                .into_any_element()
        } else {
            let origin = if w.label() == w.name { project } else { &place };
            // Even a long project name leaves most of the row for the title. Keep the workspace end in view.
            let location = detail(window, cx)
                .flex_none()
                .max_w(relative(1.0 / 3.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_start()
                .child(matched(origin, query, cx));
            row.child(mark)
                .child(div().truncate().min_w_0().child(matched(w.label(), query, cx)))
                .child(self.branch(w, query, window, cx))
                .child(location)
                .child(detail(window, cx).flex_none().child(look::ago(w.last_active_at_ms(), look::now_ms(cx))))
                .into_any_element()
        }
    }

    fn branch(&self, w: &Workspace, query: &str, window: &Window, cx: &App) -> Div {
        let number = self.number(w);
        // Give the branch what's left after the title, down to a few letters and the PR number.
        h_flex()
            .flex_1()
            .gap(Space::Small)
            .when(w.branch.as_str() != w.name, |row| {
                let branch = detail(window, cx)
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_start()
                    .child(matched(w.branch.as_str(), query, cx));
                row.min_w(rems(if number.is_some() { 5.0 } else { 2.5 })).child(branch)
            })
            .when_some(number, |row, n| row.child(detail(window, cx).flex_none().child(matched(&n, query, cx))))
    }

    pub(super) fn results(&self, height: Pixels, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some(search) = &self.search else { return div() };
        let count = self.rows.len();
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
            return div().h(height).child(look::nothing_to_show(message.to_owned()));
        };
        let summary = self.summary(count, window, cx);
        let list = self.matching_workspaces(count, cx);
        let mut preview = v_flex().min_w_0().flex_1().bg(look::colors(cx).inset).p(Space::XLarge).gap(Space::Large);
        if let Some(w) = self.records.workspace(&group.workspace) {
            let position = format!("{} of {}", search.offset + 1, group.count);
            let head = self.preview_header(w, position, group.count > 1, window, cx);
            preview = preview.child(head);
            if let (Some(exchange), Some(found)) = (&search.exchange, &search.matches) {
                let body = exchange_text(exchange, &found.query, window, cx);
                let jump = look::button("go-to-message", ButtonKind::Outlined, ControlSize::Small, "Go to message")
                    .on_click(cx.listener(|p, _, window, cx| p.choose(window, cx)));
                let footer = h_flex()
                    .gap(Space::Small)
                    .when(choices::archived(w), |d| {
                        d.child(icon(Lucide::Archive, window, cx))
                            .child(detail(window, cx).child("Archived   ·   Read only"))
                    })
                    .when_some(self.number(w).filter(|_| !choices::archived(w)), |d, n| {
                        d.child(icon(Lucide::GitPullRequest, window, cx)).child(n)
                    })
                    .child(div().flex_1())
                    .child(jump);
                preview = preview
                    .child(
                        div()
                            .id(format!("exchange-{}-{}", exchange.chat, exchange.place.get()))
                            .min_h_0()
                            .flex_1()
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .child(footer);
            } else {
                preview = preview
                    .child(look::nothing_to_show(search.error.clone().unwrap_or_else(|| "Loading message…".into())));
            }
        }
        v_flex().child(summary).child(h_flex().items_stretch().h(height).child(list).child(preview))
    }

    fn matching_workspaces(&self, count: usize, cx: &mut Context<Self>) -> Div {
        let rows = uniform_list(
            "matching-workspaces",
            count,
            cx.processor(|p, range: std::ops::Range<usize>, window, cx| {
                range.map(|at| p.row(at, window, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll);
        v_flex().w(relative(0.35)).flex_none().p(Space::Small).line_right(cx).child(rows.size_full())
    }

    fn summary(&self, count: usize, window: &Window, cx: &App) -> Div {
        let total: u64 = (0..count).filter_map(|i| self.group(i)).map(|g| g.count).sum();
        let label = format!(
            "{total} {} in {count} {}",
            if total == 1 { "match" } else { "matches" },
            if count == 1 { "workspace" } else { "workspaces" }
        );
        detail(window, cx).px(Space::Large).py(Space::Small).line_under(cx).child(label)
    }

    fn preview_header(
        &self,
        w: &Workspace,
        position: String,
        more: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let project = self.records.project(&w.project_id).map_or("", |p| p.name.as_str());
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
            .child(div().truncate().typeset(Type::Heading, window).child(w.label().to_owned()));
        let step = |id: &'static str, symbol, label: &'static str, forward| {
            look::icon_button(id, ButtonKind::Quiet, ControlSize::Small, symbol)
                .off(!more)
                .accessibility_label(label)
                .on_click(cx.listener(move |p, _, _, cx| p.next_match(forward, cx)))
        };
        h_flex()
            .flex_none()
            .gap(Space::Small)
            .child(labels)
            .child(detail(window, cx).child(position))
            .child(step("prev-match", Lucide::ChevronUp, "Previous match", false))
            .child(step("next-match", Lucide::ChevronDown, "Next match", true))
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
