use gpui_kit::component::v_flex;
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div};
use look::{Space, Type, Typeset as _};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sharing {
    Messages,
    Text,
}

impl Sharing {
    pub(crate) fn pending(body: &protocol::event::EventBody, latest: bool) -> Option<Self> {
        use protocol::capability::conversation::HistoryFormat;
        let protocol::event::EventBody::AgentChanged { history, .. } = body else { return None };
        match history {
            HistoryFormat::Messages => latest.then_some(Self::Messages),
            HistoryFormat::Text => latest.then_some(Self::Text),
            HistoryFormat::Unknown => None,
        }
    }
}

/// The line stays in the transcript. Only the most recent switch, until the next prompt, says what will be shared.
pub fn agent_change(from: &str, to: &str, pending: Option<Sharing>, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let words = format!("Switched from {from} to {to}");
    let middle = div().typeset(Type::Detail, window).text_color(colors.text_faint).child(words);
    let notice = pending.map(|sharing| {
        let how = match sharing {
            Sharing::Messages => "",
            Sharing::Text => " as text",
        };
        let words = format!("When you send, {to} gets recent messages and tool results{how}.");
        div().typeset(Type::Detail, window).text_color(colors.text_muted).child(words)
    });
    v_flex().w_full().gap(Space::Large).child(look::line().middle(middle)).children(notice)
}
