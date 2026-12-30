use std::rc::Rc;

use client_core::comparison::{self, Base, Choice, local_status};
use client_core::{ClientError, refusals};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::{VirtualListScrollHandle, v_virtual_list};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Div, InteractiveElement as _, MouseButton, ParentElement as _, Pixels,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, size,
};
use look::{ControlSize, FieldKind, IconSize, IconSizing as _, RowSize, Space, Type, Typeset as _};
use protocol::client::workspaces::WorkspacesClient;
use protocol::comparison::LocalBase;

use super::{ComparisonPanel, Picker};
use crate::replace_query;
use crate::review::Review;

impl ComparisonPanel {
    pub(super) fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker = Picker::Choosing { preview: None };
        self.focus.focus(window, cx);
        if self.selection.stacked() {
            self.reveal(self.selection.tip());
        }
        self.read_bases(cx);
    }

    fn search(&mut self, narrow: bool, window: &mut Window, cx: &mut Context<Self>) {
        let hint = if narrow { "Find a reference" } else { "Find a branch, tag or commit" };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        cx.subscribe(&input, |panel, _, event, cx| {
            if matches!(event, InputEvent::Change) && panel.reading.is_none() {
                panel.read_bases(cx);
            }
        })
        .detach();
        input.update(cx, |input, cx| input.focus(window, cx));
        self.picker = Picker::Searching { input, scroll: VirtualListScrollHandle::new() };
        cx.notify();
    }

    fn query(&self, cx: &App) -> String {
        self.picker.input().map_or_default(|input| input.read(cx).value().trim().to_owned())
    }

    pub(super) fn read_bases(&mut self, cx: &mut Context<Self>) {
        let (hub, id) = self.review.read(cx).source();
        let api: WorkspacesClient = hub.client();
        if let Picker::Searching { scroll, .. } = &self.picker {
            scroll.set_offset(gpui_kit::Point::default());
        }
        let text = self.query(cx);
        self.problem = None;
        let mut query = api.bases(id, text.clone());
        replace_query(&mut self.reading, &mut query, cx, move |panel, reply, cx| {
            panel.reading = None;
            let result = reply.map_err(ClientError::from).and_then(|outcome| outcome.into_result().map_err(Into::into));
            match result {
                Err(error) if error.is_unsupported() => panel.review.update(cx, Review::use_watched_changes),
                // One Git read at a time. Skip intermediate keystrokes and never show stale matches.
                _ if panel.picker.open() && text != panel.query(cx) => panel.read_bases(cx),
                Ok(menu) => panel.menu = menu,
                Err(error) => panel.problem = Some(refusals::couldnt("read comparison bases", &error)),
            }
            cx.notify();
        });
        cx.notify();
    }

    pub(super) fn references(&self) -> Vec<Choice> {
        if self.reading.is_some() || self.problem.is_some() {
            return Vec::new();
        }
        comparison::references(&self.menu)
    }

    fn update(&mut self, cx: &mut Context<Self>) {
        let Some(update) = self.menu.choices.local.as_ref().and_then(comparison::update) else { return };
        let (hub, id) = self.review.read(cx).source();
        let api: WorkspacesClient = hub.client();
        let this = cx.weak_entity();
        self.updating.start_outcome(
            || api.update_base(id, update).enqueue().unwrap_or_else(rrpc::CommandReply::failed),
            move |answer, cx| {
                let _ = this.update(cx, |panel, cx| {
                    if let Err(error) = answer {
                        if error.is_unsupported() {
                            panel.review.update(cx, Review::use_watched_changes);
                            return;
                        }
                        panel.problem = Some(refusals::couldnt("update the local branch", &error));
                        cx.notify();
                        return;
                    }
                    panel.review.update(cx, Review::refresh_after_base_change);
                    panel.read_bases(cx);
                });
            },
            cx,
        );
    }

    fn local_choice(&self, local: &LocalBase, window: &Window, cx: &Context<Self>) -> Div {
        let colors = look::colors(cx);
        let branch = &local.branch;
        let base = Base::branch(branch);
        let color = if local.behind > 0 { colors.warning } else { colors.text_muted };
        let name = h_flex()
            .gap(Space::Small)
            .child(div().min_w_0().truncate().child(branch.clone()))
            .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child("Local"));
        let label = v_flex()
            .min_w_0()
            .child(name)
            .child(div().truncate().typeset(Type::Detail, window).text_color(color).child(local_status(local)));
        let check = Icon::new(Lucide::Check).sized(IconSize::Small, window);
        let content = h_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::XSmall)
            .child(
                div()
                    .w(IconSize::Small.size(window))
                    .flex_none()
                    .when(self.selection.base() == &base, |d| d.child(check)),
            )
            .child(label);
        let row = look::list_row(format!("base-{branch}"), RowSize::Large).child(content).on_click(cx.listener(
            move |panel, _, window, cx| {
                panel.focus.focus(window, cx);
                panel.compare(base.clone(), cx);
            },
        ));
        let line = h_flex().child(div().flex_1().min_w_0().child(row)).when(local.behind > 0, |d| {
            let disabled = !comparison::can_update(local);
            let update = look::button("update-main", look::ButtonKind::Edged, ControlSize::Small, "Update")
                .off(disabled || self.updating.status(cx).is_waiting() || self.reading.is_some())
                .tooltip(if disabled {
                    format!("Update {branch} manually or compare against origin/{branch}")
                } else {
                    format!("Fast-forward local {branch} to origin/{branch} without changing the checked-out branch")
                })
                .on_click(cx.listener(|panel, _, _, cx| panel.update(cx)));
            d.pr(Space::XSmall).child(update)
        });
        v_flex().w_full().child(line)
    }

    fn choice(&self, base: Base, note: &'static str, window: &Window, cx: &Context<Self>) -> Div {
        if let Some(local) = &self.menu.choices.local
            && base == Base::branch(&local.branch)
        {
            return self.local_choice(local, window, cx);
        }
        let label = base.label();
        let check = Icon::new(Lucide::Check).sized(IconSize::Small, window);
        let row = look::list_row(format!("base-{note}-{label}"), RowSize::Small)
            .child(
                div()
                    .w(IconSize::Small.size(window))
                    .flex_none()
                    .when(&base == self.selection.base(), |d| d.child(check)),
            )
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(div().text_color(look::colors(cx).text_muted).typeset(Type::Detail, window).child(note))
            .on_click(cx.listener(move |panel, _, window, cx| {
                panel.focus.focus(window, cx);
                panel.compare(base.clone(), cx);
            }));
        v_flex().w_full().child(row)
    }

    fn matches(
        &self,
        results: Vec<Choice>,
        height: Pixels,
        scroll: &VirtualListScrollHandle,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui_kit::base::VirtualList {
        let ordinary = RowSize::Small.height(window);
        let mut sizes = vec![size(px(0.0), ordinary); results.len()];
        let mut total = ordinary * results.len();
        if let Some(local) = &self.menu.choices.local {
            let base = Base::branch(&local.branch);
            if let Some(index) = results.iter().position(|(b, _)| *b == base) {
                sizes[index].height = RowSize::Large.height(window);
                total += sizes[index].height - ordinary;
            }
        }
        let room = height - ordinary - ControlSize::Small.height(window) - Space::XSmall.size() * 2.0;
        v_virtual_list(cx.entity(), "base-matches", Rc::new(sizes), move |panel, range, window, cx| {
            range
                .map(|index| {
                    let (base, detail) = &results[index];
                    panel.choice(base.clone(), detail, window, cx)
                })
                .collect()
        })
        .track_scroll(scroll)
        .h(total.min(room))
    }

    fn choices(&self, narrow: bool, height: Pixels, window: &Window, cx: &Context<Self>) -> Div {
        let row = |id, icon, words| {
            look::list_row(id, RowSize::Small).child(Icon::new(icon).sized(IconSize::Small, window)).child(words)
        };
        let menu = v_flex().w_full().children(
            self.problem
                .as_deref()
                .map(|message| div().p(Space::Small).text_color(look::colors(cx).warning).child(message.to_owned())),
        );
        if let Picker::Searching { input, scroll } = &self.picker {
            let results = self.references();
            return menu
                .child(
                    row("back-to-bases", Lucide::ArrowLeft, "Diff base")
                        .on_click(cx.listener(|p, _, w, cx| p.open(w, cx))),
                )
                .child(
                    div().p(Space::XSmall).child(
                        look::field("filter-base", input, FieldKind::Boxed, ControlSize::Small)
                            .accessibility_label("Find a branch, tag or commit"),
                    ),
                )
                .when(results.is_empty() && self.problem.is_none(), |d| {
                    d.child(div().p(Space::Small).text_color(look::colors(cx).text_muted).child(
                        if self.reading.is_some() { "Looking up references…" } else { "No matching references" },
                    ))
                })
                .when(!results.is_empty(), |d| d.child(self.matches(results, height, scroll, window, cx)));
        }
        let line = || div().py(Space::XSmall).child(look::line());
        let more = if narrow { "Other reference…" } else { "Branch, tag or commit…" };
        menu.children(
            self.selection.options(&self.menu).into_iter().map(|(b, detail)| self.choice(b, detail, window, cx)),
        )
        .when(self.selection.edits(), |d| d.child(line()).child(self.choice(Base::Commit, "", window, cx)))
        .child(line())
        .child(
            row("find-base", Lucide::GitCompare, more)
                .on_click(cx.listener(move |p, _, w, cx| p.search(narrow, w, cx))),
        )
    }

    fn preview_at(&self, n: usize, width: Pixels, window: &Window, cx: &App) -> Div {
        let colors = look::colors(cx);
        let name = match self.selection.member(n) {
            Some(pr) => format!("#{} · {}", pr.number.get(), pr.title),
            None => self.selection.at(0).label(),
        };
        let tip = self.selection.at(self.selection.tip()).label();
        let range =
            if n + 1 == self.selection.tip() { tip } else { format!("{}–{tip}", self.selection.at(n + 1).label()) };
        let local = if self.selection.edits() { " and local edits" } else { "" };
        let bounds = self.scroll.bounds();
        let y = self.row_top(n) - self.offset();
        let y = (y - look::BarSize::Small.height(window) - Space::Medium.size())
            .min(bounds.size.height - px(110.0))
            .max(px(0.0));
        look::over(cx)
            .absolute()
            .top(y)
            .left(Space::Small)
            .p(Space::Small)
            .max_w(width - Space::Large.size())
            .child(div().emphasis().truncate().child(name))
            .child(div().text_color(colors.text_muted).child(format!("Includes {range}{local}")))
    }

    pub(super) fn menu(&self, width: Pixels, window: &Window, cx: &Context<Self>) -> Div {
        let limit = if self.menu.choices.local.is_some() { px(304.0) } else { px(282.0) };

        let layer = div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|p, _, _, cx| p.close(cx)));
        if let Some(n) = self.picker.preview() {
            return layer.child(self.preview_at(n, width, window, cx));
        }
        let height = (window.viewport_size().height - px(164.0)).max(px(130.0));
        let options = div().id("base-options").overflow_y_scroll().max_h(height).child(self.choices(
            width < px(260.0),
            height,
            window,
            cx,
        ));
        layer.child(
            look::over(cx)
                .absolute()
                .left(Space::Small)
                .top(Space::XSmall)
                .w((width - Space::Large.size()).min(limit))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .p(look::ROWS_INSET)
                .child(options),
        )
    }
}
