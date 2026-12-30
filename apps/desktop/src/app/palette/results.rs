use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, IntoElement, ParentElement as _, Styled as _, Window, div, relative, rems,
};
use look::{ListRow, RowSize, Size, Space, Typeset as _};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::client::log::TranscriptGroup;

use super::controls::{detail, icon, key, matched};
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
        let group = self.group(at);
        let stacked = self.stacked_workspaces(window);
        let size = if stacked { Size::Inline } else { Size::Row };
        let mark = if choices::archived(w) {
            h_flex().w(size.width(window)).justify_center().child(icon(Lucide::Archive, window, cx)).into_any_element()
        } else {
            let work = client_ui::recorded_work(w);
            let signal = client_ui::workspace_signal(w);
            look::mark(signal, work, size, cx).into_any_element()
        };
        let row = row.listed(format!("{} {place}", w.label()));
        if stacked {
            let lines = self.workspace_lines(w, group, mark, project, window, cx);
            return row.wraps().child(lines).into_any_element();
        }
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
            .child(Self::branch(w, query, window, cx))
            .child(location)
            .child(detail(window, cx).flex_none().child(look::ago(w.last_active_at_ms(), look::now_ms(cx))))
            .into_any_element()
    }

    fn workspace_lines(
        &self,
        w: &WorkspaceRow,
        group: Option<&TranscriptGroup>,
        mark: AnyElement,
        project: &str,
        window: &Window,
        cx: &App,
    ) -> Div {
        let narrow = Self::narrow(window);
        let query = if group.is_some() { "" } else { self.text.trim() };
        let count = |group: &TranscriptGroup| {
            h_flex()
                .flex_none()
                .gap(if narrow { Space::XSmall } else { Space::Small })
                .child(icon(Lucide::MessagesSquare, window, cx))
                .child(detail(window, cx).child(group.count.to_string()))
        };
        let label = div().min_w_0().flex_1().truncate();
        let label = if group.is_some() {
            label.emphasis().child(w.label().to_owned())
        } else {
            label.child(matched(w.label(), query, cx))
        };
        let title = h_flex()
            .gap(Space::Small)
            .child(mark)
            .child(label)
            .when_some(group.filter(|_| !narrow), |row, g| row.child(count(g)));
        let age = group.map_or_else(|| w.last_active_at_ms(), |g| g.newest_ms);
        let origin = if narrow { location(project, w, query) } else { format!("{project}  /  {}", w.branch) };
        let info = h_flex()
            .gap(Space::Small)
            .when(narrow, |row| row.ml(Size::Inline.width(window) + Space::Small.size()))
            .child(
                detail(window, cx)
                    .min_w_0()
                    .truncate()
                    .when(!narrow, gpui_kit::Styled::flex_1)
                    .child(matched(&origin, query, cx)),
            )
            .when(group.is_none(), |row| {
                row.when_some(client_core::workspace_order::search::number(w), |r, num| {
                    r.child(detail(window, cx).flex_none().child(matched(&num, query, cx)))
                })
            })
            .when_some(group.filter(|_| narrow), |row, g| row.child(count(g)))
            .when(narrow, |row| row.child(div().flex_1()))
            .child(detail(window, cx).flex_none().child(look::ago(age, look::now_ms(cx))));
        v_flex().min_w_0().flex_1().gap(Space::XSmall).child(title).child(info)
    }

    fn branch(w: &WorkspaceRow, query: &str, window: &Window, cx: &App) -> Div {
        let number = client_core::workspace_order::search::number(w);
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
}

fn location(project: &str, w: &WorkspaceRow, query: &str) -> String {
    let branch = w.branch.as_str();
    if branch == w.name || !protocol::find::Needle::new(query).is_ok_and(|needle| needle.is_in(branch)) {
        format!("{project}  /  {}", w.name)
    } else if branch.strip_prefix(&w.name).is_some_and(|tail| tail.starts_with('/')) {
        format!("{project}  /  {branch}")
    } else {
        format!("{project}  /  {}  ·  {branch}", w.name)
    }
}
