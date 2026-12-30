use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::v_virtual_list;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, MouseButton, MouseMoveEvent, ParentElement as _,
    Pixels, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, point, px, size,
};
use look::{Corner, Hand as _, Lined as _, Shaped as _, Sign, Space, Strength, Tooltipped as _, Type, Work};
use protocol::model::{ChecksRollup, StackMember};

use super::{ComparisonPanel, Picker, row};

pub(super) fn sign(member: &StackMember) -> Option<Sign> {
    match member.rollup {
        Some(ChecksRollup::Failed) => Some(Sign::Problem),
        Some(ChecksRollup::Passed) => Some(Sign::Ready),
        Some(ChecksRollup::Running) => Some(Sign::Waiting),
        None | Some(ChecksRollup::Unknown) => None,
    }
}

impl ComparisonPanel {
    pub fn home(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        self.selection.home();
        self.reveal(self.selection.checkout());
        self.close(cx);
        self.apply(cx);
    }

    fn press(&mut self, n: usize, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        if n > self.selection.top() {
            return;
        }
        match self.picker {
            Picker::Searching { .. } => self.close(cx),
            Picker::Choosing { .. } => {
                if n < self.selection.tip() {
                    self.compare(self.selection.at(n), cx);
                }
            }
            Picker::Closed => {
                if shift || n == 0 {
                    self.selection.span(self.selection.tip(), n);
                } else {
                    self.drag = Some(n);
                    self.selection.select(n);
                }
                self.apply(cx);
            }
        }
    }

    pub(super) fn navigate(&mut self, key: &str, shift: bool, cx: &mut Context<Self>) -> bool {
        let step = match key {
            "up" => 1,
            "down" => -1,
            "enter" => {
                let Some(n) = self.picker.preview() else {
                    return false;
                };
                self.compare(self.selection.at(n), cx);
                return true;
            }
            "home" => {
                self.home(cx);
                return true;
            }
            _ => return false,
        };
        let tip = self.selection.tip();
        let n = if self.picker.choosing() || shift {
            let current = self.picker.preview().or_else(|| self.selection.base_position()).unwrap_or(tip);
            let n = current.saturating_add_signed(step).clamp(0, tip - 1);
            if self.picker.choosing() {
                self.picker = Picker::Choosing { preview: Some(n) };
                cx.notify();
            } else {
                self.compare(self.selection.at(n), cx);
            }
            n
        } else {
            let n = tip.saturating_add_signed(step).clamp(1, self.selection.top());
            self.selection.select(n);
            self.apply(cx);
            n
        };
        self.reveal(n);
        true
    }

