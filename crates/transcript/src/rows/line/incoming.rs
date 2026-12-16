use gpui_kit::component::h_flex;
use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div,
};
use look::{Chip, RightClickMenu as _, RowSize, Size, Space, Type, Typeset as _};

/// An answer or update the agent receives. When the person sent it, `words` includes “You”.
pub fn incoming(
    sender: Option<Chip>,
    words: impl Into<SharedString>,
    subject: Option<Chip>,
    detail: Option<&str>,
) -> Incoming {
    Incoming { sender, words: words.into(), subject, detail: detail.map(|text| text.to_owned().into()), id: None }
}

#[derive(IntoElement)]
pub struct Incoming {
    sender: Option<Chip>,
    words: SharedString,
    subject: Option<Chip>,
    detail: Option<SharedString>,
    id: Option<ElementId>,
}

impl Incoming {
    pub(in crate::rows) fn identified(mut self, id: ElementId) -> Self {
        self.id = Some(id);
        self
    }

    fn label(&self) -> SharedString {
        let mut label = String::new();
        if let Some(sender) = &self.sender {
            label.push_str(&sender.name());
            label.push(' ');
        }
        label.push_str(&self.words);
        if let Some(subject) = &self.subject {
            label.push(' ');
            label.push_str(&subject.name());
        }
        if let Some(detail) = &self.detail {
            label.push_str(": ");
            label.push_str(detail);
        }
        label.into()
    }
}

impl RenderOnce for Incoming {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let label = self.label();
        let Self { sender, words, subject, detail, id } = self;
        // Keep the sender with its verb when the subject wraps. The rule spans the entire update.
        let line = || h_flex().min_w_0().max_w_full().gap(Space::Small).min_h(RowSize::Small.height(window));
        let body = h_flex().flex_wrap().gap_x(Space::Small.size()).typeset(Type::Body, window);
        let mut body = match (sender, subject) {
            (Some(chat), Some(subject)) => {
                body.child(line().child(chat.gives_way()).child(words)).child(line().child(subject.gives_way()))
            }
            (Some(chat), None) => body.child(line().child(chat.gives_way())).child(line().child(words)),
            (None, subject) => body.child(line().child(words).children(subject.map(look::Chip::gives_way))),
        };
        let colors = look::colors(cx);
        if let Some(detail) = detail {
            body = body
                .child(line().text_color(colors.text_muted).child(div().min_w_0().whitespace_normal().child(detail)));
        }
        let mark = Size::Inline.width(window);
        let rule = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(mark / 2.0)
            .border_l(look::QUOTE_RULE)
            .border_color(colors.text_faint);
        let row = div().relative().pl(mark + Space::Small.size()).child(rule).child(body);
        let Some(id) = id else { return row.into_any_element() };
        row.id(id)
            .role(Role::Label)
            .aria_label(label.clone())
            .test_support()
            .copied_by_a_long_press(label, window)
            .into_any_element()
    }
}
