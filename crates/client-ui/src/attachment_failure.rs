//! A file that never joined the draft. Its close button dismisses the explanation.

use gpui_kit::base::Popover;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{
    Button, ButtonKind, Chip, ChipSize, ControlSize, Corner, EDGE, Hand as _, IconSize, Input, Shaped as _, Space,
    Strength, Tooltipped as _, Type, Typeset as _,
};

#[derive(IntoElement)]
#[must_use]
pub struct FailedAttachment {
    id: ElementId,
    name: SharedString,
    reason: SharedString,
    dismiss: Button,
}

pub fn failed_attachment(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    reason: impl Into<SharedString>,
) -> FailedAttachment {
    let id = id.into();
    let name = name.into();
    let dismiss = look::icon_button((id.clone(), "dismiss"), ButtonKind::Quiet, ControlSize::Small, IconName::Close)
        .accessibility_label(format!("Dismiss error for {name}"))
        .tooltip("Dismiss error")
        .keeps_its_press();
    FailedAttachment { id, name, reason: reason.into(), dismiss }
}

impl FailedAttachment {
    pub fn on_dismiss(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.dismiss = self.dismiss.on_click(handler);
        self
    }
}

impl RenderOnce for FailedAttachment {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = look::colors(cx);
        let edge = Strength::Strong.of(c.error);
        let touch = Input::of(window) == Input::Touch;
        let label = format!("{} wasn’t attached. {}", self.name, self.reason);
        // Leave room for a portrait thumbnail next to the chip on a phone.
        let name = div()
            .min_w_0()
            .when(touch, |name| name.max_w(px(112.0)))
            .truncate()
            .typeset(Type::Body, window)
            .text_color(c.text)
            .child(self.name.clone());
        // Keep the short reason intact as a long filename gives way. The tooltip has the full text.
        let reason = div()
            .flex_none()
            .max_w(px(144.0))
            .truncate()
            .typeset(Type::Detail, window)
            .text_color(c.text_muted)
            .child(self.reason.clone());
        let words = h_flex()
            .id(self.id.clone())
            .min_w_0()
            .h_full()
            .gap(Chip::INSIDE)
            .pl(Space::Small)
            .whitespace_nowrap()
            .role(if touch { Role::Button } else { Role::Label })
            .aria_label(label.clone())
            .says(label, window)
            .hand_while(touch)
            .child(name)
            .child(div().flex_none().w(EDGE).h(IconSize::Regular.size(window)).bg(edge))
            .child(div().flex_none().typeset(Type::Detail, window).text_color(c.error).child("Failed"))
            .when(!touch, |row| row.child(reason))
            .test_support();
        let body = if touch {
            Popover::new((self.id, "explain"))
                .min_w_0()
                .anchor(Anchor::BottomLeft)
                .offset(Space::Small.size())
                .trigger_with(move |_, _, _| words.into_any_element())
                .content(move |_, _, _| attachment_details(self.name, self.reason))
                .into_any_element()
        } else {
            words.into_any_element()
        };
        h_flex()
            .flex_none()
            .max_w_full()
            .h(ChipSize::Regular.height(window))
            .gap(Chip::INSIDE)
            .corners(Corner::Control)
            .border(EDGE)
            .border_color(edge)
            .bg(Strength::XXSoft.of(c.error))
            .child(body)
            .child(self.dismiss)
    }
}

#[derive(IntoElement)]
struct Details {
    name: SharedString,
    reason: SharedString,
}

pub fn attachment_details(name: impl Into<SharedString>, reason: impl Into<SharedString>) -> impl IntoElement {
    Details { name: name.into(), reason: reason.into() }
}

impl RenderOnce for Details {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let message = format!("{} wasn’t attached", self.name);
        let body = v_flex().gap(Space::XSmall).child(div().typeset(Type::Body, window).child(message)).child(
            div()
                .id("attachment-error-reason")
                .role(Role::Label)
                .aria_label(self.reason.clone())
                .typeset(Type::Detail, window)
                .text_color(look::colors(cx).text_muted)
                .child(self.reason)
                .test_support(),
        );
        look::over(cx).w(px(300.0)).p(Space::Medium).child(body)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::attachment::AttachmentGroup;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Context, Render, TestAppContext};
    use look::Combination;

    use super::*;

    struct Draft {
        dismissed: bool,
    }

    const NAME: &str = "Screen recording of the window before the changes to the sidebar.mov";

    impl Render for Draft {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let chip = failed_attachment("file", NAME, "Over 100 MB")
                .on_dismiss(cx.listener(|draft, _, _, _| draft.dismissed = true));
            let files = AttachmentGroup::new("files")
                .gap(Space::Small)
                .when(Input::of(window) == Input::Touch, |files| files.child(div().flex_none().size(px(64.0))))
                .child(chip);
            v_flex().w(px(310.0)).h_full().justify_end().child(files)
        }
    }

    #[gpui_kit::test]
    fn a_long_filename_leaves_room_to_dismiss_the_error_on_desktop_and_phone(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| look::apply(Combination::COMPUTER, cx));
        let (view, cx) = cx.add_window_view(|window, cx| {
            Combination::give_the_apps_to(window, cx);
            Draft { dismissed: false }
        });
        for combination in [Combination::COMPUTER, Combination::PHONE] {
            view.update(cx, |view, _| view.dismissed = false);
            cx.update(|window, cx| {
                combination.give_to(window);
                window.draw(cx).clear(cx);
                let dismiss = window.find((ElementId::from("file"), "dismiss"));
                assert!(dismiss.bounds().right() <= px(310.0), "{:?}", dismiss.bounds());
                assert_eq!(dismiss.label().unwrap(), format!("Dismiss error for {NAME}"));
                assert_eq!(window.find("file").label().unwrap(), format!("{NAME} wasn’t attached. Over 100 MB"));
                window.click("file", cx);
            });
            cx.run_until_parked();
            assert!(!view.read_with(cx, |view, _| view.dismissed));
            cx.update(|window, cx| {
                let reason = window.try_find("attachment-error-reason");
                match combination.input {
                    Input::Touch => assert_eq!(reason.unwrap().label(), Some("Over 100 MB")),
                    Input::Pointer => assert!(reason.is_none()),
                }
                window.click((ElementId::from("file"), "dismiss"), cx);
            });
            cx.run_until_parked();
            assert!(view.read_with(cx, |view, _| view.dismissed));
        }
    }
}
