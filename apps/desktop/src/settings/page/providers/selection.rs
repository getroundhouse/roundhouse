//! The same selection opens beside the list or on its own page, depending on the room left by navigation.
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Lined as _, RowSize, Space, Type, Typeset as _};
use protocol::model::ConfiguredProvider;

use super::super::layout::{self, LIST_WIDTH};
use super::management::Editor;
use super::provider_rows;

impl Editor {
    pub(super) fn content(&self, width: Pixels, window: &mut Window, cx: &mut App) -> (Pixels, Div) {
        let providers = provider_rows::ordered(self.records.providers());
        let selected = self.selection.read(cx).as_ref();
        let current = providers.iter().copied().find(|p| Some(&p.name) == selected);
        let beside = LIST_WIDTH + Space::XXLarge.size();
        let body = v_flex().gap(Space::XXLarge);
        // A removal can reach the window before or after its reply. Follow the list that is on screen.
        if selected.is_some() && current.is_none() {
            self.open(None, cx);
        }
        match (providers.as_slice(), current) {
            ([only], _) => {
                let header = self.header(window, cx).pb(Space::XLarge).line_under(cx);
                (layout::FORM, body.child(header).child(self.detail(only, window, cx)))
            }
            ([first, ..], _) if layout::fits_beside_list(width) => {
                // Keep this provider open when the default changes or the window narrows.
                let active = current.unwrap_or_else(|| {
                    self.open(Some(first.name.clone()), cx);
                    first
                });
                let list = self.choices(&providers, active, window, cx);
                let detail = self.detail(active, window, cx).flex_1().min_w_0();
                let split = h_flex().items_stretch().gap(Space::XXLarge).child(list).child(detail);
                (beside + layout::FORM, body.child(self.overview(window, cx)).child(split))
            }
            (_, Some(p)) => {
                let editor = self.clone();
                let back =
                    look::button("all-connections", ButtonKind::Quiet, ControlSize::Regular, "Machine providers")
                        .icon(Lucide::ArrowLeft)
                        .on_click(move |_, _, cx| editor.open(None, cx));
                let detail = self.detail(p, window, cx);
                (layout::FORM, v_flex().gap(Space::XLarge).child(h_flex().child(back)).child(detail))
            }
            (_, None) => {
                let rows = self.destinations(&providers, width, window, cx);
                let list = body
                    .child(self.overview(window, cx))
                    .children(self.state.read(cx).feedback.message(cx))
                    .child(rows);
                (layout::FORM, list)
            }
        }
    }

    fn overview(&self, window: &Window, cx: &App) -> Div {
        v_flex().gap(Space::Small).child(self.header(window, cx)).child(self.default_row(window, cx))
    }

    fn header(&self, window: &Window, cx: &App) -> Div {
        let editor = self.clone();
        let unlocked = self.records.providers().iter().any(|p| p.settings.is_some());
        layout::header(
            "Machine providers",
            look::button("add-provider", ButtonKind::Main, ControlSize::Regular, "Add provider")
                .icon(Lucide::Plus)
                .off(!unlocked || self.disabled(cx))
                .on_click(move |_, window, cx| editor.add(window, cx)),
            window,
        )
    }

    fn access(&self, p: &ConfiguredProvider) -> String {
        match p.settings.as_ref().and_then(|s| s.project.as_ref()) {
            Some(id) => self
                .records
                .project(id)
                .map_or_else(|| "Missing project".into(), |project| format!("{} only", project.name)),
            None => "All projects".into(),
        }
    }

    fn choices(
        &self,
        providers: &[&ConfiguredProvider],
        active: &ConfiguredProvider,
        window: &Window,
        cx: &App,
    ) -> Div {
        let mut list = layout::rail(cx).gap(Space::XSmall);
        for p in providers {
            let name = p.name.clone();
            let editor = self.clone();
            let chosen = name == active.name;
            let icon = if name.is_local() { Lucide::HardDrive } else { Lucide::Server };
            let (title, _) = provider_rows::identity(&self.records, p, false);
            let status = if chosen {
                self.state.read(cx).feedback.status(p.status)
            } else {
                provider_rows::connection(p.status)
            };
            let access = self.access(p);
            let info = provider_rows::details(&self.records, p, false);
            let label = match &info {
                Some(detail) => format!("{title}, {detail}, {access}, {status}"),
                None => format!("{title}, {access}, {status}"),
            };
            let colors = look::colors(cx);
            let text =
                v_flex().flex_1().min_w_0().gap(Space::XSmall).child(div().truncate().emphasis().child(title)).child(
                    div()
                        .truncate()
                        .typeset(Type::Detail, window)
                        .text_color(colors.text_muted)
                        .child(info.unwrap_or(access)),
                );
            let cells = h_flex()
                .gap(Space::Medium)
                .flex_1()
                .min_w_0()
                .child(Icon::new(icon).sized(IconSize::Large, window).text_color(colors.text_muted))
                .child(text)
                .children(provider_rows::status_icon(status, window, cx));
            let row = look::list_row(format!("provider-{name}"), RowSize::Large)
                .listed(label.clone())
                .tooltip(label)
                .chosen(chosen)
                .wraps()
                .on_click(move |_, _, cx| {
                    if !chosen {
                        editor.open(Some(name.clone()), cx);
                    }
                })
                .child(cells);
            list = list.child(row);
        }
        list
    }

    fn destinations(&self, providers: &[&ConfiguredProvider], width: Pixels, window: &Window, cx: &App) -> Div {
        if providers.is_empty() {
            return v_flex().child(look::nothing_to_show("No providers available"));
        }
        let wide = width >= px(570.0);
        let mut rows = v_flex().child(provider_rows::headings(false, wide, window, cx));
        for p in providers {
            let editor = self.clone();
            let name = p.name.clone();
            rows = rows.child(provider_rows::row(
                &self.records,
                p,
                (self.access(p), provider_rows::connection(p.status)),
                wide,
                window,
                cx,
                move |_, _, cx| editor.open(Some(name.clone()), cx),
            ));
        }
        rows
    }
}
