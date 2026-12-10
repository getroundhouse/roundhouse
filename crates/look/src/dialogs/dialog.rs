use std::rc::Rc;

use gpui_kit::component::dialog::{Dialog as KitDialog, DialogAction, DialogClose};
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};

use super::DialogWidth;
use crate::colors::colors;
use crate::controls::Button;
use crate::shape::{Corner, Shaped as _};
use crate::space::Space;
use crate::typography::{Type, Typeset as _};

/// Returns whether the dialog closes after it.
type Confirm = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

type Closed = Rc<dyn Fn(&mut Window, &mut App)>;

pub fn dialog(title: impl Into<SharedString>) -> Dialog {
    Dialog {
        title: title.into(),
        lead: None,
        body: Vec::new(),
        start: None,
        answers: Vec::new(),
        width: DialogWidth::Regular,
        on_confirm: None,
        on_close: None,
        careful: false,
    }
}

/// Built again each time it's drawn, so it can show what's changed. Make what it keeps, such as a field's state, before
/// opening it, not in `build`.
pub fn open_dialog(window: &mut Window, cx: &mut App, build: impl Fn(&mut Window, &mut App) -> Dialog + 'static) {
    window.open_dialog(cx, move |surface, window, cx| build(window, cx).drawn(surface, window, cx));
}

/// Closes the dialog as the app does once what it waited on has come, so what's done once someone closes it isn't.
pub fn close_dialog(window: &mut Window, cx: &mut App) {
    window.close_dialog(cx);
}

/// Whether a dialog is open and not on its way out.
pub fn dialog_open(window: &mut Window, cx: &mut App) -> bool {
    window.has_active_dialog(cx)
}

/// Closes every dialog, without what's done as someone closes one.
pub fn close_every_dialog(window: &mut Window, cx: &mut App) {
    window.close_all_dialogs(cx);
}

enum Answer {
    Closes(Button),
    Confirms(Button),
    Own(Button),
}

#[must_use]
pub struct Dialog {
    title: SharedString,
    lead: Option<SharedString>,
    body: Vec<AnyElement>,
    start: Option<AnyElement>,
    answers: Vec<Answer>,
    width: DialogWidth,
    on_confirm: Option<Confirm>,
    on_close: Option<Closed>,
    careful: bool,
}

impl Dialog {
    pub fn lead(mut self, lead: impl Into<SharedString>) -> Self {
        self.lead = Some(lead.into());
        self
    }

    pub fn start(mut self, element: impl IntoElement) -> Self {
        self.start = Some(element.into_any_element());
        self
    }

    /// Goes before the one that confirms it.
    pub fn closes(mut self, button: Button) -> Self {
        self.answers.push(Answer::Closes(button));
        self
    }

    /// Goes last. Enter does the same unless it's [`Self::careful`].
    pub fn confirms(mut self, button: Button) -> Self {
        self.answers.push(Answer::Confirms(button));
        self
    }

    /// Adds `button` to the answers, in the order it's added.
    pub fn answer(mut self, button: Button) -> Self {
        self.answers.push(Answer::Own(button));
        self
    }

    pub fn width(mut self, width: DialogWidth) -> Self {
        self.width = width;
        self
    }

    /// Makes Enter close it, keeping things as they are, so only its button confirms it, as quitting with something
    /// unsent asks.
    pub fn careful(mut self) -> Self {
        self.careful = true;
        self
    }

    /// Returns whether it closes then, as a field that's empty keeps it open. Without one, confirming closes it.
    pub fn on_confirm(mut self, confirm: impl Fn(&mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_confirm = Some(Rc::new(confirm));
        self
    }

    /// Runs `closed` as someone closes it, after what confirming does if they confirmed it. Nothing is done when the
    /// app closes it itself, with [`close_dialog`].
    pub fn on_close(mut self, closed: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(closed));
        self
    }

