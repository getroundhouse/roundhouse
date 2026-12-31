use std::rc::Rc;

use client_core::comparison::{Base, Selection, local_status};
use client_core::records::InWorkspace;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::VirtualListScrollHandle;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Pixels, Render, Size, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{
    BarKind, BarSize, ButtonKind, ControlSize, Hand as _, IconSize, IconSizing as _, Space, Tooltipped as _, Type,
    Typeset as _, Work,
};
use protocol::comparison::BaseMenu;
use protocol::model::Observed;

use super::{rail, row};
use crate::review::Review;
use crate::{CommandHandle, QueryTask};

pub(super) enum Picker {
    Closed,
    Choosing { preview: Option<usize> },
    Searching { input: Entity<InputState>, scroll: VirtualListScrollHandle },
}

impl Picker {
    pub(super) fn open(&self) -> bool {
        !matches!(self, Self::Closed)
    }

    pub(super) fn choosing(&self) -> bool {
        matches!(self, Self::Choosing { .. })
    }

    pub(super) fn input(&self) -> Option<&Entity<InputState>> {
        if let Self::Searching { input, .. } = self { Some(input) } else { None }
    }

    pub(super) fn preview(&self) -> Option<usize> {
        if let Self::Choosing { preview } = self { *preview } else { None }
    }
}

pub struct ComparisonFiles {
    pub width: Pixels,
    pub controls: AnyElement,
    pub list: AnyElement,
}

type Files = Box<dyn Fn(&Window, &App) -> ComparisonFiles>;

/// The range, stack and base picker for a view of Changes. The app supplies its own file list.
pub struct ComparisonPanel {
    pub(super) review: Entity<Review>,
    pub(super) selection: Selection,
    files: Files,
    offered: bool,
    pub(super) menu: BaseMenu,
    pub(super) reading: Option<QueryTask>,
    checked_local: bool,
    pub(super) problem: Option<String>,
    pub(super) updating: CommandHandle,
    pub(super) picker: Picker,
    pub(super) focus: FocusHandle,
    pub(super) scroll: VirtualListScrollHandle,
    pub(super) sizes: Rc<Vec<Size<Pixels>>>,
    pub(super) drag: Option<usize>,
}

