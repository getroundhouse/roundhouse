use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window};

use super::SwitchKind;
use crate::{Button, ButtonKind, ControlSize, Corner, Shaped as _, Space, button, colors, icon_button};

/// [`Switch::words`] and [`Switch::icon`] add its segments, in order.
pub fn switch(kind: SwitchKind) -> Switch {
    Switch { kind, segments: Vec::new(), off: false }
}

#[derive(IntoElement)]
pub struct Switch {
    kind: SwitchKind,
    segments: Vec<Button>,
    off: bool,
}

impl Switch {
    /// Disable all choices together while a change is waiting for the hub.
    #[must_use]
    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }

    fn segment_size(&self) -> ControlSize {
        match self.kind {
            SwitchKind::Tracked => ControlSize::Small,
            SwitchKind::Trackless => ControlSize::Regular,
        }
    }

    #[must_use]
    pub fn words(
        mut self,
        id: impl Into<ElementId>,
        words: impl Into<SharedString>,
        chosen: bool,
        choose: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        let segment = button(id, ButtonKind::Borderless, self.segment_size(), words);
        self.segments.push(segment.on(chosen).on_click(move |_, window, cx| choose(window, cx)));
        self
    }

    /// `called` is what it says while the pointer rests on it, and to assistive apps.
    #[must_use]
    pub fn icon(
        mut self,
        id: impl Into<ElementId>,
        icon: impl Into<Icon>,
        called: &'static str,
        chosen: bool,
        choose: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        let segment = icon_button(id, ButtonKind::Borderless, self.segment_size(), icon).tooltip(called);
        self.segments.push(segment.on(chosen).on_click(move |_, window, cx| choose(window, cx)));
        self
    }
}

impl Switch {
    /// Gives the segment added last a tooltip.
    #[must_use]
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        if let Some(segment) = self.segments.pop() {
            self.segments.push(segment.tooltip(tooltip));
        }
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let switch = h_flex().flex_none();
        let segments = self.segments.into_iter().map(|button| button.off(self.off));
        match self.kind {
            SwitchKind::Tracked => {
                // The room that makes the track as tall as a regular button, around and between its small segments.
                let room = (ControlSize::Regular.height(window) - ControlSize::Small.height(window)) / 2.0;
                switch.p(room).gap(room).corners(Corner::Control).bg(colors(cx).raised).children(segments)
            }
            SwitchKind::Trackless => switch.gap(Space::XSmall).children(segments),
        }
    }
}
