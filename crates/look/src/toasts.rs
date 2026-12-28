//! One outcome in the window's stack. The window owns placement and dismissal.

use gpui_kit::assets::IconName;
use gpui_kit::base::Toast as KitToast;
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ClickEvent, ElementId, HighlightStyle, Hsla, IntoElement, ParentElement as _, RenderOnce, SharedString,
    Styled, StyledText, Window, div, px,
};

use crate::named::named;
use crate::{
    Button, ButtonKind, Colors, ControlSize, Corner, QUOTE_RULE, Shaped as _, Space, Strength, Type, Typeset as _,
    colors,
};

named! {
    /// What happened, independent of how long the toast stays open.
    ToastKind {
        /// Work failed and needs recovery.
        Error,
        /// Something needs attention but the work is intact.
        Warning,
        /// A result worth confirming, such as the end of a wait.
        Success,
        /// Context that needs no action.
        Information,
    }
}

impl ToastKind {
    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 2] {
        let role = match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Success => "done",
            Self::Information => "information",
        };
        [format!("{self:?}"), role.to_string()]
    }

    fn edge(self, c: &Colors) -> Hsla {
        match self {
            Self::Error => c.error,
            Self::Warning => c.warning,
            Self::Success => c.done,
            Self::Information => c.information,
        }
    }
}

#[must_use]
#[derive(IntoElement)]
pub struct Toast {
    id: ElementId,
    kind: ToastKind,
    outcome: SharedString,
    detail: Option<SharedString>,
    pub(crate) dismiss: Button,
    action: Option<Button>,
}

pub fn toast(id: impl Into<ElementId>, kind: ToastKind, outcome: impl Into<SharedString>) -> Toast {
    let outcome = outcome.into();
    let dismiss = crate::icon_button("dismiss", ButtonKind::Quiet, ControlSize::Small, IconName::Close)
        .accessibility_label(format!("Dismiss notice. {outcome}"));
    Toast { id: id.into(), kind, outcome, detail: None, dismiss, action: None }
}

impl Toast {
    pub const WIDTH: gpui_kit::Pixels = px(248.0);

    /// Continue the outcome in quieter text, with a space between the two.
    pub fn detail(mut self, words: impl Into<SharedString>) -> Self {
        self.detail = Some(words.into());
        self
    }

    /// Closing the message leaves the underlying work in place.
    pub fn on_dismiss(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.dismiss = self.dismiss.on_click(handler);
        self
    }

    /// A single way back to the work, below the message.
    pub fn action(mut self, button: Button) -> Self {
        self.action = Some(button);
        self
    }

    fn message(&self) -> SharedString {
        match &self.detail {
            Some(detail) => format!("{} {detail}", self.outcome).into(),
            None => self.outcome.clone(),
        }
    }
}

impl RenderOnce for Toast {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = colors(cx);
        let message = self.message();
        let outcome = HighlightStyle { color: Some(c.text), ..HighlightStyle::default() };
        let text = StyledText::new(message.clone()).with_highlights([(0..self.outcome.len(), outcome)]);
        // The two tones wrap as one sentence. Announce that same sentence once.
        let announcement = LiveRegion::new("outcome", message).absolute().size_0().overflow_hidden();
        let copy = v_flex()
            .min_w_0()
            .flex_1()
            .items_start()
            .gap(Space::Small)
            .child(div().typeset(Type::Body, window).text_color(c.text_muted).child(text));
        let with_action = self.action.is_some();
        // Allow half a step for the line's leading and the close button's own inset.
        let half_step = Space::XSmall.size() / 2.0;
        let row = h_flex()
            .w_full()
            .when(with_action, Styled::items_start)
            .pl(Space::Medium)
            .pr(Space::Small.size() - half_step)
            .py(Space::Medium.size() - half_step)
            .gap(Space::XSmall)
            .child(copy.children(self.action))
            .child(self.dismiss);
        let edge = div()
            .absolute()
            .inset_0()
            .corners(Corner::Card)
            .border_l(QUOTE_RULE)
            .border_color(Strength::XXStrong.of(self.kind.edge(c)));
        KitToast::new(self.id)
            .relative()
            .w(Self::WIDTH)
            .child(announcement)
            .child(crate::over(cx).w_full().child(row))
            .child(edge)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Context, IntoElement, Modifiers, Render, TestAppContext, Window};

    use super::{ToastKind, toast};
    use crate::{ButtonKind, Colors, Combination, ControlSize, button};

    #[test]
    fn the_spec_lists_every_kind_of_toast_in_order() {
        let kinds = ToastKind::ALL.iter().map(|kind| kind.written()).collect::<Vec<_>>();
        assert_eq!(crate::spec_table::rows::<2>("**Every kind of toast, by its name.**"), kinds);
    }

    #[test]
    fn each_toast_takes_its_edge_from_the_named_status_role() {
        let mut colors = Colors::dark();
        assert_eq!(colors.information, colors.text_muted);
        colors.text_muted = colors.text;
        for kind in ToastKind::ALL {
            let [_, name] = kind.written();
            let role = colors.roles().into_iter().find(|role| role.name == name).unwrap();
            assert_eq!(kind.edge(&colors), role.color);
        }
    }

    #[test]
    fn the_message_reads_as_one_sentence_with_or_without_detail() {
        let ready = toast("ready", ToastKind::Success, "Dictation is ready.");
        assert_eq!(ready.message().as_ref(), "Dictation is ready.");
        let failed = toast("save", ToastKind::Error, "Couldn’t save notes.md").detail("because the disk is full.");
        assert_eq!(failed.message().as_ref(), "Couldn’t save notes.md because the disk is full.");
    }

    #[derive(Default)]
    struct SetUp {
        opened: usize,
        closed: usize,
    }

    impl Render for SetUp {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let review = button("review", ButtonKind::Outlined, ControlSize::Small, "Review setup")
                .on_click(cx.listener(|setup, _, _, _| setup.opened += 1));
            toast("setup", ToastKind::Warning, "Gmail wasn’t added.")
                .detail("Sign-in timed out in roundhouse.")
                .action(review)
                .on_dismiss(cx.listener(|setup, _, _, _| setup.closed += 1))
        }
    }

    #[gpui_kit::test]
    fn closing_a_notice_and_returning_to_the_work_are_separate_actions(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| crate::apply(Combination::COMPUTER, cx));
        let (view, cx) = cx.add_window_view(|window, cx| {
            Combination::give_the_apps_to(window, cx);
            SetUp::default()
        });
        for (id, expected) in [("dismiss", (0, 1)), ("review", (1, 1))] {
            let point = cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                window.find(id).bounds().center()
            });
            cx.simulate_click(point, Modifiers::default());
            let calls = cx.update(|_, cx| (view.read(cx).opened, view.read(cx).closed));
            assert_eq!(calls, expected);
        }
    }
}
