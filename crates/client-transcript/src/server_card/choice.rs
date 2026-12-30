use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::Popover;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{
    Anchor, App, AvailableSpace, Context, Div, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, ScrollHandle, Size, StatefulInteractiveElement as _, Styled as _, Window, container_query, div, size,
};
use look::{Button, ButtonKind, ControlSize, RowSize, Space, Type, Typeset as _};
use protocol::capability::asking::{
    Choose, Field, FieldKind, FieldOption, Required, ServerAnswer, ServerRequest, ServerWants,
};

use super::ServerCard;

pub(super) fn single(request: &ServerRequest) -> Option<(&Field, &[FieldOption])> {
    let ServerWants::Form { fields } = &request.wants else { return None };
    let [field] = fields.as_slice() else { return None };
    let FieldKind::Choice { choose: Choose::One, options, .. } = &field.kind else { return None };
    (field.required == Required::Yes && !options.is_empty()).then_some((field, options))
}

impl ServerCard {
    pub(super) fn close(&self, cx: &Context<Self>) -> Button {
        look::icon_button("cancel", ButtonKind::Quiet, ControlSize::Small, IconName::Close)
            .stands_out(&[look::Side::Top, look::Side::Right, look::Side::Bottom])
            .accessibility_label("Cancel request")
            .tooltip("Cancel request")
            .off(self.sending)
            .on_click(cx.listener(|card, _, _, cx| card.send(ServerAnswer::Cancel, cx)))
    }

    fn answer(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((field, options)) = single(&self.request) else { return };
        let values = [(field.key.clone(), options[index].value.clone().into())].into();
        self.send(ServerAnswer::Accept { values }, cx);
    }

    pub(super) fn choice(
        &self,
        field: &Field,
        options: &[FieldOption],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let label = v_flex()
            .min_w_0()
            .gap(Space::XSmall)
            .typeset(Type::Detail, window)
            .text_color(look::colors(cx).text_muted)
            .child(field.title.clone())
            .children(field.description.clone());
        let buttons = self.answers(options, window, cx);
        h_flex().flex_wrap().gap(Space::Medium).child(label).child(buttons)
    }

    fn answers(
        &self,
        options: &[FieldOption],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let regular = ControlSize::Regular;
        let first = &options[0].label;
        let answer = || look::button("answer", ButtonKind::Main, regular, first.clone());
        let more = options.len() > 1;
        let multiline = first.contains(['\n', '\r']);
        let group = || h_flex().gap(Space::Small).child(self.decline(cx));
        let sample = if multiline {
            group().child(choose())
        } else {
            group().child(h_flex().gap(Space::XSmall).child(answer()).children(more.then(arrow)))
        };
        let space = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        let buttons = group().w_full().justify_end();
        let width = sample.into_any_element().layout_as_root(space, window, cx).width;
        let answer = answer().off(self.sending).on_click(cx.listener(|card, _, _, cx| card.answer(0, cx)));
        let card = cx.weak_entity();
        let request = self.request.clone();
        let sending = self.sending;
        container_query(move |room, window, cx| {
            let direct = !multiline && room.width >= width;
            if direct && !more {
                return buttons.child(answer);
            }
            let trigger = if direct { arrow() } else { choose() };
            let mut answers = h_flex().gap(Space::XSmall);
            if direct {
                answers = answers.child(answer);
            }
            if sending {
                return buttons.child(answers.child(trigger.off(true)));
            }
            let focus = window.use_keyed_state("answer-panel", cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let popup = Popover::new("server-choices")
                .anchor(Anchor::TopRight)
                .offset(Space::XSmall.size())
                .track_focus(&focus)
                .trigger_with(move |open, _, _| trigger.on(open).into_any_element())
                .content(move |_, window, cx| {
                    let Some((_, options)) = single(&request) else { return div() };
                    let pick = cx.listener(move |state, index: &usize, window, cx| {
                        state.dismiss(window, cx);
                        let _ = card.update(cx, |card, cx| card.answer(*index, cx));
                    });
                    menu(options, usize::from(direct), &focus, pick, window.viewport_size(), window, cx)
                });
            buttons.child(answers.child(popup))
        })
        .flex_none()
        .w(width)
        .max_w_full()
        .h(regular.height(window))
        .ml_auto()
    }
}

fn arrow() -> Button {
    look::icon_button("choices", ButtonKind::Main, ControlSize::Regular, Lucide::ChevronDown)
        .accessibility_label("More answers")
}

fn choose() -> Button {
    look::button("choose", ButtonKind::Main, ControlSize::Regular, "Choose").with_caret()
}

pub(crate) fn menu(
    options: &[FieldOption],
    start: usize,
    focus: &FocusHandle,
    pick: impl Fn(&usize, &mut Window, &mut App) + 'static,
    viewport: Size<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let scroll = window.use_keyed_state("answer-scroll", cx, |_, _| ScrollHandle::new()).read(cx).clone();
    let pick = Rc::new(pick);
    let mut handles = Vec::new();
    let rows = options.iter().enumerate().skip(start).map(|(i, option)| {
        let handle = window.use_keyed_state(("answer-focus", i), cx, |_, cx| cx.focus_handle().tab_stop(true));
        let handle = handle.read(cx).clone();
        let pick = pick.clone();
        handles.push(handle.clone());
        look::list_row(("server-answer", i), RowSize::Regular)
            .button(option.label.clone())
            .wraps()
            .track_focus(&handle)
            .child(div().flex_1().min_w_0().child(option.label.clone()))
            .on_click(move |_, window, cx| pick(&i, window, cx))
    });
    let list = v_flex()
        .id("server-answers")
        .max_h(viewport.height * 0.5)
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .children(rows);
    look::over(cx)
        .w(look::DialogWidth::Small.width().min(viewport.width - Space::XXLarge.size() * 2.0))
        .p(look::ROWS_INSET)
        .child(list)
        .track_focus(focus)
        .on_key_down(move |event, window, cx| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            let here = handles.iter().position(|h| h.is_focused(window));
            let index = match event.keystroke.key.as_str() {
                "up" => here.map_or(handles.len() - 1, |i| i.saturating_sub(1)),
                "down" => here.map_or(0, |i| (i + 1).min(handles.len() - 1)),
                _ => return,
            };
            scroll.scroll_to_item(index);
            handles[index].focus(window, cx);
            cx.stop_propagation();
        })
}
