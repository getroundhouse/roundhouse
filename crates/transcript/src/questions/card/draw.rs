use client_ui::{Response, TranscriptCard};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{Enter, MoveLeft, MoveRight};
use gpui_kit::component::{Icon, Size, h_flex, v_flex};
use gpui_kit::{
    Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, div,
};
use look::{
    ButtonKind, ControlSize, IconSize, IconSizing as _, Reach, RowSize, Shaped as _, Space, Type, Typeset as _,
};

use super::{Page, QuestionCard};

impl Render for QuestionCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.draw(None, window, cx)
    }
}

impl QuestionCard {
    pub const KEY_CONTEXT: &str = "QuestionCard";
    pub const SEND: Enter = Enter { secondary: true, shift: false };

    pub(crate) fn draw(
        &self,
        recording: Option<(Div, Div)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> TranscriptCard {
        self.draw_with(recording, std::convert::identity, window, cx)
    }

    pub(crate) fn draw_with<E: IntoElement>(
        &self,
        recording: Option<(Div, Div)>,
        send_button: impl FnOnce(look::Button) -> E,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> TranscriptCard {
        let page = &self.pages[self.showing];
        let mut body = v_flex().gap(Space::Medium);
        if Reach::of(window) == Reach::Desk {
            body = body
                .track_focus(&self.focus)
                .key_context(Self::KEY_CONTEXT)
                .on_action(cx.listener(Self::enter))
                .on_action(cx.listener(|card, _: &MoveLeft, window, cx| card.arrow(-1, window, cx)))
                .on_action(cx.listener(|card, _: &MoveRight, window, cx| card.arrow(1, window, cx)));
        }
        if let Some(context) = &page.item.context {
            body = body.child(div().text_color(look::colors(cx).text_muted).child(context.clone()));
        }
        let question = &page.item.question;
        if !question.options.is_empty() {
            let rows = (0..question.options.len()).map(|i| page.choice(i, self.sending, window, cx));
            body = body.child(v_flex().gap(Space::XSmall).children(rows));
        }
        let (live, mut controls) = recording.unzip();
        if let Some(editor) = &page.writing {
            body = body.child(self.writing_area(editor, page, live, window, cx));
            let field = &editor.dictation;
            if let Some(buttons) = dictation_ui::Field::controls(field, ControlSize::Regular, window, cx) {
                controls = Some(h_flex().child(buttons));
            }
        } else {
            self.links.drawing(cx);
        }
        let actions = if let Some(controls) = controls {
            controls
        } else {
            let answered = self.pages.iter().filter(|page| page.answered(cx)).count();
            if self.pages.len() > 1 {
                body = body.child(self.pager(answered, window, cx));
            }
            self.footer(answered, send_button, window, cx)
        };
        TranscriptCard {
            title: question.text.clone().into(),
            icon: Lucide::MessageCircleQuestionMark,
            body,
            response: if let Some(drawn) = self.drawn.clone() {
                Response::Pinned(actions, Box::new(move |shown| drawn.set(Some(shown))))
            } else {
                Response::Waiting(actions)
            },
        }
    }

    fn enter(&mut self, action: &Enter, _: &mut Window, cx: &mut Context<Self>) {
        if *action != Self::SEND {
            cx.propagate();
            return;
        }
        if !self.dictating(cx) {
            self.submit(false, cx);
        }
    }

    fn arrow(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window) && self.pages.len() > 1 {
            self.step(by, window, cx);
        } else {
            cx.propagate();
        }
    }

    fn writing_area(
        &self,
        editor: &client_ui::MessageEditor,
        page: &Page,
        live: Option<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let text = editor.writing_area(
            &self.links,
            Size::default(),
            None,
            |input| input.disabled(self.sending).typeset(Type::Body, window),
            window,
            cx,
        );
        let field = &editor.dictation;
        let colors = look::colors(cx);
        let listening = live.is_some() || field.read(cx).is_dictating();
        let mut area = v_flex()
            .w_full()
            .p(Space::XSmall)
            .corners(look::Corner::Control)
            .border(look::EDGE)
            .border_color(if listening { colors.brand } else { colors.control_edge })
            .bg(colors.raised);
        if live.is_some() || field.read(cx).has_live_words() {
            // The input follows the caret. While speech is interim, follow its last line instead.
            page.scroll.scroll_to_bottom();
            let height = Type::Body.default_lines(window) * 6.0 + Size::default().input_py() * 2.0;
            let words = v_flex()
                .id("spoken-answer")
                .test_support()
                .max_h(height)
                .track_scroll(&page.scroll)
                .overflow_y_scroll()
                .child(text.flex_none())
                .children(live);
            area = area.child(words);
        } else {
            area = area.child(text);
        }
        area
    }

    fn pager(&self, answered: usize, window: &Window, cx: &Context<Self>) -> Div {
        let arrow = |id: &'static str, icon, off: bool, by, label: &'static str| {
            let off = off || self.sending;
            let button = look::icon_button(id, ButtonKind::Quiet, ControlSize::Small, icon)
                .off(off)
                .accessibility_label(label)
                .on_click(cx.listener(move |card, _, window, cx| card.step(by, window, cx)));
            if !off && self.focus.is_focused(window) {
                let action: &dyn gpui_kit::Action = if by < 0 { &MoveLeft } else { &MoveRight };
                button.tooltip_with_action(label, action, Some(Self::KEY_CONTEXT))
            } else {
                button.tooltip(label)
            }
        };
        let total = self.pages.len();
        let number = self.showing + 1;
        let hint = match total - answered {
            0 => "All answered".to_owned(),
            _ if answered == 0 => "None answered".to_owned(),
            1 => "Sending skips 1 question.".to_owned(),
            count => format!("Sending skips {count} questions."),
        };
        h_flex()
            .gap(Space::XSmall)
            .typeset(Type::Detail, window)
            .child(arrow("back", Lucide::ChevronLeft, number == 1, -1, "Previous question"))
            .child(format!("{number} of {total}"))
            .child(arrow("next", Lucide::ChevronRight, number == total, 1, "Next question"))
            .child(div().flex_1())
            .child(div().text_color(look::colors(cx).text_muted).child(hint))
    }

    fn footer<E: IntoElement>(
        &self,
        answered: usize,
        send_button: impl FnOnce(look::Button) -> E,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let page = &self.pages[self.showing];
        let size = ControlSize::Regular;
        let free = (page.can_write() && page.writing.is_none()).then(|| {
            let label = if Reach::of(window) == Reach::Handheld { "Write…" } else { "Write an answer…" };
            look::button("write", ButtonKind::Quiet, size, label)
                .off(self.sending)
                .icon(Lucide::MessageSquare)
                .on_click(cx.listener(|card, _, window, cx| card.start_writing(window, cx)))
        });
        let total = self.pages.len();
        let skip = if total == 1 { "Skip".to_owned() } else { format!("Skip all {total}") };
        let send = match answered {
            _ if total == 1 => "Send answer".to_owned(),
            0 => "Send answers".to_owned(),
            1 => "Send 1 answer".to_owned(),
            count => format!("Send {count} answers"),
        };
        let enabled = !self.sending && answered > 0;
        let mut button = look::button("answer", ButtonKind::Main, size, send)
            .off(!enabled)
            .on_click(cx.listener(|card, _, _, cx| card.submit(false, cx)));
        if enabled && self.focus.contains_focused(window, cx) {
            button = button.tooltip_with_action("Send this card", &Self::SEND, Some(Self::KEY_CONTEXT));
        }
        h_flex()
            .gap(Space::Small)
            .children(free)
            .child(div().flex_1())
            .child(
                look::button("skip", ButtonKind::Outlined, size, skip)
                    .off(self.sending)
                    .on_click(cx.listener(|card, _, _, cx| card.submit(true, cx))),
            )
            .child(send_button(button))
    }
}

impl Page {
    fn choice(&self, i: usize, sending: bool, window: &Window, cx: &Context<QuestionCard>) -> impl IntoElement + use<> {
        let colors = look::colors(cx);
        let question = &self.item.question;
        let option = &question.options[i];
        let muted = || div().typeset(Type::Detail, window).text_color(colors.text_muted);
        let chosen = u32::try_from(i).is_ok_and(|value| self.picked.contains(&value));
        let first_line = || h_flex().flex_none().h(Type::Body.default_lines(window)).items_center();
        let prefix = if question.several() {
            look::checkbox(chosen, window, cx)
        } else {
            muted().w(Type::Body.size(window)).text_center().child((i + 1).to_string()).into_any_element()
        };
        let detail = option.description.as_ref().map(|words| muted().child(words.clone()));
        let words = v_flex().min_w_0().flex_1();
        let (words, label) = if option.recommended {
            let line = look::LineText::new(window, cx);
            let badge = look::badge(look::BadgeKind::Plain, "Recommended");
            let name = h_flex()
                .flex_wrap()
                .gap_x(Space::Small.size())
                .child(line.body.set(div().min_w_0().max_w_full().child(option.label.clone())))
                .child(line.detail.set(first_line().child(badge)));
            (words.child(name), format!("{}, recommended", option.label))
        } else {
            (words.child(option.label.clone()), option.label.clone())
        };
        look::list_row(("choice", i), RowSize::Regular)
            .off(sending)
            .wraps()
            .listed(label)
            .chosen(chosen)
            .on_click(cx.listener(move |card, _, window, cx| {
                if let Ok(index) = u32::try_from(i) {
                    card.pick(index, window, cx);
                }
            }))
            .child(first_line().child(prefix))
            .child(words.children(detail))
            .children(
                (chosen && !question.several())
                    .then(|| first_line().child(Icon::new(Lucide::Check).sized(IconSize::Regular, window))),
            )
    }
}
