use gpui_kit::base::Popover;
use gpui_kit::{
    Anchor, AnyElement, App, Bounds, FocusHandle, IntoElement, ParentElement as _, Pixels, RenderOnce, ScrollHandle,
    Styled as _, Subscription, Window, div, px,
};
use look::Space;

use super::Transcript;
use super::connection::{RetrySite, card, warning};

impl Transcript {
    /// Keep the focus listener on the tab so it survives the frame that removes the warning.
    pub fn connection_tab(&self, tab: look::Tab, selected: bool, scroll: &ScrollHandle, width: Pixels) -> AnyElement {
        ConnectionTab {
            id: self.list_id.clone(),
            tab,
            selected,
            scroll: scroll.clone(),
            width,
            button: self.retry_button(RetrySite::Tab),
        }
        .into_any_element()
    }
}

#[derive(IntoElement)]
struct ConnectionTab {
    id: String,
    tab: look::Tab,
    selected: bool,
    scroll: ScrollHandle,
    width: Pixels,
    button: Option<look::Button>,
}

struct Kept {
    trigger: FocusHandle,
    retry: FocusHandle,
    selected_at: Option<Pixels>,
    focused: bool,
    _restore: Subscription,
}

impl RenderOnce for ConnectionTab {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kept = window.use_keyed_state(format!("connection-focus-{}", self.id), cx, |window, cx| {
            let trigger = cx.focus_handle().tab_stop(true);
            let retry = cx.focus_handle().tab_stop(true);
            let restore = cx.on_focus_lost(window, |kept: &mut Kept, window, cx| {
                if (kept.trigger.is_focused(window) || kept.retry.is_focused(window))
                    && let Some(tab) = window.focus_lost_restore_target(cx)
                {
                    window.focus(&tab, cx);
                }
            });
            Kept { trigger, retry, selected_at: None, focused: false, _restore: restore }
        });
        let (trigger, retry, reveal) = kept.update(cx, |state, _| {
            let focused = self.button.is_some() && state.trigger.is_focused(window);
            let selected = self.selected && self.button.is_some();
            let reveal =
                (selected && state.selected_at.is_none_or(|width| self.width < width)) || (focused && !state.focused);
            state.selected_at = selected.then_some(self.width);
            state.focused = focused;
            (state.trigger.clone(), state.retry.clone(), reveal)
        });
        let Some(button) = self.button else { return self.tab };
        let inset = Space::Medium.size();
        let mut pane = Bounds::new(gpui_kit::Point::default(), window.viewport_size());
        pane.origin.x = self.scroll.bounds().left() - look::BarKind::Tabs.start().size() + inset;
        pane.size.width = self.width - inset * 2.0;
        let popover = Popover::new("connection-details")
            .anchor(Anchor::TopCenter)
            .boundary(pane)
            .offset(Space::Small.size())
            .track_focus(&retry)
            .trigger_with(move |open, window, cx| {
                warning(open, window, cx)
                    .track_focus(&trigger)
                    .on_press(move |_, window, cx| window.focus(&trigger, cx))
                    .into_any_element()
            })
            .content(move |_, window, cx| {
                let button = button.track_focus(&retry);
                div().w(px(296.0).min(pane.size.width)).child(card(button, window, cx))
            });
        let warning = div().flex_none().child(popover).on_children_prepainted(move |children, window, _| {
            if reveal {
                reveal_warning(&self.scroll, children[0], window);
            }
        });
        self.tab.after(warning)
    }
}

/// Reveal just the control if the tab itself is wider than the viewport. Leave subsequent scrolling alone.
fn reveal_warning(scroll: &ScrollHandle, button: Bounds<Pixels>, window: &mut Window) {
    let viewport = scroll.bounds();
    let mut offset = scroll.offset();
    let tab = (0..).map_while(|i| scroll.bounds_for_item(i)).find(|tab| tab.contains(&(button.center() - offset)));
    let target = match tab {
        Some(mut tab) if tab.size.width <= viewport.size.width => {
            tab.origin += offset;
            tab
        }
        _ => button,
    };
    let left = viewport.left() - target.left();
    let right = viewport.right() - target.right();
    let shift = left.max(px(0.0)) + right.min(px(0.0));
    if shift != px(0.0) {
        offset.x += shift;
        scroll.set_offset(offset);
        window.on_next_frame(|window, _| window.refresh());
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::Tabs;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        Context, IntoElement, ParentElement as _, Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
        TestAppContext, Window, px,
    };
    use look::Combination;

    struct Row {
        tabs: ScrollHandle,
        warning: bool,
        activated: bool,
        selected: bool,
    }

    impl Render for Row {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let tab = |name| look::tab(name, name, look::TabWidth::Even);
            let button = super::super::connection::retry(false).on_click(cx.listener(|row, _, _, cx| {
                cx.stop_propagation();
                row.warning = false;
                cx.notify();
            }));
            let affected =
                tab("affected").showing(self.selected).on_click(cx.listener(|row, _, _, _| row.activated = true));
            let chat = super::ConnectionTab {
                id: "affected".into(),
                tab: affected,
                selected: self.selected,
                scroll: self.tabs.clone(),
                width: px(240.0),
                button: self.warning.then_some(button),
            };
            Tabs::new("tabs")
                .flex()
                .w(px(160.0))
                .h(px(40.0))
                .overflow_x_scroll()
                .track_scroll(&self.tabs)
                .child(tab("before"))
                .child(chat)
                .child(tab("after"))
        }
    }

    #[gpui_kit::test]
    fn an_overflowing_warning_returns_focus_to_its_tab_after_retry(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| look::apply(Combination::COMPUTER, cx));
        let (row, cx) = cx.add_window_view(|window, cx| {
            Combination::give_the_apps_to(window, cx);
            Row { tabs: ScrollHandle::new(), warning: true, activated: false, selected: true }
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.draw(cx).clear(cx);
            let bounds = window.find("chat-connection").bounds();
            assert!(bounds.left() >= px(0.0) && bounds.right() <= px(160.0), "{bounds:?}");
        });
        // Scrolling away should stick until this chat is selected again.
        row.update(cx, |row, cx| {
            row.tabs.set_offset(gpui_kit::Point::default());
            cx.notify();
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.draw(cx).clear(cx);
            assert!(window.find("chat-connection").bounds().left() > px(160.0));
        });
        for selected in [false, true] {
            row.update(cx, |row, cx| {
                row.selected = selected;
                cx.notify();
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.click("chat-connection", cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.find("retry-chat").bounds().right() < px(240.0));
            window.press("escape", cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.try_find("retry-chat").is_none());
            window.press("enter", cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.try_find("retry-chat").is_some());
            window.press("enter", cx);
        });
        cx.run_until_parked();
        assert!(row.read_with(cx, |row, _| !row.warning && !row.activated));
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.press("enter", cx);
        });
        cx.run_until_parked();
        assert!(row.read_with(cx, |row, _| row.activated));
    }
}