    fn checkout_link(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let branch = self.selection.branch();
        row::checkout(window, cx)
            .id("stack-checkout")
            .hand()
            .says(
                format!(
                    "Current branch · {branch}. Show workspace changes against {}.",
                    self.selection.workspace_base().label()
                ),
                window,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|p, _, window, cx| {
                    if !p.picker.open() {
                        cx.stop_propagation();
                        p.focus.focus(window, cx);
                        p.home(cx);
                    }
                }),
            )
            .test_support()
            .into_any_element()
    }

    fn contents(&self, n: usize, window: &Window, cx: &Context<Self>) -> gpui_kit::Div {
        let colors = look::colors(cx);
        let icon = if let Some(member) = self.selection.member(n) {
            if let Some(sign) = sign(member) {
                Icon::new(sign.icon()).text_color(sign.color(Work::Open, colors))
            } else {
                Icon::new(Lucide::GitPullRequest).text_color(colors.text_muted)
            }
        } else {
            Icon::new(Lucide::GitBranch).text_color(colors.text_faint)
        };
        let name = self.selection.at(n).label().trim_prefix("#").trim_prefix("origin/").to_owned();
        let checkout = n == self.selection.checkout();
        let selection = self.selection.highlight(n, self.picker.preview());
        let line = row::Row { name, icon, position: n, top: self.selection.top(), selection }.draw(window, cx);
        v_flex()
            .w_full()
            .flex_none()
            .child(line)
            .when(checkout, |d| d.child(self.checkout_link(window, cx)).pb(Space::XSmall))
    }

    fn row(&self, n: usize, pinned: bool, window: &Window, cx: &Context<Self>) -> AnyElement {
        let disabled = self.picker.choosing() && n >= self.selection.tip();
        let label = match self.selection.member(n) {
            None => format!("{} · Stack base", self.selection.at(0).label()),
            Some(pr) if n == self.selection.checkout() => format!(
                "#{} · {} · Checked out on {}. Click the number for committed changes.",
                pr.number.get(),
                pr.title,
                self.selection.branch()
            ),
            Some(pr) => format!("#{} · {}", pr.number.get(), pr.title),
        };
        let id = if pinned {
            "stack-pin".into()
        } else {
            format!("stack-{}", self.selection.at(n).label().trim_prefix("#"))
        };
        let hover = Strength::XXSoft.of(look::colors(cx).text);
        let row = div()
            .id(id)
            .w_full()
            .flex_none()
            .corners(Corner::Control)
            .hand_while(!disabled)
            .when(!disabled, |d| d.hover(|s| s.bg(hover)))
            .when(disabled && n > self.selection.tip(), |d| d.opacity(0.45))
            .child(self.contents(n, window, cx))
            .when(!self.picker.open(), |d| d.says(label, window))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, e: &gpui_kit::MouseDownEvent, w, cx| p.press(n, e.modifiers.shift, w, cx)),
            )
            .on_mouse_move(cx.listener(move |p, e: &MouseMoveEvent, _, cx| {
                if let Some(start) = p.drag
                    && e.pressed_button == Some(MouseButton::Left)
                {
                    p.selection.span(start, n);
                    p.apply(cx);
                }
            }))
            .on_hover(cx.listener(move |p, hovered: &bool, _, cx| {
                if let Picker::Choosing { preview } = &mut p.picker
                    && n < p.selection.tip()
                    && (*hovered || *preview == Some(n))
                {
                    *preview = hovered.then_some(n);
                    cx.notify();
                }
            }));
        row.test_support().into_any_element()
    }

    // Only Checkout is taller than a normal row. The row below it is always the stack base or another PR.
    pub(super) fn row_top(&self, n: usize) -> Pixels {
        let Some(ordinary) = self.sizes.last() else { return px(0.0) };
        let top = ordinary.height * (self.selection.top() - n);
        if n >= self.selection.checkout() {
            return top;
        }
        let checkout = self.selection.top() - self.selection.checkout();
        top + self.sizes[checkout].height - ordinary.height
    }

    // Wheel events can run past an edge. The list clamps the offset during layout, after the marker is drawn.
    pub(super) fn offset(&self) -> Pixels {
        let Some(last) = self.sizes.last() else { return px(0.0) };
        let end = self.row_top(0) + last.height - self.scroll.bounds().size.height;
        (-self.scroll.offset().y).min(end).max(px(0.0))
    }

    pub(super) fn reveal(&self, n: usize) {
        if self.sizes.len() != self.selection.top() + 1 {
            return;
        }
        let height = self.scroll.bounds().size.height;
        let top = self.row_top(n);
        let bottom = top + self.sizes[self.selection.top() - n].height;
        let offset = self.offset();
        let checkout = self.sizes[self.selection.top() - self.selection.checkout()].height;
        let pin = self.pinned(checkout);
        let marker = checkout + look::ROWS_INSET.size();
        let start = if matches!(pin, Some(Pin::Above)) { offset + marker } else { offset };
        let end = if matches!(pin, Some(Pin::Below)) { offset + height - marker } else { offset + height };
        if top < start || bottom > end {
            let target = (top - height * 0.5).max(px(0.0)).min(self.scroll.max_offset().y);
            self.scroll.set_offset(point(px(0.0), -target));
        }
    }

    fn pinned(&self, checkout_height: Pixels) -> Option<Pin> {
        let viewport = self.scroll.bounds().size.height;
        let top = self.row_top(self.selection.checkout()) - self.offset();
        if top < px(0.0) {
            return Some(Pin::Above);
        }
        (viewport > px(0.0) && top + checkout_height > viewport).then_some(Pin::Below)
    }

    pub(super) fn rail(&mut self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let colors = look::colors(cx);
        let height = row::SIZE.height(window);
        let checkout_height = height + Type::Detail.default_lines(window) + Space::XSmall.size();
        let count = self.selection.top() + 1;
        let checkout = self.selection.top() - self.selection.checkout();
        if self.sizes.len() != count
            || self.sizes[checkout].height != checkout_height
            || self.sizes[count - 1].height != height
        {
            let mut sizes = vec![size(px(0.0), height); count];
            sizes[checkout].height = checkout_height;
            self.sizes = Rc::new(sizes);
        }
        if self.scroll.bounds().size.height == px(0.0) {
            let entity = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                let _ = entity.update(cx, |_, cx| cx.notify());
            });
        }
        let pin = self.pinned(checkout_height);
        let rows = v_virtual_list(cx.entity(), "stack-rail", self.sizes.clone(), move |p, range, window, cx| {
            range
                .map(|index| {
                    if pin.is_some() && index == checkout {
                        div().h(checkout_height).into_any_element()
                    } else {
                        p.row(p.selection.top() - index, false, window, cx)
                    }
                })
                .collect()
        })
        .track_scroll(&self.scroll);
        let stack = v_flex().w_full().flex_1().min_h_0().py(look::ROWS_INSET).child(rows);
        let marker = pin.map(|edge| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .bg(colors.sidebar)
                .py(look::ROWS_INSET)
                .occlude()
                .when(matches!(edge, Pin::Above), |d| d.top_0().line_under(cx))
                .when(matches!(edge, Pin::Below), |d| d.bottom_0().line_over(cx))
                .child(self.row(self.selection.checkout(), true, window, cx))
        });
        v_flex()
            .relative()
            .flex_none()
            .w(self.rail_width())
            .h_full()
            .line_right(cx)
            .text_color(colors.text_muted)
            .child(stack)
            .children(marker)
            .on_mouse_up(MouseButton::Left, cx.listener(|p, _, _, _| p.drag = None))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|p, _, _, _| p.drag = None))
            .into_any_element()
    }
}

#[derive(Clone, Copy)]
enum Pin {
    Above,
    Below,
}