    fn laid_out(self, window: &Window, cx: &App) -> LaidOut {
        let colors = colors(cx);
        let (title, lead) = (self.title, self.lead);
        // Each with what it says for a test to read, as an assistive app does.
        let heading = v_flex()
            .gap(Space::XSmall)
            .child(
                div()
                    .id("dialog-title")
                    .aria_label(title.clone())
                    .typeset(Type::Heading, window)
                    .text_color(colors.text)
                    .child(title)
                    .test_support(),
            )
            .children(lead.map(|lead| {
                div()
                    .id("dialog-lead")
                    .aria_label(lead.clone())
                    .text_color(colors.text_muted)
                    .child(lead)
                    .test_support()
            }));
        let content = v_flex().gap(Space::Large).child(heading).children(self.body).into_any_element();
        let (on_confirm, on_close, careful) = (self.on_confirm, self.on_close, self.careful);
        // The kit's wrappers that close and confirm fill what they're in, so each is in a box of its button's size.
        let answers = self.answers.into_iter().map(|answer| match answer {
            Answer::Closes(button) => div().flex_none().child(DialogClose::new().child(button)).into_any_element(),
            // Its own press, since Enter, which is the kit's confirming, only closes it. The kit runs what's done once
            // it closes only as it closes it itself, so it's run here.
            Answer::Confirms(button) if careful => {
                let (confirm, closed) = (on_confirm.clone(), on_close.clone());
                button
                    .on_click(move |_, window, cx| {
                        if confirm.as_ref().is_none_or(|confirm| confirm(window, cx)) {
                            window.close_dialog(cx);
                            if let Some(closed) = &closed {
                                closed(window, cx);
                            }
                        }
                    })
                    .into_any_element()
            }
            Answer::Confirms(button) => div().flex_none().child(DialogAction::new().child(button)).into_any_element(),
            Answer::Own(button) => button.into_any_element(),
        });
        let foot =
            h_flex().gap(Space::Small).children(self.start).child(div().flex_1()).children(answers).into_any_element();
        let on_confirm = if careful { None } else { on_confirm };
        LaidOut { content, foot, width: self.width, on_confirm, on_close }
    }

    fn drawn(self, surface: KitDialog, window: &Window, cx: &App) -> KitDialog {
        let colors = colors(cx);
        let LaidOut { content, foot, width, on_confirm, on_close } = self.laid_out(window, cx);
        surface
            // The kit lays its own padding along the sides of what's in it and its foot, and the gap between them.
            .p(Space::XLarge)
            .gap(Space::Large)
            .w(width.width())
            .close_button(false)
            .bg(colors.raised)
            .border_color(colors.edge)
            .corners(Corner::Card)
            .typeset(Type::Body, window)
            .text_color(colors.text)
            .child(content)
            .footer(foot)
            .on_ok(move |_, window, cx| on_confirm.as_ref().is_none_or(|confirm| confirm(window, cx)))
            .when_some(on_close, |surface, closed| surface.on_close(move |_, window, cx| closed(window, cx)))
    }
}

struct LaidOut {
    content: AnyElement,
    foot: AnyElement,
    width: DialogWidth,
    on_confirm: Option<Confirm>,
    on_close: Option<Closed>,
}

#[cfg(any(test, feature = "testing"))]
pub fn shown_dialog(dialog: Dialog, window: &Window, cx: &App) -> AnyElement {
    let colors = colors(cx);
    let LaidOut { content, foot, width, .. } = dialog.laid_out(window, cx);
    v_flex()
        .w(width.width())
        .p(Space::XLarge)
        .gap(Space::Large)
        .bg(colors.raised)
        .border(crate::shape::EDGE)
        .border_color(colors.edge)
        .corners(Corner::Card)
        .typeset(Type::Body, window)
        .text_color(colors.text)
        .child(content)
        .child(foot)
        .into_any_element()
}

impl ParentElement for Dialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(elements);
    }
}