impl ComparisonPanel {
    pub fn new(
        shown: &InWorkspace,
        review: Entity<Review>,
        files: impl Fn(&Window, &App) -> ComparisonFiles + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&review, |panel, review, cx| {
            if review.read(cx).unsupported() {
                panel.reset(cx);
            } else {
                panel.check_local(cx);
            }
            cx.notify();
        })
        .detach();
        Self {
            review,
            files: Box::new(files),
            selection: Selection::new(shown),
            offered: shown.all().can_compare(&shown.workspace().id),
            menu: BaseMenu::default(),
            reading: None,
            checked_local: false,
            problem: None,
            updating: CommandHandle::new(cx),
            picker: Picker::Closed,
            focus: cx.focus_handle(),
            scroll: VirtualListScrollHandle::new(),
            sizes: Rc::default(),
            drag: None,
        }
    }

    fn available(&self, cx: &App) -> bool {
        self.offered && !self.review.read(cx).unsupported()
    }

    pub fn synchronize(&mut self, shown: &InWorkspace, cx: &mut Context<Self>) {
        self.offered = shown.all().can_compare(&shown.workspace().id);
        if self.selection.synchronize(Selection::new(shown)) {
            self.drag = None;
            self.close(cx);
        }
        if !self.available(cx) {
            self.reset(cx);
        }
        self.apply(cx);
        self.check_local(cx);
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.selection.home();
        self.drag = None;
        self.reading = None;
        self.checked_local = false;
        self.close(cx);
    }

    /// A cached summary mustn't launch the worker just to check a local branch.
    fn check_local(&mut self, cx: &mut Context<Self>) {
        let review = self.review.read(cx);
        if !review.worktree_readable() || !matches!(review.watched, Some(Observed::Current { .. })) {
            self.checked_local = false;
        } else if self.available(cx) && !self.checked_local && self.selection.base().local() {
            self.checked_local = true;
            if !self.picker.open() && self.reading.is_none() {
                self.read_bases(cx);
            }
        }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.picker = Picker::Closed;
        cx.notify();
    }

    pub(super) fn compare(&mut self, base: Base, cx: &mut Context<Self>) {
        if self.selection.set_base(base) {
            self.close(cx);
            self.apply(cx);
        }
    }

    pub(super) fn apply(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let range = self.selection.range();
        if self.review.read(cx).comparison() != range.as_ref() {
            self.review.update(cx, |review, cx| review.compare(range, cx));
        }
    }

    pub(super) fn rail_width(&self) -> Pixels {
        // The checkout label leaves room for three digits beside a status icon.
        row::WIDTH + px(9.0) * self.selection.digits().saturating_sub(3)
    }

    /// A committed comparison links to the PR it shows. The usual bar acts on the workspace.
    pub fn status(&self, clearance: Pixels, window: &Window, cx: &App) -> Option<AnyElement> {
        let pr = self.selection.committed()?;
        let size = look::ControlSize::Regular;
        let url = pr.url.clone();
        let button = look::button("pull-request", look::ButtonKind::Outlined, size, format!("#{}", pr.number.get()))
            .of_work(Work::Open)
            .tooltip(pr.title.clone())
            .after(Icon::new(Lucide::ArrowUpRight).sized(size.icon_with_words(), window))
            .on_click(move |_, _, cx| cx.open_url(&url));
        let sign = rail::sign(pr);
        let words = match sign {
            Some(look::Sign::Problem) => "Checks failed",
            Some(look::Sign::Waiting) => "Checks pending",
            Some(look::Sign::Ready) => "Checks passed",
            None => "Open",
        };
        let colors = look::colors(cx);
        Some(
            look::bar(look::BarKind::Words, look::BarSize::Regular)
                .id("pull-request-bar")
                .clear(px(0.0), clearance)
                .of_work(Work::Open)
                .child(button)
                .children(sign.map(|s| {
                    Icon::new(s.icon()).sized(look::IconSize::Small, window).text_color(s.color(Work::Open, colors))
                }))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .emphasis()
                        .text_color(look::Sign::words(sign, Work::Open, colors))
                        .child(words),
                )
                .into_any_element(),
        )
    }

    fn prompt(&self, width: Pixels, window: &Window, cx: &Context<Self>) -> look::Bar {
        let row = look::bar(BarKind::Words, BarSize::Small);
        let prompt = if self.selection.tip() == 1 {
            "Choose a base".into()
        } else if width < px(260.0) {
            format!("Below {}", self.selection.at(self.selection.tip()).label())
        } else {
            format!("Click a PR below {}", self.selection.at(self.selection.tip()).label())
        };
        let cancel = look::button("base-cancel", ButtonKind::Quiet, ControlSize::Small, "Cancel")
            .on_click(cx.listener(|p, _, _, cx| p.close(cx)));
        row.child(Icon::new(Lucide::ArrowLeft).sized(IconSize::Small, window))
            .child(
                div().min_w_0().truncate().when(width < px(260.0), |d| d.typeset(Type::Detail, window)).child(prompt),
            )
            .end(cancel)
    }

    fn picker(&self, width: Pixels, window: &Window, cx: &Context<Self>) -> AnyElement {
        let colors = look::colors(cx);
        let local = self
            .menu
            .choices
            .local
            .as_ref()
            .filter(|l| self.selection.base() == &Base::branch(&l.branch) && l.behind > 0);
        let hint = if let Some(local) = local {
            format!("{} · Update it or choose another base", local_status(local))
        } else {
            let tip = self.selection.tip_label();
            format!("Change diff base · {} → {tip}", self.selection.base().label())
        };
        h_flex()
            .id("diff-base")
            .hand()
            .min_w_0()
            .h_full()
            .gap(Space::XSmall)
            .text_color(colors.text_muted)
            .hover(|style| style.text_color(colors.text))
            .when(width >= px(260.0) || matches!(self.selection.base(), Base::Pr(_)), |d| {
                d.child(Icon::new(Lucide::GitCompare).sized(IconSize::Small, window))
            })
            .child(div().min_w_0().truncate().child(self.selection.base().label()))
            .when(local.is_some(), |d| {
                d.child(Icon::new(Lucide::TriangleAlert).sized(IconSize::Small, window).text_color(colors.warning))
            })
            .child(Icon::new(Lucide::ChevronDown).sized(IconSize::Small, window))
            .says(hint, window)
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|p, _, window, cx| {
                    if p.picker.open() {
                        p.close(cx);
                    } else {
                        p.open(window, cx);
                    }
                }),
            )
            .test_support()
            .into_any_element()
    }

    fn comparison(&self, controls: AnyElement, width: Pixels, window: &Window, cx: &Context<Self>) -> AnyElement {
        let stacked = self.available(cx) && self.selection.stacked();
        if self.picker.choosing() && stacked {
            return self.prompt(width, window, cx).into_any_element();
        }
        let tip = self.selection.tip_label();
        let show_tip = stacked && (!self.selection.edits() || (!self.selection.default_range() && width >= px(295.0)));
        let colors = look::colors(cx);
        h_flex()
            .flex_none()
            .w_full()
            .h(BarSize::Small.height(window))
            .px(if width < px(260.0) { Space::Small } else { Space::Medium })
            .gap(if width < px(260.0) { Space::XSmall } else { Space::Small })
            .typeset(Type::Detail, window)
            .when(self.available(cx), |d| d.child(self.picker(width, window, cx)))
            .when(show_tip, |d| d.child(div().flex_none().text_color(colors.text_muted).child(format!("→ {tip}"))))
            .child(div().flex_1())
            .child(controls)
            .into_any_element()
    }

    fn keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.available(cx) {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "escape" && self.picker.open() {
            self.close(cx);
            self.focus.focus(window, cx);
        } else if self.picker.input().is_some() && key == "enter" {
            if let Some((base, _)) = self.references().first() {
                self.compare(base.clone(), cx);
                self.focus.focus(window, cx);
            }
        } else if self.picker.input().is_none() && self.selection.stacked() {
            if !self.navigate(key, event.keystroke.modifiers.shift, cx) {
                return;
            }
        } else {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl Render for ComparisonPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ComparisonFiles { width, controls, list: changes } = (self.files)(window, cx);
        let rail = (self.available(cx) && self.selection.stacked()).then(|| self.rail(window, cx));
        let width = if rail.is_some() { width - self.rail_width() } else { width };
        let comparison = self.comparison(controls, width, window, cx);
        let overlay = self.picker.open().then(|| self.menu(width, window, cx));
        let list = if let Some(error) = self.review.read(cx).comparison_error() {
            v_flex()
                .p(Space::Medium)
                .gap(Space::Small)
                .child(error.to_owned())
                .child(
                    look::button("comparison-retry", ButtonKind::Edged, ControlSize::Small, "Retry")
                        .on_click(cx.listener(|p, _, _, cx| p.review.update(cx, crate::review::Review::refresh))),
                )
                .into_any_element()
        } else {
            changes
        };
        let files = div().relative().flex_1().min_h_0().child(list).children(overlay);
        h_flex()
            .size_full()
            .typeset(Type::Body, window)
            .text_color(look::colors(cx).text)
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .id("comparison")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::keys))
            .when(self.picker.open(), |d| d.on_mouse_down_out(cx.listener(|p, _, _, cx| p.close(cx))))
            .children(rail)
            .child(v_flex().flex_1().min_w_0().h_full().child(comparison).child(files))
            .into_any_element()
    }
}
